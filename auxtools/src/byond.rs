use std::{
	cell::{Cell, OnceCell},
	ffi::CString,
	fmt,
	marker::PhantomData,
	mem::ManuallyDrop
};

use crate::{
	byond_thread, hooks,
	init::{get_init_level, InitLevel},
	proc,
	raw_types::{
		funcs,
		values::{Value as RawValue, ValueData, ValueTag}
	},
	DMResult, Error, ErrorKind, HookFailure, IntoValue, List, Proc, ProcHook, ProcId, StringId, StringRef, Value
};

/// A token proving that code is running on BYOND's thread after auxtools'
/// library initialization has succeeded.
///
/// Holding a `Byond` guarantees two things: the current thread is the one that
/// ran auxtools' initialization, and library initialization (finding BYOND's
/// functions and installing auxtools' detours) succeeded. Running
/// `auxtools_full_shutdown` does not end that guarantee. [`Byond::try_new`]
/// refuses afterward, but a token can still exist (for example, in
/// `#[shutdown(library)]` callbacks), and from then on calls into BYOND that
/// read or modify values return `Err` instead of reaching BYOND.
///
/// A token does not guarantee a live world. Between worlds, `byond_string!`
/// names fail with [`ErrorKind::NoWorld`](crate::ErrorKind::NoWorld), hooking
/// fails with `HookFailure::NoWorld`, and proc lookups return `None` or an
/// empty `Vec`.
///
/// `Byond` is zero-sized, `Copy`, and neither `Send` nor `Sync`, so it cannot
/// leave BYOND's thread. Call [`Byond::try_new`] to obtain one.
///
/// ```compile_fail
/// fn assert_send<T: Send>() {}
/// assert_send::<auxtools::Byond>();
/// ```
#[derive(Clone, Copy)]
pub struct Byond {
	_not_send: PhantomData<*mut ()>
}

/// Error returned by [`Byond::try_new`] when a [`Byond`] token is unavailable.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ByondUnavailable {
	/// The current thread is not BYOND's thread.
	OffThread,
	/// The library has not been initialized, or `auxtools_full_shutdown` has
	/// run since.
	NotInitialized
}

impl fmt::Display for ByondUnavailable {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::OffThread => "not on BYOND's thread",
			Self::NotInitialized => "auxtools is not initialized"
		})
	}
}

impl std::error::Error for ByondUnavailable {}

impl Byond {
	/// Returns a `Byond` if the current thread is BYOND's thread and auxtools
	/// is initialized.
	///
	/// # Errors
	///
	/// Returns [`ByondUnavailable::NotInitialized`] before auxtools' first
	/// initialization and after `auxtools_full_shutdown`, and
	/// [`ByondUnavailable::OffThread`] on any other thread.
	pub fn try_new() -> Result<Byond, ByondUnavailable> {
		if get_init_level() == InitLevel::Full || !byond_thread::recorded() {
			return Err(ByondUnavailable::NotInitialized);
		}
		if !byond_thread::on_it() {
			return Err(ByondUnavailable::OffThread);
		}
		Ok(Byond { _not_send: PhantomData })
	}

	pub(crate) fn entered_by_byond() -> Option<Byond> {
		if get_init_level() == InitLevel::Full || !(byond_thread::recorded() || byond_thread::record().is_ok()) {
			return None;
		}
		crate::version::select_layouts();
		Some(Byond { _not_send: PhantomData })
	}

	/// Returns a `Byond` without checking thread affinity or initialization
	/// state.
	///
	/// # Safety
	///
	/// The caller must be on BYOND's thread, and auxtools' library
	/// initialization must have succeeded (auxtools may have been shut down
	/// since).
	pub const unsafe fn new_unchecked() -> Byond {
		Byond { _not_send: PhantomData }
	}
}

/// A container for state accessible only from BYOND's thread.
///
/// The function passed to [`ByondCell::new`] creates the inner value on the
/// first call to [`ByondCell::get`]. Because `get` requires a [`Byond`] token,
/// the value is created and accessed only on BYOND's thread. `ByondCell<T>` is
/// therefore `Sync` for any `T` and can live directly in a `static` without
/// `thread_local!`, even when `T` is neither `Send` nor `Sync`. Wrap mutable
/// state in a `Cell` or `RefCell`.
///
/// If a non-`static` `ByondCell` is dropped on BYOND's thread, it drops its
/// inner value. If dropped on any other thread, it leaks the value instead so
/// a non-`Send` value is never dropped off BYOND's thread.
///
/// # Examples
///
/// ```no_run
/// use std::cell::Cell;
///
/// use auxtools::*;
///
/// static CALLS: ByondCell<Cell<u32>> = ByondCell::new(|| Cell::new(0));
///
/// fn count_call(byond: Byond) -> DMResult<u32> {
/// 	let calls = CALLS.get(byond)?;
/// 	calls.set(calls.get() + 1);
/// 	Ok(calls.get())
/// }
/// ```
pub struct ByondCell<T> {
	value: OnceCell<ManuallyDrop<T>>,
	initializing: Cell<bool>,
	init: fn() -> T
}

unsafe impl<T> Sync for ByondCell<T> {}

impl<T> ByondCell<T> {
	/// Creates an empty `ByondCell` that calls `init` on the first `get`.
	pub const fn new(init: fn() -> T) -> Self {
		Self {
			value: OnceCell::new(),
			initializing: Cell::new(false),
			init
		}
	}

	/// Returns a reference to the value, calling `init` on the first call.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::ReentrantInit`] if `init` is still running, which
	/// happens when `init` re-enters `get` on the same cell directly or through
	/// DM code that calls back into the library.
	pub fn get(&self, _: Byond) -> DMResult<&T> {
		if let Some(value) = self.value.get() {
			return Ok(value);
		}
		if self.initializing.replace(true) {
			return Err(Error::new(
				ErrorKind::ReentrantInit,
				"cannot access ByondCell while its initializer is running"
			));
		}
		let running = Initializing(&self.initializing);
		let value = (self.init)();
		drop(running);
		Ok(self.value.get_or_init(|| ManuallyDrop::new(value)))
	}
}

struct Initializing<'a>(&'a Cell<bool>);

impl Drop for Initializing<'_> {
	fn drop(&mut self) {
		self.0.set(false);
	}
}

impl<T> Drop for ByondCell<T> {
	fn drop(&mut self) {
		if let Some(value) = self.value.get_mut() {
			if byond_thread::on_it() {
				unsafe { ManuallyDrop::drop(value) };
			}
		}
	}
}

pub(crate) struct ByondStatic<T> {
	value: T
}

unsafe impl<T> Sync for ByondStatic<T> {}

impl<T> ByondStatic<T> {
	pub(crate) const fn new(value: T) -> Self {
		Self { value }
	}

	pub(crate) const fn get(&self, _: Byond) -> &T {
		&self.value
	}
}

impl Byond {
	/// Returns DM's `null`.
	pub const fn null(self) -> Value {
		Value::uncounted(RawValue {
			tag: ValueTag::Null,
			data: ValueData { number: 0.0 }
		})
	}

	/// Returns DM's `world`.
	///
	/// Use [`Value::get`] and [`Value::set`] on it for `world`'s variables.
	pub const fn world(self) -> Value {
		Value::uncounted(RawValue {
			tag: ValueTag::World,
			data: ValueData { id: 0 }
		})
	}

	/// Returns DM's `global` object for accessing global variables.
	///
	/// Use [`Value::get`] and [`Value::set`] on it to read and write global
	/// variables. This is not the `global.vars` list.
	pub const fn global(self) -> Value {
		Value::uncounted(RawValue {
			tag: ValueTag::World,
			data: ValueData { id: 1 }
		})
	}

	/// Returns a DM number value for `number`.
	pub const fn number(self, number: f32) -> Value {
		Value::uncounted(RawValue {
			tag: ValueTag::Number,
			data: ValueData { number }
		})
	}

	/// Converts `value` into a [`Value`].
	///
	/// # Errors
	///
	/// Returns any error from `value`'s [`IntoValue`] conversion, such as when
	/// a string contains a NUL byte.
	pub fn value(self, value: impl IntoValue) -> DMResult<Value> {
		value.into_value(self)
	}

	/// Returns a DM string with the text `string`.
	///
	/// The bytes are passed to BYOND as they are, without interpreting text
	/// macros.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::NulInString`] if `string` contains a NUL byte.
	pub fn string(self, string: impl AsRef<str>) -> DMResult<Value> {
		self.string_bytes(string.as_ref().as_bytes())
	}

	/// Returns a DM string containing `bytes`.
	///
	/// The bytes need not be valid UTF-8 and may contain BYOND's `0xFF` text
	/// macro sequences (matching the format returned by
	/// [`StringRef::to_bytes`]).
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::NulInString`] if `bytes` contains a NUL byte.
	pub fn string_bytes(self, bytes: &[u8]) -> DMResult<Value> {
		Ok(self.string_ref_bytes(bytes)?.into())
	}

	/// Returns a [`StringRef`] with the text `string`.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::NulInString`] if `string` contains a NUL byte.
	pub fn string_ref(self, string: impl AsRef<str>) -> DMResult<StringRef> {
		self.string_ref_bytes(string.as_ref().as_bytes())
	}

	/// Returns a [`StringRef`] containing `bytes`.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::NulInString`] if `bytes` contains a NUL byte.
	pub fn string_ref_bytes(self, bytes: &[u8]) -> DMResult<StringRef> {
		let string = CString::new(bytes).map_err(|_| Error::new(ErrorKind::NulInString, "a DM string cannot contain a NUL byte"))?;
		let mut id = StringId::new(0);
		if unsafe { funcs::get_string_id(&mut id, string.as_ptr()) } != 1 {
			return Err(Error::new(ErrorKind::Other, "BYOND could not make the string"));
		}
		Ok(unsafe { StringRef::from_id(id) })
	}

	fn map_size(self) -> DMResult<(u32, u32, u32)> {
		let world = self.world();
		let size = |name| -> DMResult<u32> { Ok(world.get_number(name)? as u32) };
		Ok((
			size(crate::byond_string!("maxx"))?,
			size(crate::byond_string!("maxy"))?,
			size(crate::byond_string!("maxz"))?
		))
	}

	/// Returns the turf at 1-based coordinates `(x, y, z)`.
	///
	/// Reads `world.maxx`, `world.maxy`, and `world.maxz` on each call.
	///
	/// # Errors
	///
	/// Returns an error if any coordinate is outside `1..=max` for its axis, or
	/// if the map dimensions cannot be read (for example, when no world is
	/// initialized).
	pub fn turf(self, x: u32, y: u32, z: u32) -> DMResult {
		let (max_x, max_y, max_z) = self.map_size()?;
		let out_of_range = || Error::new(ErrorKind::Other, format!("turf coordinates ({}, {}, {}) are out of range", x, y, z));
		let (Some(x0), Some(y0), Some(z0)) = (x.checked_sub(1), y.checked_sub(1), z.checked_sub(1)) else {
			return Err(out_of_range());
		};
		if x0 >= max_x || y0 >= max_y || z0 >= max_z {
			return Err(out_of_range());
		}
		let id = u64::from(x0) + u64::from(y0) * u64::from(max_x) + u64::from(z0) * u64::from(max_x) * u64::from(max_y);
		match u32::try_from(id) {
			Ok(id) => Ok(unsafe { self.turf_by_id_unchecked(id) }),
			Err(_) => Err(out_of_range())
		}
	}

	/// Returns the turf at 0-based map index `id`.
	///
	/// For 1-based coordinates `(x, y, z)`, the index is
	/// `(x - 1) + (y - 1) * world.maxx + (z - 1) * world.maxx * world.maxy`.
	/// Reads `world.maxx`, `world.maxy`, and `world.maxz` on each call.
	///
	/// # Errors
	///
	/// Returns an error if `id` is greater than or equal to
	/// `world.maxx * world.maxy * world.maxz`, or if the map dimensions cannot
	/// be read.
	pub fn turf_by_id(self, id: u32) -> DMResult {
		let (max_x, max_y, max_z) = self.map_size()?;
		if u64::from(id) < u64::from(max_x) * u64::from(max_y) * u64::from(max_z) {
			Ok(unsafe { self.turf_by_id_unchecked(id) })
		} else {
			Err(Error::new(ErrorKind::Other, format!("there is no turf with ID {}", id)))
		}
	}

	/// Returns the turf at 0-based map index `id` without bounds checking.
	///
	/// # Safety
	///
	/// `id` must be less than `world.maxx * world.maxy * world.maxz`.
	pub const unsafe fn turf_by_id_unchecked(self, id: u32) -> Value {
		Value::uncounted(RawValue {
			tag: ValueTag::Turf,
			data: ValueData { id }
		})
	}

	/// Returns a new, empty DM list.
	///
	/// # Errors
	///
	/// Returns an error if BYOND cannot create the list.
	pub fn new_list(self) -> DMResult<List> {
		List::create(self, 0)
	}

	/// Returns a new DM list of `len` entries, each initialized to `null`.
	///
	/// # Errors
	///
	/// Returns an error if BYOND cannot create the list.
	pub fn new_list_with_len(self, len: u32) -> DMResult<List> {
		List::create(self, len)
	}

	/// Returns the first definition of the proc at `path`.
	///
	/// `path` may be written with or without `/proc/` or `/verb/`. Returns
	/// `None` if no such proc exists or no world is initialized.
	pub fn proc(self, path: impl AsRef<str>) -> Option<Proc> {
		proc::find_override(self, path.as_ref(), 0)
	}

	/// Returns the definition at index `override_id` of the proc at `path`.
	///
	/// Index 0 is the first definition at `path`, 1 is the next, and so on in
	/// the order of BYOND's proc table. Returns `None` if no such definition
	/// exists or no world is initialized.
	pub fn proc_override(self, path: impl AsRef<str>, override_id: u32) -> Option<Proc> {
		proc::find_override(self, path.as_ref(), override_id)
	}

	/// Returns every definition of the proc at `path`, from first to last.
	///
	/// Returns an empty `Vec` if no such proc exists or no world is
	/// initialized.
	pub fn proc_overrides(self, path: impl AsRef<str>) -> Vec<Proc> {
		proc::overrides(self, path.as_ref())
	}

	/// Returns the proc with ID `id` in BYOND's proc table.
	///
	/// Returns `None` if no such proc exists or no world is initialized.
	pub fn proc_by_id(self, id: ProcId) -> Option<Proc> {
		if !proc::tables_live(self) {
			return None;
		}
		Proc::from_id(self, id)
	}

	/// Installs `hook` on the first definition of the proc at `path`.
	///
	/// Other definitions at the same path and overrides on subtypes are
	/// separate procs, so a call reaches this hook only when DM executes this
	/// specific definition (for example, through `..()`). Use
	/// [`Byond::proc_overrides`] and [`Proc::hook`] to hook other definitions.
	/// The hook remains installed until removed by [`Byond::unhook`],
	/// [`Proc::unhook`], or world shutdown. Use [`#[hook("...")]`](macro@
	/// crate::hook) to install a hook automatically at every initialization
	/// instead.
	///
	/// # Errors
	///
	/// - [`HookFailure::NoWorld`] if no world is initialized.
	/// - [`HookFailure::ProcNotFound`] if no proc exists at `path`.
	/// - [`HookFailure::AlreadyHooked`] if this library already has a hook of
	///   either kind on that proc.
	pub fn hook(self, path: impl AsRef<str>, hook: ProcHook) -> Result<(), HookFailure> {
		hooks::hook_path(self, path.as_ref(), hook)
	}

	/// Removes this library's hook (of either kind) from the first definition
	/// of the proc at `path`, returning `true` if a hook was present.
	pub fn unhook(self, path: impl AsRef<str>) -> bool {
		hooks::unhook_path(self, path.as_ref())
	}

	/// Removes every hook installed by this library, of both kinds, and clears
	/// every observer set through `internals::observers`.
	///
	/// Shutdown and failed initialization also clear all hooks. Hooks
	/// registered with `#[hook("...")]` are reinstalled when the next world
	/// initializes, whereas manually installed hooks are not.
	pub fn clear_hooks(self) {
		hooks::clear_hooks(self)
	}

	/// Shuts down auxtools for the current world and arms re-initialization for
	/// the next world load.
	///
	/// Intended for worlds that reboot in place, typically called from a hook
	/// such as `/world/Del`. Performs the same teardown as `auxtools_shutdown`
	/// (running `#[shutdown(world)]` callbacks, removing hooks, and clearing
	/// the proc lookup and [`run_on_byond_thread`](crate::run_on_byond_thread)
	/// queue), then runs [`WorldLoad`](crate::WorldLoad) initialization again
	/// on a later proc call. Has no effect if auxtools was not initialized
	/// through [`init_on_world_load`](crate::init_on_world_load), if no world
	/// is currently initialized, or while auxtools is already initializing or
	/// shutting down (for example, from an `#[init]` or `#[shutdown]`
	/// callback).
	///
	/// With `None`, re-initialization runs on the very next proc call, which
	/// may still belong to the ending world. With `Some`, pass a proc added
	/// after the world loaded so re-initialization waits until that proc's
	/// entry in BYOND's proc table is gone or has changed.
	pub fn shut_down_until_next_world_load(self, sentinel_proc: Option<&Proc>) {
		crate::shut_down_until_next_world_load(self, sentinel_proc)
	}

	/// Shuts down auxtools when a world started through
	/// [`init_on_world_load`](crate::init_on_world_load) ends for good.
	///
	/// Performs the same teardown as `auxtools_shutdown` without waiting for
	/// another world, leaving auxtools shut down unless DM calls
	/// `auxtools_init`. Has no effect if auxtools was not initialized through
	/// `init_on_world_load`, if no world is currently initialized, or while
	/// auxtools is already initializing or shutting down (for example, from an
	/// `#[init]` or `#[shutdown]` callback).
	pub fn shut_down_with_world(self) {
		crate::shut_down_with_world(self)
	}
}

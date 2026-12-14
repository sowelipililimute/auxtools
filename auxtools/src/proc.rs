use std::{
	cell::RefCell,
	collections::{hash_map::Entry, HashMap},
	fmt,
	marker::PhantomData
};

use crate::{
	raw_types::{
		self,
		misc::AsMiscId,
		procs::{ProcEntry, ProcId},
		values::{Value as RawValue, ValueData, ValueTag}
	},
	Byond, ByondStatic, DMResult, Error, ErrorKind, IntoArgs, StringId, StringRef, Value
};

/// A handle to a single definition of a DM proc.
///
/// Look up a proc with [`Byond::proc`], [`Byond::proc_override`],
/// [`Byond::proc_overrides`], or [`Byond::proc_by_id`]. A `Proc` names a proc
/// that exists when it is created. Proc IDs are valid
/// only within the world that issued them, so a `Proc` kept past the end of
/// its world may refer to a different proc in the next one.
///
/// Like [`Value`], a `Proc` exists only on BYOND's thread and is neither `Send`
/// nor `Sync`.
///
/// ```compile_fail
/// fn assert_send<T: Send>() {}
/// assert_send::<auxtools::Proc>();
/// ```
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// fn call_twice(byond: Byond, x: &Value) -> DMResult {
/// 	let double = byond
/// 		.proc("/proc/double")
/// 		.ok_or_else(|| runtime!("no /proc/double"))?;
/// 	let once = double.call((x,))?;
/// 	double.call((once,))
/// }
/// ```
#[derive(Clone)]
pub struct Proc {
	id: ProcId,
	path: String,
	not_send: PhantomData<*mut ()>
}

pub(crate) fn entry_by_id(id: ProcId) -> *mut ProcEntry {
	let mut entry: *mut ProcEntry = std::ptr::null_mut();
	unsafe {
		if raw_types::funcs::get_proc_array_entry(&mut entry, id) != 1 {
			return std::ptr::null_mut();
		}
	}
	entry
}

pub(crate) const APART: u32 = u32::MAX;

impl Proc {
	/// Returns this proc's ID in BYOND's proc table.
	///
	/// Each override has its own ID.
	pub const fn id(&self) -> ProcId {
		self.id
	}

	/// Returns this proc's path without `/proc/` or `/verb/` segments.
	///
	/// For example, `/mob/proc/foo` is returned as `/mob/foo`, and `/proc/foo`
	/// as `/foo`.
	pub fn path(&self) -> &str {
		&self.path
	}

	/// Returns a [`Byond`] token, since a `Proc` exists only on BYOND's thread.
	pub const fn byond(&self) -> Byond {
		unsafe { Byond::new_unchecked() }
	}

	pub(crate) fn from_id(_: Byond, id: ProcId) -> Option<Self> {
		let entry = entry_by_id(id);
		if entry.is_null() {
			return None;
		}
		let path = strip_path(&String::from(unsafe { StringRef::from_id((*entry).path) }));
		Some(Proc {
			id,
			path,
			not_send: PhantomData
		})
	}

	pub(crate) fn entry(&self) -> *mut ProcEntry {
		entry_by_id(self.id)
	}

	/// Returns the source file named by this proc's first instruction.
	///
	/// Returns `None` if the bytecode does not start with a file record or if
	/// the record names no file.
	pub fn file_name(&self) -> Option<StringRef> {
		let code = unsafe { self.bytecode_ref() };
		if code.len() < 2 || code[0] != 0x84 {
			return None;
		}

		let file_id = StringId::new(code[1]);
		if !file_id.is_valid() {
			return None;
		}

		Some(unsafe { StringRef::from_id(file_id) })
	}

	/// Returns the names of this proc's parameters in order.
	///
	/// Returns an empty `Vec` if the proc no longer exists, has no parameter
	/// table (such as a type initializer), or no world is initialized.
	pub fn parameter_names(&self) -> Vec<StringRef> {
		let entry = self.entry();
		if entry.is_null() {
			return vec![];
		}
		unsafe {
			let parameters = (*entry).metadata.parameters;
			if parameters.as_misc_id().raw() == crate::runtime_tables::NONE {
				return vec![];
			}
			let (data, count) = raw_types::misc::get_parameters(parameters);
			if data.is_null() {
				return vec![];
			}
			(0..count)
				.filter_map(|i| raw_types::strings::variable_name(self.byond(), (*data.add(i)).name))
				.collect()
		}
	}

	/// Returns the names of this proc's local variables in frame-slot order.
	///
	/// Parameters are excluded. Returns an empty `Vec` if the proc no longer
	/// exists or no world is initialized.
	pub fn local_names(&self) -> Vec<StringRef> {
		let entry = self.entry();
		if entry.is_null() {
			return vec![];
		}
		unsafe {
			let (names, count) = raw_types::misc::get_locals((*entry).metadata.locals);
			if names.is_null() {
				return vec![];
			}
			(0..count)
				.filter_map(|i| raw_types::strings::variable_name(self.byond(), *names.add(i)))
				.collect()
		}
	}

	/// Returns the number of local variables this proc declares.
	///
	/// Parameters are not counted. Returns 0 if the proc no longer exists.
	pub fn locals_count(&self) -> usize {
		let entry = self.entry();
		if entry.is_null() {
			return 0;
		}
		unsafe { raw_types::misc::get_locals((*entry).metadata.locals).1 }
	}

	/// Returns the number of parameters this proc declares.
	///
	/// Returns 0 if the proc no longer exists or has no parameter table (such
	/// as a type initializer).
	pub fn parameters_count(&self) -> usize {
		let entry = self.entry();
		if entry.is_null() {
			return 0;
		}
		unsafe {
			let parameters = (*entry).metadata.parameters;
			if parameters.as_misc_id().raw() == crate::runtime_tables::NONE {
				return 0;
			}
			raw_types::misc::get_parameters(parameters).1
		}
	}

	/// Replaces this proc's bytecode for subsequent calls.
	///
	/// Already-running frames continue executing their existing bytecode. The
	/// new bytecode stays alive until the world shuts down, at which point
	/// auxtools restores each proc's original bytecode. The first call in each
	/// world searches BYOND's code for additional functions, which is slow in
	/// unoptimized builds (see the crate documentation).
	///
	/// # Safety
	///
	/// Because auxtools does not validate `bytecode`, invalid instructions for
	/// the running BYOND build can crash or corrupt the world. The caller must
	/// ensure that:
	///
	/// - `bytecode` is valid DM bytecode for the running BYOND build.
	/// - Every jump targets an instruction within `bytecode`.
	/// - Every referenced string, proc, type, and variable ID exists in the
	///   world.
	/// - The bytecode uses no more local variable slots than
	///   [`Proc::locals_count`], since frames are sized from the proc's locals
	///   table.
	///
	/// # Errors
	///
	/// Returns an error without modifying the proc if `bytecode` exceeds 65,535
	/// words or BYOND cannot create a bytecode entry for it.
	pub unsafe fn set_bytecode(&self, bytecode: Vec<u32>) -> DMResult<()> {
		crate::bytecode_manager::set_bytecode(self, bytecode).map_err(|e| Error::new(ErrorKind::Other, e))
	}

	pub(crate) unsafe fn bytecode_mut_ptr(&self) -> (*mut u32, u16) {
		let entry = self.entry();
		if entry.is_null() {
			return (std::ptr::null_mut(), 0);
		}
		raw_types::misc::get_bytecode((*entry).metadata.bytecode)
	}

	/// Returns a copy of this proc's bytecode (at most 65,535 words).
	///
	/// Returns an empty `Vec` if the proc no longer exists.
	pub fn bytecode(&self) -> Vec<u32> {
		unsafe { self.bytecode_ref() }.to_vec()
	}

	/// Borrows this proc's bytecode directly from BYOND without copying.
	///
	/// Multiple procs may share the same bytecode buffer.
	///
	/// # Safety
	///
	/// The returned slice points to the proc's current bytecode buffer and must
	/// not be used after that bytecode is replaced or after world shutdown.
	/// Replacing bytecode with [`Proc::set_bytecode`] (including during a hot
	/// reload) can free the previous buffer if auxtools allocated it, and world
	/// shutdown restores original bytecode and frees any auxtools-allocated
	/// buffers no longer used by running frames.
	pub unsafe fn bytecode_ref(&self) -> &[u32] {
		let (ptr, count) = self.bytecode_mut_ptr();
		if ptr.is_null() {
			return &[];
		}
		std::slice::from_raw_parts(ptr, count as usize)
	}

	/// Calls this proc with `null` for `src` and `usr`, returning its result.
	///
	/// If this library has hooked the proc, the hook runs. A DM runtime
	/// error inside the proc does not produce an `Err`: BYOND reports it as
	/// usual, and this method returns whatever the proc returned.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::ProcNotFound`] if the proc no longer exists,
	/// [`ErrorKind::CallFailed`] if BYOND refuses the call, or an error if
	/// converting `args` fails.
	pub fn call(&self, args: impl IntoArgs) -> DMResult {
		let byond = self.byond();
		if self.entry().is_null() {
			return Err(Error::new(ErrorKind::ProcNotFound, format!("{} no longer exists", self.path)));
		}
		let args = args.into_args(byond)?;
		if self.entry().is_null() {
			return Err(Error::new(ErrorKind::ProcNotFound, format!("{} no longer exists", self.path)));
		}
		let raw_args: Vec<RawValue> = args.into_iter().map(|arg| std::mem::ManuallyDrop::new(arg).raw).collect();
		let mut ret = RawValue {
			tag: ValueTag::Null,
			data: ValueData { id: 0 }
		};
		let null = byond.null().raw;
		unsafe {
			if raw_types::funcs::call_proc_by_id(
				&mut ret,
				null,
				raw_types::funcs::PROC_TYPE_DIRECT_CALL,
				self.id,
				0,
				null,
				raw_args.as_ptr(),
				raw_args.len(),
				0,
				0
			) == 1
			{
				return Ok(Value::from_raw_owned(ret));
			}
		}
		Err(Error::new(ErrorKind::CallFailed, format!("could not call {}", self.path)))
	}

	/// Returns this definition's override index among all definitions at its
	/// path.
	///
	/// The first definition has index 0 (see [`Byond::proc_override`]). Returns
	/// 0 if auxtools has no record of the proc, such as when no world is
	/// initialized.
	pub fn override_id(&self) -> u32 {
		with_tables(self.byond(), |tables| tables.override_ids.get(&self.id).copied())
			.flatten()
			.unwrap_or(0)
	}
}

impl fmt::Debug for Proc {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let entry = self.entry();
		if entry.is_null() {
			return write!(f, "Proc(no entry for ID {})", self.id.0);
		}
		write!(f, "Proc({:?})", unsafe { StringRef::from_id((*entry).path) })
	}
}

#[derive(Default)]
struct Tables {
	by_name: HashMap<String, Vec<Proc>>,
	override_ids: HashMap<ProcId, u32>,
	apart: HashMap<String, Proc>
}

static TABLES: ByondStatic<RefCell<Option<Tables>>> = ByondStatic::new(RefCell::new(None));

fn with_tables<R>(byond: Byond, work: impl FnOnce(&mut Tables) -> R) -> Option<R> {
	let mut tables = TABLES.get(byond).try_borrow_mut().ok()?;
	tables.as_mut().map(work)
}

pub(crate) fn strip_path(path: &str) -> String {
	path.replace("/proc/", "/").replace("/verb/", "/")
}

pub(crate) fn populate_procs(byond: Byond) -> Result<(), String> {
	let mut tables = Tables::default();
	let mut id = 0;
	while let Some(proc) = Proc::from_id(byond, ProcId(id)) {
		register(&mut tables, proc);
		id += 1;
	}
	let mut slot = TABLES.get(byond).try_borrow_mut().map_err(|_| "the proc lookup is busy".to_owned())?;
	*slot = Some(tables);
	Ok(())
}

pub(crate) fn clear_procs(byond: Byond) {
	let cleared = TABLES.get(byond).try_borrow_mut().map(|mut tables| tables.take());
	drop(cleared);
}

pub(crate) fn tables_live(byond: Byond) -> bool {
	TABLES.get(byond).try_borrow().is_ok_and(|tables| tables.is_some())
}

fn register(tables: &mut Tables, proc: Proc) {
	match tables.by_name.entry(proc.path.clone()) {
		Entry::Occupied(mut o) => {
			let procs = o.get_mut();
			tables.override_ids.insert(proc.id, procs.len() as u32);
			procs.push(proc);
		}
		Entry::Vacant(v) => {
			tables.override_ids.insert(proc.id, 0);
			v.insert(vec![proc]);
		}
	}
}

pub(crate) fn find_override(byond: Byond, path: &str, override_id: u32) -> Option<Proc> {
	let path = strip_path(path);
	if override_id == APART {
		return with_tables(byond, |tables| tables.apart.get(&path).cloned()).flatten();
	}
	let found = with_tables(byond, |tables| tables.by_name.get(&path)?.get(override_id as usize).cloned()).flatten();
	if found.is_none() && path.ends_with("/(init)") && adopt_named(byond, &path) {
		return with_tables(byond, |tables| tables.by_name.get(&path)?.get(override_id as usize).cloned()).flatten();
	}
	found
}

pub(crate) fn overrides(byond: Byond, path: &str) -> Vec<Proc> {
	let path = strip_path(path);
	with_tables(byond, |tables| tables.by_name.get(&path).cloned())
		.flatten()
		.unwrap_or_default()
}

fn adopt_named(byond: Byond, path: &str) -> bool {
	let unnamed = with_tables(byond, |tables| {
		if tables.by_name.contains_key(path) {
			return vec![];
		}
		tables.by_name.get("").cloned().unwrap_or_default()
	})
	.unwrap_or_default();
	let named: Vec<Proc> = unnamed
		.iter()
		.filter_map(|proc| Proc::from_id(byond, proc.id))
		.filter(|proc| proc.path == path)
		.collect();
	let any = !named.is_empty();
	with_tables(byond, |tables| {
		for proc in named {
			register(tables, proc);
		}
	});
	any
}

#[cfg(feature = "internals")]
pub(crate) fn set_overrides(byond: Byond, path: &str, procs: Vec<Proc>) {
	let path = strip_path(path);
	with_tables(byond, |tables| {
		for (i, proc) in procs.iter().enumerate() {
			tables.override_ids.insert(proc.id, i as u32);
		}
		tables.by_name.insert(path, procs);
	});
}

#[cfg(feature = "internals")]
pub(crate) fn add_to_table(byond: Byond, first: ProcId) {
	let mut id = first.0;
	while let Some(proc) = Proc::from_id(byond, ProcId(id)) {
		with_tables(byond, |tables| register(tables, proc));
		id += 1;
	}
}

#[cfg(feature = "internals")]
pub(crate) fn set_apart(proc: &Proc) {
	with_tables(proc.byond(), |tables| {
		if let Some(procs) = tables.by_name.get_mut(&proc.path) {
			procs.retain(|other| other.id != proc.id);
			for (i, other) in procs.iter().enumerate() {
				tables.override_ids.insert(other.id, i as u32);
			}
		}
		tables.override_ids.insert(proc.id, APART);
		tables.apart.insert(proc.path.clone(), proc.clone());
	});
}

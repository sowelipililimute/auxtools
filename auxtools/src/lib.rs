//! Native Rust library for hooking DM procs and inspecting or modifying a
//! running BYOND world.
//!
//! Supports 32-bit x86 Linux and Windows on BYOND 515 (build 1637 and later)
//! and BYOND 516 (build 1648 and later). Other major versions are refused.
//! There is no upper build limit: build 516.1689 is the newest build checked,
//! and newer 516 builds are still attempted.
//!
//! # Setup
//!
//! Build your crate as a 32-bit `cdylib` (`crate-type = ["cdylib"]` under
//! `[lib]`) targeting `i686-unknown-linux-gnu` or `i686-pc-windows-msvc`, and
//! add `auxtools = "4"` under `[dependencies]`. The minimum supported Rust
//! version is 1.88. Because the build compiles C++ and assembly through the
//! `cc` crate, a C++ compiler for the 32-bit target is required.
//!
//! # Example
//!
//! ```no_run
//! use auxtools::*;
//!
//! #[hook("/proc/add_one")]
//! fn add_one(x: f32) -> DMResult<f32> {
//! 	Ok(x + 1.0)
//! }
//! ```
//!
//! On the DM side, call `auxtools_init` on world startup and
//! `auxtools_shutdown` before reboot or shutdown:
//!
//! ```dm
//! /proc/add_one(x)
//! 	CRASH("mylib is not loaded")
//!
//! /proc/auxtools_stack_trace(msg)
//! 	CRASH(msg)
//!
//! /proc/mylib()
//! 	return world.system_type == MS_WINDOWS ? "mylib.dll" : "./libmylib.so"
//!
//! /world/New()
//! 	var/result = call_ext(mylib(), "auxtools_init")()
//! 	if(result != "SUCCESS")
//! 		world.log << "mylib: [result]"
//! 	. = ..()
//!
//! /world/Reboot()
//! 	call_ext(mylib(), "auxtools_shutdown")()
//! 	. = ..()
//!
//! /world/Del()
//! 	call_ext(mylib(), "auxtools_shutdown")()
//! 	. = ..()
//! ```
//!
//! If a hook returns `Err` or panics, the hooked proc returns `null` to DM,
//! and auxtools passes the message to `/proc/auxtools_stack_trace(msg)` when
//! the world defines it. Without that proc, the error is silent.
//!
//! Complete examples live in
//! [`auxtools/examples`](https://github.com/auxtools/auxtools/tree/master/auxtools/examples)
//! on GitHub. Build any example with
//! `cargo build --release --example NAME --target i686-unknown-linux-gnu` and
//! see its top comment for the DM side:
//!
//! - [`text_distance.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/text_distance.rs):
//!   a native function exposed with [`byond_ffi_fn!`](byond_ffi_fn) and with
//!   [`#[hook]`](macro@hook)
//! - [`list_queries.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/list_queries.rs):
//!   reading and building lists
//! - [`weak_watchers.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/weak_watchers.rs):
//!   keeping [`WeakValue`]s across calls
//! - [`world_state.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/world_state.rs):
//!   state for one world in [`ByondCell`]s, with [`#[init]`](macro@init) and
//!   [`#[shutdown]`](macro@shutdown)
//! - [`error_handling.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/error_handling.rs):
//!   errors, [`catch_panic`], and [`#[runtime_handler]`](macro@runtime_handler)
//!
//! # The `Byond` token
//!
//! Everything that reaches BYOND goes through a [`Byond`] token, which proves
//! that execution is on BYOND's thread and that auxtools has initialized.
//! Hooks and callbacks receive a token directly, and [`Byond::try_new`]
//! obtains one anywhere else. [`Value`], [`List`], [`StringRef`], and [`Proc`]
//! are created only through a `Byond` and are neither `Send` nor `Sync`, so
//! their methods need no token and `.byond()` on any of them returns one.
//! Store BYOND-thread state in a [`ByondCell`], and use
//! [`run_on_byond_thread`] to schedule work on BYOND's thread from another
//! thread.
//!
//! Holding a `Byond` does not mean a world is live. Between `auxtools_shutdown`
//! and the next `auxtools_init`, names from [`byond_string!`] fail with
//! [`ErrorKind::NoWorld`], hooking fails with [`HookFailure::NoWorld`], and
//! proc lookups (`Byond::proc`, `Byond::proc_by_id`, `Byond::proc_overrides`)
//! return `None` or an empty `Vec`. A [`Value`] kept past its world may refer
//! to nothing or to another object that reused its ID. Drop retained values in
//! a [`#[shutdown(world)]`](macro@shutdown) callback.
//!
//! A library with no `unsafe` code of its own cannot cause undefined behavior
//! through this API or make auxtools panic: errors are returned as `Err`.
//!
//! The non-default `internals` feature exposes `auxtools::internals` for the
//! debug server and similar tools. That module is not covered by semver (it may
//! change in any release) or by the guarantee above: some of its functions are
//! `unsafe`, and the rest still give direct access to BYOND's raw state. With
//! the feature on, a crate that depends on `auxtools` directly can also compile
//! C++ against the headers `hooks.h` and `raw_types/funcs.h`: its build script
//! reads their directory from `DEP_AUXTOOLS_INCLUDE`, and they carry the same
//! lack of a semver promise.
//!
//! # Lifecycle
//!
//! Linking `auxtools` exports `auxtools_init`, `auxtools_shutdown`, and
//! `auxtools_full_shutdown` for DM to call with `call_ext`. Proc hooks work
//! only after `auxtools_init` succeeds. `auxtools_init` returns `SUCCESS`
//! (including when already initialized) or `FAILED (reason)`. Calling
//! `auxtools_init` from a thread other than BYOND's fails without changing
//! state. If initialization fails, `auxtools_init` cleans up what the attempt
//! set up and leaves `auxtools_shutdown` to return
//! `FAILED (already shut down)`. When the failure occurs in an `#[init]`
//! callback, it also drops queued `run_on_byond_thread` work and runs
//! `#[shutdown(world)]` callbacks. A later `auxtools_init` tries again and
//! returns `SUCCESS` or a fresh `FAILED (reason)`, unless a failed attempt
//! could not remove the detours it installed. In that case, every later attempt
//! in the process fails without retrying (`FAILED (an earlier failed
//! initialization could not remove auxtools' detours)`).
//!
//! `auxtools_shutdown` ends the library's work with the current world, running
//! [`#[shutdown(world)]`](macro@shutdown) callbacks and removing hooks. Call it
//! in `/world/Del` and before `/world/Reboot`, then call `auxtools_init` again
//! in the next world's `/world/New`. `auxtools_full_shutdown` also runs
//! [`#[shutdown(library)]`](macro@shutdown) callbacks and is for when the
//! library may be unloaded. Both return `SUCCESS` or `FAILED (reason)`.
//!
//! Only one lifecycle transition runs at a time. A transition covers
//! `auxtools_init`, `auxtools_shutdown`, `auxtools_full_shutdown`, a world-load
//! initialization, `Byond::shut_down_with_world`, and
//! `Byond::shut_down_until_next_world_load`, including their `#[init]` and
//! `#[shutdown]` callbacks and any DM code they call. While one is in progress,
//! `auxtools_init`, `auxtools_shutdown`, and `auxtools_full_shutdown` return
//! `FAILED (...)` without taking effect, `init_on_world_load` returns an error,
//! and the two `Byond` shutdown methods do nothing.
//!
//! Libraries injected before a world loads use [`init_on_world_load`] instead.
//!
//! # Panics
//!
//! Proc hooks, [`byond_ffi_fn!`](byond_ffi_fn) bodies, [`#[init]`](macro@init),
//! [`#[shutdown]`](macro@shutdown),
//! [`#[runtime_handler]`](macro@runtime_handler) callbacks,
//! [`run_on_byond_thread`] work, and [`WorldLoad`] callbacks run
//! inside [`catch_panic`], so unwinding panics do not cross into BYOND. A panic
//! in a raw hook aborts the process. [`catch_panic`] catches only unwinding
//! panics, so a library built with `panic = "abort"` ends the world process on
//! any panic of its own.
//!
//! # Build speed
//!
//! Set `opt-level = 3` under `[profile.dev.package.byond-scan]` in your
//! crate's `Cargo.toml`. Without it, dev builds compile `byond-scan`
//! unoptimized and scanning BYOND's code for internal functions (at the first
//! initialization and again after `auxtools_full_shutdown`) takes several
//! seconds instead of a fraction of a second. The first `Proc::set_bytecode`
//! call in each world scans for additional functions as well. Because Cargo
//! ignores a dependency's own profile settings, your crate must declare this
//! override itself:
//!
//! ```toml
//! [profile.dev.package.byond-scan]
//! opt-level = 3
//! ```

#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod appearance_tables;
mod byond;
mod byond_ffi;
mod byond_thread;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod bytecode_manager;
mod convert;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod debug;
mod error;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod held_releases;
mod hooks;
mod init;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod instruction_hook;
mod list;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod observers;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod pointer;
mod proc;
pub mod raw_types;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod registry;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod runtime_tables;
mod string;
mod symbols;
mod text_macros;
mod value;
mod var_name;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
mod version;
mod weak_value;

#[cfg(feature = "internals")]
pub mod internals;

#[doc(hidden)]
pub mod __macro_support {
	pub use crate::{
		byond_ffi::{byond_return, parse_args, FfiOutput},
		hooks::{CompileTimeHook, RuntimeErrorHook},
		init::{LibraryInitFunc, LibraryShutdownFunc, WorldInitFunc, WorldShutdownFunc}
	};
	pub use inventory;

	pub struct Unpinned(());

	pub const unsafe fn unpinned() -> Unpinned {
		Unpinned(())
	}

	inventory::collect!(Unpinned);
}

use std::{
	any::Any,
	cell::Cell,
	ops::ControlFlow,
	sync::{
		atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
		Mutex, OnceLock, PoisonError
	}
};

/// Exports a function that DM can call with `call_ext`.
///
/// The function's name becomes an exported, unmangled symbol, so it must be
/// unique in the library and must not be `auxtools_init`, `auxtools_shutdown`,
/// or `auxtools_full_shutdown`.
///
/// Supported parameter types:
///
/// - `&str`: receives each DM argument in order, lossily decoded from UTF-8, or
///   `""` if DM passes fewer arguments. The arguments are copied out of BYOND
///   before the body runs, so the body may run DM code (which can free BYOND's
///   strings) without invalidating them.
/// - A trailing `&[&str]`: receives any remaining arguments.
/// - `Byond`: receives a token without consuming a DM argument. If
///   [`Byond::try_new`] fails (for example, when called before
///   `auxtools_init`), the function returns an empty string without running its
///   body.
/// - `Option<Byond>`: receives `Some` or `None` without consuming a DM
///   argument, letting the body handle an unavailable token.
///
/// The return type may be `String`, `&str`, `Vec<u8>`, `&[u8]`, an `Option` of
/// any of those (`None` returns an empty string), or omitted. DM receives the
/// text up to its first NUL byte. The body runs as a closure inside
/// [`catch_panic`], so `return` exits the body and a panic returns an empty
/// string.
///
/// The generated function is `unsafe extern "C"` because it reads the argument
/// pointers BYOND passes. Calling it from Rust is `unsafe`: the arguments must
/// be valid C strings, and the returned string remains valid only until any
/// `byond_ffi_fn!` function is called again on any thread. BYOND's `call_ext`
/// satisfies both requirements. The body itself is not in an `unsafe` context
/// and runs as ordinary safe code. Attributes on the function (such as
/// `#[cfg(...)]` or lint attributes) apply to the generated function, so a
/// `#[cfg(windows)]` function is exported only on Windows.
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// byond_ffi_fn! {
/// 	fn greet(name: &str) -> String {
/// 		format!("Hello, {name}!")
/// 	}
/// }
///
/// byond_ffi_fn! {
/// 	fn world_name(byond: Byond) -> Option<String> {
/// 		byond.world().get_string(byond_string!("name")).ok()
/// 	}
/// }
///
/// byond_ffi_fn! {
/// 	fn initialized(byond: Option<Byond>) -> &'static str {
/// 		if byond.is_some() { "yes" } else { "no" }
/// 	}
/// }
/// ```
///
/// DM calls them with `call_ext("mylib.dll", "greet")("world")`.
pub use auxtools_impl::byond_ffi_fn;
/// Turns a function into a DM proc hook.
///
/// With a proc path, auxtools installs the hook on the first definition of
/// that proc whenever a world initializes. Initialization fails with
/// `could not hook proc PATH: proc not found` if no such proc exists. Other
/// definitions at the same path and overrides on subtypes are separate procs
/// (see [`Byond::hook`]). Without a path, the macro produces a [`ProcHook`]
/// that can be installed with [`Byond::hook`] or [`Proc::hook`].
///
/// Each parameter specifies what it receives:
///
/// - A parameter of type `Byond` receives the token.
/// - `#[src]` and `#[usr]` mark parameters that receive `src` and `usr`.
/// - `#[args]` marks a `&[Value]` parameter that receives all arguments passed
///   by the caller.
/// - Every other parameter receives the next DM argument in order, defaulting
///   to `null` if the caller omitted it.
///
/// Arguments, `src`, and `usr` are converted with [`FromValue`]. A conversion
/// error fails the hook with a message naming the proc and argument, such as
/// `/proc/add_one: argument 1 (x): expected a number, got "abc"`. The hook may
/// declare a return type of `DMResult<T>` (converting `T` with [`IntoValue`])
/// or omit the return type to default to `DMResult<Value>`.
///
/// If the hook returns `Err` or panics, the hooked proc returns `null` and
/// auxtools passes the message to `/proc/auxtools_stack_trace` if the world
/// defines it. The generated hook preserves the function's written visibility,
/// so `#[hook] pub fn` can be used from other modules. Attributes on the
/// function (such as `#[cfg(...)]`, lint attributes, and doc comments) apply to
/// the generated hook, and `#[cfg]` also applies to the registration of a hook
/// with a path.
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// #[hook("/proc/add_one")]
/// fn add_one(x: f32) -> DMResult<f32> {
/// 	Ok(x + 1.0)
/// }
///
/// #[hook("/mob/proc/on_honked")]
/// fn on_honked(#[src] mob: Value, honker: Option<Value>) -> DMResult<()> {
/// 	if let Some(honker) = honker {
/// 		honker.call("laugh", (&mob,))?;
/// 	}
/// 	Ok(())
/// }
/// ```
pub use auxtools_impl::hook;
/// Registers a `fn(Byond) -> Result<(), String>` callback to run on BYOND's
/// thread when auxtools initializes.
///
/// `#[init(library)]` runs at the first initialization after the library loads
/// and the first after `auxtools_full_shutdown`, once proc lookup is ready and
/// `#[hook("...")]` hooks are installed. `#[init(world)]` runs once per world
/// at every initialization, after any `#[init(library)]` callbacks. Any other
/// argument is a compile error, and callbacks of the same kind run in an
/// unspecified order.
///
/// Returning `Err` or panicking (reported as `panicked: MESSAGE`) fails
/// initialization. When a callback fails, auxtools drops work queued with
/// `run_on_byond_thread`, runs `#[shutdown(world)]` callbacks (so an earlier
/// callback can release anything it stored), and releases per-world state,
/// leaving `auxtools_shutdown` to return `FAILED (already shut down)`.
/// `auxtools_init` returns `FAILED (MESSAGE)` to DM, and a later
/// `auxtools_init` tries again. On retry, every `#[init(library)]` callback
/// runs again (including any that already returned `Ok`) until an attempt
/// completes all of them without error. Once all `#[init(library)]` callbacks
/// have succeeded, a failure in an `#[init(world)]` callback does not cause
/// them to run again on the next attempt. With [`init_on_world_load`], the
/// failure is passed to [`WorldLoad`]'s `failed` callback instead, and
/// world-load initialization is not retried automatically.
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// #[init(world)]
/// fn on_world_start(byond: Byond) -> Result<(), String> {
/// 	Ok(())
/// }
///
/// #[shutdown(world)]
/// fn on_world_end(byond: Byond) {}
///
/// #[runtime_handler]
/// fn on_runtime(byond: Byond, message: &str) {
/// 	eprintln!("{message}");
/// }
/// ```
pub use auxtools_impl::init;
/// Sets whether auxtools pins its DLL in memory on Windows.
///
/// Invoke once at module scope with `pin_dll!(true);` (the default) or
/// `pin_dll!(unsafe false);`. The setting is read when the library first
/// initializes, and this macro has no effect on Linux.
///
/// A pinned DLL stays loaded until the process exits, keeping the DLL file
/// locked while DreamDaemon runs. Plain `pin_dll!(false);` is a compile error,
/// and a crate with `#![forbid(unsafe_code)]` cannot unpin.
///
/// # Safety
///
/// Unpinning with `pin_dll!(unsafe false);` causes `auxtools_full_shutdown` to
/// call `FreeLibrary`. The library must guarantee that none of its code runs
/// afterward:
///
/// - All spawned threads must have stopped before `auxtools_full_shutdown`
///   returns.
/// - No frame of the library may be on any stack when BYOND releases the DLL
///   (for example, a hook running DM code that calls `auxtools_full_shutdown`).
pub use auxtools_impl::pin_dll;
/// Registers a `fn(Byond, &str)` callback to receive each BYOND runtime error
/// message on BYOND's thread before BYOND handles it.
///
/// BYOND's text macros are stripped from the message, and panics in the
/// callback are caught. Runtime errors that auxtools catches internally (such
/// as from a failed [`Value::get`]) do not reach the callback. The handler
/// receives errors from the first initialization (or [`init_on_world_load`])
/// until `auxtools_full_shutdown`.
pub use auxtools_impl::runtime_handler;
/// Registers a `fn(Byond)` callback to run on BYOND's thread when auxtools
/// shuts down.
///
/// `#[shutdown(world)]` runs on every world shutdown (`auxtools_shutdown`,
/// `auxtools_full_shutdown` while a world is initialized,
/// [`Byond::shut_down_with_world`], and
/// [`Byond::shut_down_until_next_world_load`]) while the world's values and
/// `byond_string!` names are still valid. Drop any retained `Value`s here.
///
/// `#[shutdown(library)]` runs during `auxtools_full_shutdown`, after any
/// world shutdown completes and auxtools' detours are disabled, just before
/// the library may be unloaded. Because the detours are already disabled,
/// calls into BYOND that read or modify values (such as `Value::get`) return
/// `Err` inside this callback. Stop any spawned threads here. Panics in
/// shutdown callbacks are caught and ignored.
pub use auxtools_impl::shutdown;
pub(crate) use byond::ByondStatic;
pub use byond::{Byond, ByondCell, ByondUnavailable};
pub use convert::{FromValue, IntoArgs, IntoValue};
pub use error::{DMResult, Error, ErrorKind};
pub use hooks::{HookCall, HookFailure, ProcHook, RawProcHook};
use init::{get_init_level, set_init_level, InitLevel};
pub use list::{List, ListIndex, ListIter};
pub use proc::Proc;
pub use raw_types::{procs::ProcId, strings::StringId};
pub use string::StringRef;
pub use value::Value;
pub use var_name::{IntoVarName, VarName};
pub use weak_value::WeakValue;

extern crate self as auxtools;

#[cfg(windows)]
extern crate winapi;

#[cfg(windows)]
fn pin_dll() -> Result<(), ()> {
	unsafe {
		use winapi::um::libloaderapi::{GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN};
		let mut module = std::ptr::null_mut();

		let unpinned = inventory::iter::<__macro_support::Unpinned>().next().is_some();
		let flags = match unpinned {
			false => GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
			true => GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
		};

		let res = GetModuleHandleExW(flags, pin_dll as *const _, &mut module);

		if res == 0 {
			return Err(());
		}
		FREE_AT_FULL_SHUTDOWN.store(unpinned, Ordering::Relaxed);
	}
	Ok(())
}

#[cfg(windows)]
static FREE_AT_FULL_SHUTDOWN: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
const fn pin_dll() -> Result<(), ()> {
	Ok(())
}

#[cfg(windows)]
fn unpin_dll() -> bool {
	if !FREE_AT_FULL_SHUTDOWN.swap(false, Ordering::Relaxed) {
		return true;
	}
	unsafe {
		use winapi::um::libloaderapi::{
			FreeLibrary, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT
		};
		let mut module = std::ptr::null_mut();
		let found = GetModuleHandleExW(
			GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
			pin_dll as *const _,
			&mut module
		);
		if found == 0 {
			return false;
		}
		FreeLibrary(module);
	}
	true
}

#[cfg(unix)]
const fn unpin_dll() -> bool {
	true
}

/// Runs `work` and catches any unwinding panic.
///
/// Returns `Ok` with the return value of `work`, or `Err` with the panic
/// payload (inspectable with [`panic_message`]) if `work` unwinds. A panic
/// that unwinds across an `extern "C"` boundary into BYOND aborts the world
/// process. Because auxtools already runs hooks and registered callbacks
/// inside `catch_panic`, this is primarily needed for a library's own
/// `extern "C"` functions.
///
/// `work` does not require `UnwindSafe` (it is wrapped in
/// `AssertUnwindSafe`), so the caller is responsible for any state left
/// inconsistent by a panic. Only unwinding panics are caught, so a library
/// built with `panic = "abort"` still aborts the process.
///
/// # Examples
///
/// ```no_run
/// if let Err(payload) = auxtools::catch_panic(|| panic!("oops")) {
/// 	eprintln!("{}", auxtools::panic_message(&*payload));
/// }
/// ```
pub fn catch_panic<R>(work: impl FnOnce() -> R) -> Result<R, Box<dyn Any + Send>> {
	std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
}

/// Extracts a human-readable message from a panic payload.
///
/// Pass `&*payload` from the `Err` returned by [`catch_panic`]. Returns the
/// message text when the payload is a `&str` or `String` (as produced by
/// `panic!`), or `"no message"` otherwise.
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
	let message = payload.downcast_ref::<&str>().copied();
	let message = message.or_else(|| payload.downcast_ref::<String>().map(String::as_str));
	message.unwrap_or("no message").to_owned()
}

static IN_TRANSITION: AtomicBool = AtomicBool::new(false);
const IN_TRANSITION_MESSAGE: &str = "auxtools is already initializing or shutting down";

struct Transition;

impl Transition {
	fn begin() -> Option<Transition> {
		match IN_TRANSITION.swap(true, Ordering::Acquire) {
			true => None,
			false => Some(Transition)
		}
	}
}

impl Drop for Transition {
	fn drop(&mut self) {
		IN_TRANSITION.store(false, Ordering::Release);
	}
}

byond_ffi_fn! {
	fn auxtools_init() -> String {
		match init_auxtools() {
			Ok(()) => "SUCCESS".to_owned(),
			Err(e) => format!("FAILED ({})", e)
		}
	}
}

fn init_auxtools() -> Result<(), String> {
	let Some(_transition) = Transition::begin() else {
		return Err(IN_TRANSITION_MESSAGE.to_owned());
	};
	try_init_with(None)
}

fn try_init_with(prepare: Option<fn(Byond) -> Result<(), String>>) -> Result<(), String> {
	let started = get_init_level();
	let result = catch_panic(|| init_with(prepare)).unwrap_or_else(|panic| Err(format!("panicked: {}", panic_message(&*panic))));
	if result.is_err() && started != InitLevel::None {
		roll_back_world(get_init_level());
	}
	result
}

fn roll_back_world(reached: InitLevel) {
	let Ok(byond) = Byond::try_new() else {
		return;
	};
	if reached == InitLevel::None {
		shutdown_partial(byond);
	} else {
		forget_world(byond);
	}
}

fn init_with(prepare: Option<fn(Byond) -> Result<(), String>>) -> Result<(), String> {
	byond_thread::record()?;
	if get_init_level() == InitLevel::None {
		return Ok(());
	}

	let mut did_world = false;

	if get_init_level() == InitLevel::Full {
		init_full()?;
		LIBRARY_INIT_FUNCS_PENDING.store(true, Ordering::Relaxed);
	}
	version::select_layouts();

	let byond = Byond::try_new().map_err(|e| e.to_string())?;

	if get_init_level() == InitLevel::Partial {
		did_world = true;

		symbols::resolve_partial()?;

		proc::populate_procs(byond)?;
		bytecode_manager::init(byond)?;
		var_name::intern_all(byond)?;

		if let Some(prepare) = prepare {
			prepare(byond)?;
		}

		for cthook in inventory::iter::<hooks::CompileTimeHook> {
			hooks::hook_path(byond, cthook.proc_path, cthook.hook).map_err(|e| format!("could not hook proc {}: {:?}", cthook.proc_path, e))?;
		}
		set_init_level(InitLevel::None);
	}

	if LIBRARY_INIT_FUNCS_PENDING.load(Ordering::Relaxed) {
		init::run_library_init(byond)?;
		LIBRARY_INIT_FUNCS_PENDING.store(false, Ordering::Relaxed);
	}

	if did_world {
		init::run_world_init(byond)?;
	}

	Ok(())
}

fn init_full() -> Result<(), String> {
	if hooks::detours_stuck() {
		return Err("an earlier failed initialization could not remove auxtools' detours".to_owned());
	}
	let result = catch_panic(init_full_stages).unwrap_or_else(|panic| Err(format!("panicked: {}", panic_message(&*panic))));
	if result.is_err() {
		hooks::remove_failed_detours();
		if !hooks::detours_stuck() {
			unpin_dll();
		}
	}
	result
}

pub(crate) static FAIL_NEXT_PROCESS_INIT: AtomicBool = AtomicBool::new(false);

fn init_full_stages() -> Result<(), String> {
	version::init()?;
	symbols::resolve_full()?;
	pin_dll().map_err(|()| "could not pin the library in memory".to_owned())?;
	hooks::init()?;
	instruction_hook::init()?;
	if FAIL_NEXT_PROCESS_INIT.swap(false, Ordering::Relaxed) {
		return Err("asked to fail by internals::testing::fail_next_process_init".to_owned());
	}

	set_init_level(InitLevel::Partial);
	Ok(())
}

/// The proc call that completed a world-load initialization, passed to
/// [`WorldLoad`]'s `ready` callback.
pub struct Starting {
	proc: ProcId,
	runs_new_code: Cell<bool>,
	byond: Byond
}

impl Starting {
	/// Returns the ID of the proc whose call completed initialization.
	///
	/// The ID may not correspond to any proc in BYOND's proc table, such as
	/// during the world's global initialization.
	pub const fn proc_id(&self) -> ProcId {
		self.proc
	}

	/// Returns the proc whose call completed the initialization.
	///
	/// Returns `None` if that proc is not in BYOND's proc table.
	pub fn proc(&self) -> Option<Proc> {
		Proc::from_id(self.byond, self.proc)
	}

	/// Makes the proc call that completed initialization run the proc's current
	/// code instead of the code it started with.
	///
	/// Call this after replacing the code of [`Starting::proc`]. It is needed
	/// only on Linux before BYOND build 1664, where the call's frame already
	/// exists at its first instruction. On other builds, the call has not
	/// started yet and runs the current code automatically. The frame keeps its
	/// existing local variable slots, so the replacement code must not require
	/// more of them.
	pub fn run_new_code(&self) {
		self.runs_new_code.set(true);
	}
}

/// Callbacks for [`init_on_world_load`].
///
/// The callbacks are function pointers, so a `WorldLoad` can be a `static`.
/// They run on BYOND's thread during the proc call that completes
/// initialization, and again for each subsequent world armed with
/// [`Byond::shut_down_until_next_world_load`].
pub struct WorldLoad {
	/// Runs once proc lookup and `byond_string!` names are ready, before
	/// `#[hook("...")]` hooks are installed and `#[init]` callbacks run.
	///
	/// Returning `Err` or panicking fails initialization.
	pub prepare: fn(Byond) -> Result<(), String>,
	/// Runs after the initialization succeeds, with the proc call that
	/// completed it.
	///
	/// Panics are caught and ignored.
	pub ready: fn(Byond, &Starting),
	/// Runs with the error message when the initialization fails, after the
	/// hooks and the proc lookup are cleared.
	///
	/// Panics are caught and ignored.
	pub failed: fn(Byond, &str)
}

static WORLD_LOAD: OnceLock<&'static WorldLoad> = OnceLock::new();
pub(crate) static WORLD_LOAD_PENDING: AtomicBool = AtomicBool::new(false);
static LIBRARY_INIT_FUNCS_PENDING: AtomicBool = AtomicBool::new(false);
static ENDING_WORLD: Mutex<Option<(ProcId, runtime_tables::ProcEntryWords)>> = Mutex::new(None);

/// Initializes auxtools before a world loads, for a library injected into
/// BYOND rather than initialized by `auxtools_init`.
///
/// Reads the BYOND build, scans BYOND's code for internal functions, and
/// installs auxtools' detours on the calling thread. The scan is slow in an
/// unoptimized build (see the crate documentation). The rest of initialization
/// runs on BYOND's thread at the first call on the world, before global
/// initialization (after BYOND has loaded the map). If it fails,
/// [`WorldLoad`]'s `failed` callback runs and world-load initialization is not
/// retried automatically. Afterward, `Byond::shut_down_until_next_world_load`
/// and `Byond::shut_down_with_world` do nothing, and an `auxtools_init` call
/// from DM runs the per-world stage again without `prepare`.
///
/// The detours are stored in thread-local storage on the calling thread. If
/// `auxtools_full_shutdown` later runs on another thread, it returns
/// `FAILED (...)` to DM and leaves the detours installed.
///
/// # Errors
///
/// Returns an error if `init_on_world_load` has been called before (even if
/// that call failed), if auxtools has already been initialized in this process
/// (by `auxtools_init`, even if shut down since), if auxtools is initializing
/// or shutting down, if the BYOND build is not supported, if a required BYOND
/// function cannot be found, or if pinning the DLL fails on Windows.
pub fn init_on_world_load(on_load: &'static WorldLoad) -> Result<(), String> {
	let Some(_transition) = Transition::begin() else {
		return Err(IN_TRANSITION_MESSAGE.to_owned());
	};
	if get_init_level() != InitLevel::Full || byond_thread::recorded() {
		return Err("auxtools has already been initialized".to_owned());
	}
	if WORLD_LOAD.set(on_load).is_err() {
		return Err("already waiting for the world to load".to_owned());
	}

	init_full()?;

	LIBRARY_INIT_FUNCS_PENDING.store(true, Ordering::Relaxed);
	WORLD_LOAD_PENDING.store(true, Ordering::Relaxed);
	Ok(())
}

pub(crate) fn shut_down_until_next_world_load(byond: Byond, sentinel_proc: Option<&Proc>) {
	if WORLD_LOAD.get().is_none() || get_init_level() != InitLevel::None {
		return;
	}
	let Some(_transition) = Transition::begin() else {
		return;
	};
	*ENDING_WORLD.lock().unwrap_or_else(PoisonError::into_inner) =
		sentinel_proc.and_then(|proc| Some((proc.id(), unsafe { runtime_tables::proc_entry(proc.id()) }?)));
	shutdown_partial(byond);
	WORLD_LOAD_PENDING.store(true, Ordering::Relaxed);
}

pub(crate) fn shut_down_with_world(byond: Byond) {
	if WORLD_LOAD.get().is_none() || get_init_level() != InitLevel::None {
		return;
	}
	let Some(_transition) = Transition::begin() else {
		return;
	};
	shutdown_partial(byond);
}

pub(crate) static PROC_CALLS: AtomicU32 = AtomicU32::new(0);

/// Returns a wrapping count of proc calls, safe to read from any thread.
///
/// The count is never reset, even across shutdowns, and serves as a sign of
/// life rather than an exact tally. On Linux before BYOND build 1664, a call
/// that goes through BYOND's call function is counted again when its first
/// instruction runs.
pub fn proc_calls() -> u32 {
	PROC_CALLS.load(Ordering::Relaxed)
}

type Work = Box<dyn FnMut(Byond) -> ControlFlow<()> + Send>;

static PROC_CALL_WORK: Mutex<Vec<Work>> = Mutex::new(Vec::new());
pub(crate) static PROC_CALL_WORK_PENDING: AtomicU8 = AtomicU8::new(0);
const QUEUED_WORK: u8 = 1;
const OBSERVERS_ARMED: u8 = 2;

pub(crate) fn set_observers_armed(armed: bool) {
	if armed {
		PROC_CALL_WORK_PENDING.fetch_or(OBSERVERS_ARMED, Ordering::Relaxed);
	} else {
		PROC_CALL_WORK_PENDING.fetch_and(!OBSERVERS_ARMED, Ordering::Relaxed);
	}
}

/// Schedules `work` to run on BYOND's thread before the next proc call and
/// before each subsequent proc call until it returns `ControlFlow::Break(())`.
///
/// Callable from any thread. A panic in `work` is caught and treated as
/// `ControlFlow::Break(())`. `work` may call DM procs and queue additional
/// work.
///
/// Work queued before auxtools' first initialization waits until auxtools'
/// detours are installed. While a world-load initialization is pending, queued
/// work waits for the first call on the world and runs before that
/// initialization. Every shutdown clears the queue.
pub fn run_on_byond_thread(work: impl FnMut(Byond) -> ControlFlow<()> + Send + 'static) {
	let mut queue = PROC_CALL_WORK.lock().unwrap_or_else(PoisonError::into_inner);
	queue.push(Box::new(work));
	PROC_CALL_WORK_PENDING.fetch_or(QUEUED_WORK, Ordering::Relaxed);
}

pub(crate) fn on_proc_call(byond: Byond, proc: ProcId, src: raw_types::values::ValueTag) -> bool {
	PROC_CALLS.store(PROC_CALLS.load(Ordering::Relaxed).wrapping_add(1), Ordering::Relaxed);
	if WORLD_LOAD_PENDING.load(Ordering::Relaxed) && src != raw_types::values::ValueTag::World {
		return false;
	}
	if PROC_CALL_WORK_PENDING.load(Ordering::Relaxed) & QUEUED_WORK != 0 {
		let work = std::mem::take(&mut *PROC_CALL_WORK.lock().unwrap_or_else(PoisonError::into_inner));
		let waiting: Vec<Work> = work
			.into_iter()
			.filter_map(|mut work| match catch_panic(|| work(byond)) {
				Ok(ControlFlow::Continue(())) => Some(work),
				_ => None
			})
			.collect();
		let mut queue = PROC_CALL_WORK.lock().unwrap_or_else(PoisonError::into_inner);
		queue.extend(waiting);
		if queue.is_empty() {
			PROC_CALL_WORK_PENDING.fetch_and(!QUEUED_WORK, Ordering::Relaxed);
		} else {
			PROC_CALL_WORK_PENDING.fetch_or(QUEUED_WORK, Ordering::Relaxed);
		}
	}

	if !WORLD_LOAD_PENDING.load(Ordering::Relaxed) {
		return false;
	}
	{
		let mut ending = ENDING_WORLD.lock().unwrap_or_else(PoisonError::into_inner);
		if let Some((id, entry)) = *ending {
			if unsafe { runtime_tables::proc_entry(id) } == Some(entry) {
				return false;
			}
		}
		*ending = None;
	}
	let Some(transition) = Transition::begin() else {
		return false;
	};
	WORLD_LOAD_PENDING.store(false, Ordering::Relaxed);
	let Some(on_load) = WORLD_LOAD.get() else {
		return false;
	};

	let initialized = try_init_with(Some(on_load.prepare));
	drop(transition);
	match initialized {
		Ok(()) => {
			let starting = Starting {
				proc,
				runs_new_code: Cell::new(false),
				byond
			};
			let _ = catch_panic(|| (on_load.ready)(byond, &starting));
			starting.runs_new_code.get()
		}
		Err(e) => {
			let _ = catch_panic(|| (on_load.failed)(byond, &e));
			false
		}
	}
}

byond_ffi_fn! {
	fn auxtools_shutdown(byond: Option<Byond>) -> String {
		let Some(byond) = byond.filter(|_| get_init_level() == InitLevel::None) else {
			return "FAILED (already shut down)".to_owned();
		};
		let Some(_transition) = Transition::begin() else {
			return format!("FAILED ({})", IN_TRANSITION_MESSAGE);
		};
		shutdown_partial(byond);
		"SUCCESS".to_owned()
	}
}

fn shutdown_partial(byond: Byond) {
	drop_queued_work();
	init::run_world_shutdown(byond);
	forget_world(byond);
	set_init_level(InitLevel::Partial);
	drop_queued_work();
}

fn drop_queued_work() {
	let mut queue = PROC_CALL_WORK.lock().unwrap_or_else(PoisonError::into_inner);
	let work = std::mem::take(&mut *queue);
	PROC_CALL_WORK_PENDING.fetch_and(!QUEUED_WORK, Ordering::Relaxed);
	drop(queue);
	drop(work);
}

fn forget_world(byond: Byond) {
	held_releases::world_ended();
	var_name::forget_all(byond);
	bytecode_manager::shutdown(byond);
	debug::clear_local_names(byond);
	runtime_tables::reset();

	hooks::clear_hooks(byond);
	proc::clear_procs(byond);

	unsafe {
		raw_types::funcs::VARIABLE_NAME_ENTRIES = std::ptr::null();
		raw_types::funcs::VARIABLE_NAME_COUNT = std::ptr::null();
	}
}

byond_ffi_fn! {
	fn auxtools_full_shutdown() -> String {
		let byond = match Byond::try_new() {
			Ok(byond) => byond,
			Err(ByondUnavailable::OffThread) => return "FAILED (not on BYOND's thread)".to_owned(),
			Err(_) => return "FAILED (already shut down)".to_owned()
		};
		let Some(_transition) = Transition::begin() else {
			return format!("FAILED ({})", IN_TRANSITION_MESSAGE);
		};
		if get_init_level() == InitLevel::None {
			shutdown_partial(byond);
		}
		if let Err(e) = hooks::shutdown() {
			return format!("FAILED ({})", e);
		}
		set_init_level(InitLevel::Full);
		init::run_library_shutdown(byond);
		drop_queued_work();

		if !unpin_dll() {
			return "FAILED (could not unpin the library from memory)".to_owned();
		}
		"SUCCESS".to_owned()
	}
}

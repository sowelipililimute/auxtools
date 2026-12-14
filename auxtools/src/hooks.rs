use std::{
	cell::RefCell,
	ffi::{c_void, CStr},
	os::raw::c_char,
	rc::Rc
};

use retour::RawDetour;

use crate::{proc::Proc, raw_types, value::Value, Byond, ByondStatic, DMResult, Error};

pub struct CompileTimeHook {
	pub proc_path: &'static str,
	pub hook: ProcHook
}

inventory::collect!(CompileTimeHook);

pub struct RuntimeErrorHook(pub fn(Byond, &str));
inventory::collect!(RuntimeErrorHook);

extern "C" {
	static mut call_proc_by_id_original: *const c_void;

	static mut runtime_original: *const c_void;
	fn runtime_hook(error: *const c_char);

	static runtime_intercepted: bool;
	static mut runtime_detour_enabled: bool;

	fn call_proc_by_id_hook_trampoline(
		usr: raw_types::values::Value,
		proc_type: u32,
		proc_id: raw_types::procs::ProcId,
		override_depth: u32,
		src: raw_types::values::Value,
		args: *mut raw_types::values::Value,
		args_count_l: usize,
		callback: u32,
		callback_value: u32
	) -> raw_types::values::Value;
}

#[cfg(unix)]
extern "C" {
	pub(crate) static mut call_parent_handler_byond: *const c_void;
	pub(crate) static mut resolve_proc_by_name_byond: *const c_void;
	static mut call_parent_handler_original: *const c_void;
	fn call_parent_handler_hook();
}

struct Detours {
	pub runtime_detour: Option<RawDetour>,
	pub call_proc_detour: Option<RawDetour>,
	#[cfg(unix)]
	pub call_parent_detour: Option<RawDetour>
}

impl Detours {
	pub const fn new() -> Self {
		Self {
			runtime_detour: None,
			call_proc_detour: None,
			#[cfg(unix)]
			call_parent_detour: None
		}
	}
}

thread_local!(static DETOURS: RefCell<Detours> = const { RefCell::new(Detours::new()) });

/// Reason a proc hook installation failed.
///
/// Both `Display` and `Debug` format a short message such as `proc not found`,
/// which initialization errors include.
#[non_exhaustive]
pub enum HookFailure {
	/// No proc exists at the given path, or the proc no longer exists.
	///
	/// Formats as `proc not found`.
	ProcNotFound,
	/// This library already has a managed or raw hook on the proc.
	///
	/// Hooks installed by other auxtools libraries in the same world are not
	/// visible. Formats as `proc is already hooked`.
	AlreadyHooked,
	/// No world is initialized, so no proc can be hooked.
	///
	/// Formats as `no world is initialized`.
	NoWorld,
	/// Proc calls on this BYOND build bypass the call detour, so raw hooks
	/// cannot run.
	///
	/// Returned by `Proc::hook_raw` on Linux BYOND builds before `516.1664`.
	/// Managed hooks still work on those builds because they run from the frame
	/// BYOND has already set up, which owns the arguments a raw hook would
	/// release. Formats as
	/// `proc calls bypass the call detour on this BYOND build` with `Debug`.
	CallsBypassDetour
}

impl std::fmt::Debug for HookFailure {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::ProcNotFound => write!(f, "proc not found"),
			Self::AlreadyHooked => write!(f, "proc is already hooked"),
			Self::NoWorld => write!(f, "no world is initialized"),
			Self::CallsBypassDetour => write!(f, "proc calls bypass the call detour on this BYOND build")
		}
	}
}

impl std::fmt::Display for HookFailure {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		std::fmt::Debug::fmt(self, f)
	}
}

impl std::error::Error for HookFailure {}

pub(crate) fn init() -> Result<(), String> {
	unsafe {
		let runtime = detour("runtime", raw_types::funcs::runtime_byond, runtime_hook as *const ())?;
		runtime_original = runtime.trampoline() as *const () as *const c_void;

		let call_proc = detour(
			"call_proc_by_id",
			raw_types::funcs::call_proc_by_id_byond,
			call_proc_by_id_entry as *const ()
		)?;
		call_proc_by_id_original = call_proc.trampoline() as *const () as *const c_void;

		#[cfg(unix)]
		let call_parent = if calls_bypass_detour() {
			None
		} else {
			let call_parent = detour("call_parent_handler", call_parent_handler_byond, call_parent_handler_hook as *const ())?;
			call_parent_handler_original = call_parent.trampoline() as *const () as *const c_void;
			Some(call_parent)
		};

		DETOURS.with(|detours_cell| {
			let mut detours = detours_cell.try_borrow_mut().map_err(|_| "the detours are busy".to_owned())?;
			detours.runtime_detour = Some(runtime);
			detours.call_proc_detour = Some(call_proc);
			#[cfg(unix)]
			{
				detours.call_parent_detour = call_parent;
			}
			let installed = detours.installed();
			if let Err(e) = enable_all(&installed) {
				drop(installed);
				leak_if_still_enabled(&mut detours);
				return Err(e);
			}
			runtime_detour_enabled = true;
			Ok(())
		})
	}
}

unsafe fn detour(name: &str, target: *const c_void, hook: *const ()) -> Result<RawDetour, String> {
	RawDetour::new(target as *const (), hook).map_err(|e| format!("could not detour {name}: {e}"))
}

unsafe fn enable_all(detours: &[&RawDetour]) -> Result<(), String> {
	for (enabled, detour) in detours.iter().enumerate() {
		if let Err(e) = detour.enable() {
			for earlier in &detours[..enabled] {
				let _ = earlier.disable();
			}
			return Err(format!("could not enable auxtools' detours: {e}"));
		}
	}
	Ok(())
}

static DETOURS_STUCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn detours_stuck() -> bool {
	DETOURS_STUCK.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn remove_failed_detours() {
	let removed = DETOURS.with(|detours_cell| {
		let Ok(detours) = detours_cell.try_borrow() else {
			return false;
		};
		let installed = detours.installed();
		let removed = installed.iter().all(|detour| !detour.is_enabled() || unsafe { detour.disable() }.is_ok());
		if removed {
			unsafe {
				runtime_detour_enabled = false;
			}
		}
		removed
	});
	if !removed {
		DETOURS_STUCK.store(true, std::sync::atomic::Ordering::Relaxed);
	}
}

fn leak_if_still_enabled(detours: &mut Detours) {
	if detours.installed().iter().any(|detour| detour.is_enabled()) {
		DETOURS_STUCK.store(true, std::sync::atomic::Ordering::Relaxed);
		std::mem::forget(std::mem::replace(detours, Detours::new()));
	} else {
		*detours = Detours::new();
	}
}

impl Detours {
	fn installed(&self) -> Vec<&RawDetour> {
		let detours = [&self.runtime_detour, &self.call_proc_detour];
		#[cfg(unix)]
		let detours = [detours[0], detours[1], &self.call_parent_detour];
		detours.into_iter().flatten().collect()
	}
}

pub(crate) fn intercepts_runtimes() -> bool {
	unsafe { runtime_detour_enabled }
}

pub(crate) fn shutdown() -> Result<(), String> {
	DETOURS.with(|detours_cell| {
		let detours = detours_cell.try_borrow().map_err(|_| "the detours are busy".to_owned())?;
		let installed = detours.installed();
		if installed.is_empty() {
			return Err("auxtools' detours were installed on another thread".to_owned());
		}
		unsafe {
			if let Some(runtime) = &detours.runtime_detour {
				runtime.disable().map_err(|e| e.to_string())?;
				runtime_detour_enabled = false;
			}
			for detour in installed {
				detour.disable().map_err(|e| e.to_string())?;
			}
		}
		Ok(())
	})
}

/// A managed proc hook that runs in place of a proc's DM code.
///
/// Install one with [`Byond::hook`] or [`Proc::hook`], or generate one from a
/// regular function with [`#[hook]`](macro@crate::hook). While a proc is
/// hooked, every call runs the hook on BYOND's thread instead of the proc's
/// code, passing `src`, `usr`, and the call arguments in a [`HookCall`].
///
/// Returning `Ok(value)` returns `value` to DM. Returning `Err` or panicking
/// (formatted as `panicked: MESSAGE`) returns `null` without raising a BYOND
/// runtime error. If the world defines `/proc/auxtools_stack_trace`, auxtools
/// calls it with `MESSAGE HookPath: PATH`, where `PATH` is the hooked proc's
/// path.
///
/// Calling the hooked proc from inside its own hook invokes the hook again.
pub type ProcHook = fn(Byond, &HookCall) -> DMResult<Value>;

/// The `src`, `usr`, and arguments of a call to a hooked proc.
pub struct HookCall {
	src: Value,
	usr: Value,
	args: Vec<Value>,
	path: Rc<str>
}

impl HookCall {
	/// Returns the call's `src`, which may be `null`.
	pub const fn src(&self) -> &Value {
		&self.src
	}

	/// Returns the call's `usr`, which may be `null`.
	pub const fn usr(&self) -> &Value {
		&self.usr
	}

	/// Returns the arguments passed by the caller.
	///
	/// Omitted arguments are not included, so this slice may be shorter than
	/// the proc's parameter list.
	pub fn args(&self) -> &[Value] {
		&self.args
	}

	/// Returns the path of the hooked proc without `/proc/` or `/verb/`
	/// segments.
	pub fn proc_path(&self) -> &str {
		&self.path
	}
}

/// A raw proc hook invoked by BYOND's `call_proc_by_id` with raw values before
/// the proc's DM code runs.
///
/// Install one with [`Proc::hook_raw`]. A raw hook receives `out`, `src`,
/// `usr`, `args`, `arg_count`, `proc_type`, `override_depth`, and the called
/// proc's ID. It receives no [`Byond`] token, and auxtools does not catch its
/// panics: panicking in a raw hook aborts the process because unwinding cannot
/// cross `extern "C"`.
///
/// Return `1` to indicate that the hook handled the call. The hook must then
/// write a value holding one reference into `out` (numbers require none) and
/// release each of the `arg_count` arguments in `args` once, matching BYOND's
/// own `call_proc_by_id` (for example, via `drop(Value::from_raw_owned(arg))`).
/// To transfer a [`Value`] into `out`, copy [`Value::raw`] and pass the
/// `Value` to `std::mem::forget` so its reference moves to `out`. If the
/// caller passed a callback or set the discard bit (`0x04`) in `proc_type`,
/// auxtools runs the callback and releases the result so a raw `New()` hook
/// invoked by `new` does not leak it.
///
/// Return any other value to let BYOND execute the proc's DM code without
/// writing `out` or releasing any arguments. BYOND's `call_proc_by_id` then
/// receives the original arguments. Return `2` when the hook already did part
/// of the call's work, such as running native code that gave up partway: the
/// call profiler then bills the hook's time and the DM code's to one hooked
/// sample. Any other answer tells the observers in `internals::observers`
/// that the hook did nothing, so the call profiler restarts the call's sample
/// after the hook returns and the unhandled call observer runs.
///
/// When the arglist bit (`0x08`) of `proc_type` is set, BYOND has not expanded
/// the arguments and `args` holds the list passed to `arglist()`. A hook that
/// does not expand `arglist()` itself should return `0` for such calls.
pub type RawProcHook = unsafe extern "C" fn(
	out: *mut raw_types::values::Value,
	src: raw_types::values::Value,
	usr: raw_types::values::Value,
	args: *const raw_types::values::Value,
	arg_count: u32,
	proc_type: u32,
	override_depth: u32,
	proc_id: crate::ProcId
) -> u8;

#[derive(Clone)]
enum Hook {
	Managed(ProcHook, Rc<str>),
	Raw(RawProcHook)
}

static PROC_HOOKS: ByondStatic<RefCell<Vec<Option<Hook>>>> = ByondStatic::new(RefCell::new(Vec::new()));

static mut HOOKED_LOW_WORDS: [u8; 0x10000] = [0; 0x10000];

const RETURN_ADDRESS_SIZE: usize = size_of::<u32>();
#[cfg(unix)]
const HIDDEN_RETURN_BUFFER_SIZE: usize = size_of::<*mut raw_types::values::Value>();
#[cfg(windows)]
const HIDDEN_RETURN_BUFFER_SIZE: usize = 0;
const PROC_ID_ARGUMENT: usize = RETURN_ADDRESS_SIZE + HIDDEN_RETURN_BUFFER_SIZE + size_of::<raw_types::values::Value>() + size_of::<u32>();

#[cfg(unix)]
#[unsafe(naked)]
unsafe extern "C" fn call_proc_by_id_entry() {
	core::arch::naked_asm!(
		"cmp byte ptr [{work}], 0",
		"jne 2f",
		"cmp byte ptr [{load}], 0",
		"jne 2f",
		"cmp byte ptr [{intercepted}], 0",
		"jne 2f",
		"movzx eax, word ptr [esp + {proc_id}]",
		"cmp byte ptr [{hooked} + eax], 0",
		"jne 2f",
		"inc dword ptr [{calls}]",
		"push ebp",
		"push ebx",
		"push esi",
		"push edi",
		"sub esp, 12",
		".rept 12",
		"push dword ptr [esp + 76]",
		".endr",
		"call dword ptr [{original}]",
		"add esp, 56",
		"pop edi",
		"pop esi",
		"pop ebx",
		"pop ebp",
		"ret 4",
		"2:",
		"jmp {trampoline}",
		work = sym crate::PROC_CALL_WORK_PENDING,
		load = sym crate::WORLD_LOAD_PENDING,
		intercepted = sym runtime_intercepted,
		proc_id = const PROC_ID_ARGUMENT,
		hooked = sym HOOKED_LOW_WORDS,
		calls = sym crate::PROC_CALLS,
		original = sym call_proc_by_id_original,
		trampoline = sym call_proc_by_id_hook_trampoline
	)
}

#[cfg(windows)]
#[unsafe(naked)]
unsafe extern "C" fn call_proc_by_id_entry() {
	core::arch::naked_asm!(
		"cmp byte ptr [{work}], 0",
		"jne 2f",
		"cmp byte ptr [{load}], 0",
		"jne 2f",
		"cmp byte ptr [{intercepted}], 0",
		"jne 2f",
		"movzx eax, word ptr [esp + {proc_id}]",
		"cmp byte ptr [{hooked} + eax], 0",
		"jne 2f",
		"inc dword ptr [{calls}]",
		"jmp dword ptr [{original}]",
		"2:",
		"jmp {trampoline}",
		work = sym crate::PROC_CALL_WORK_PENDING,
		load = sym crate::WORLD_LOAD_PENDING,
		intercepted = sym runtime_intercepted,
		proc_id = const PROC_ID_ARGUMENT,
		hooked = sym HOOKED_LOW_WORDS,
		calls = sym crate::PROC_CALLS,
		original = sym call_proc_by_id_original,
		trampoline = sym call_proc_by_id_hook_trampoline
	)
}

pub(crate) fn mark_low_word(id: raw_types::procs::ProcId) {
	unsafe {
		let count = &mut HOOKED_LOW_WORDS[id.0 as usize & 0xFFFF];
		*count = count.saturating_add(1);
	}
}

pub(crate) fn unmark_low_word(id: raw_types::procs::ProcId) {
	unsafe {
		let count = &mut HOOKED_LOW_WORDS[id.0 as usize & 0xFFFF];
		if *count != u8::MAX {
			*count -= 1;
		}
	}
}

fn hook_at(byond: Byond, id: raw_types::procs::ProcId) -> Option<Hook> {
	PROC_HOOKS.get(byond).borrow().get(id.0 as usize).cloned().flatten()
}

fn hook_by_id(byond: Byond, id: raw_types::procs::ProcId, hook: Hook) -> Result<(), HookFailure> {
	let mut hooks = PROC_HOOKS.get(byond).borrow_mut();
	let index = id.0 as usize;
	if index >= hooks.len() {
		hooks.resize(index + 1, None);
	}
	if hooks[index].is_some() {
		return Err(HookFailure::AlreadyHooked);
	}
	hooks[index] = Some(hook);
	mark_low_word(id);
	Ok(())
}

fn unhook_by_id(byond: Byond, id: raw_types::procs::ProcId) -> bool {
	let mut hooks = PROC_HOOKS.get(byond).borrow_mut();
	let removed = hooks.get_mut(id.0 as usize).and_then(Option::take).is_some();
	if removed {
		unmark_low_word(id);
	}
	removed
}

pub(crate) fn clear_hooks(byond: Byond) {
	let cleared = std::mem::take(&mut *PROC_HOOKS.get(byond).borrow_mut());
	unsafe {
		HOOKED_LOW_WORDS.fill(0);
	}
	crate::observers::clear(byond);
	drop(cleared);
}

pub(crate) fn hook_path(byond: Byond, path: &str, hook: ProcHook) -> Result<(), HookFailure> {
	if !crate::proc::tables_live(byond) {
		return Err(HookFailure::NoWorld);
	}
	match crate::proc::find_override(byond, path, 0) {
		Some(proc) => proc.hook(hook),
		None => Err(HookFailure::ProcNotFound)
	}
}

pub(crate) fn unhook_path(byond: Byond, path: &str) -> bool {
	crate::proc::find_override(byond, path, 0).is_some_and(|proc| proc.unhook())
}

impl Proc {
	fn hookable(&self) -> Result<(), HookFailure> {
		if !crate::proc::tables_live(self.byond()) {
			return Err(HookFailure::NoWorld);
		}
		if self.entry().is_null() {
			return Err(HookFailure::ProcNotFound);
		}
		Ok(())
	}

	/// Installs a managed hook on this single definition of the proc, allowing
	/// overrides to be hooked individually.
	///
	/// The hook remains active until removed by [`Proc::unhook`],
	/// [`Byond::unhook`], or world shutdown.
	///
	/// # Errors
	///
	/// - [`HookFailure::NoWorld`] if no world is initialized.
	/// - [`HookFailure::ProcNotFound`] if the proc no longer exists.
	/// - [`HookFailure::AlreadyHooked`] if this library already has a managed
	///   or raw hook on this proc.
	pub fn hook(&self, hook: ProcHook) -> Result<(), HookFailure> {
		self.hookable()?;
		hook_by_id(self.byond(), self.id(), Hook::Managed(hook, self.path().into()))
	}

	/// Installs a raw hook on this single definition of the proc.
	///
	/// Every call to this proc that reaches BYOND's `call_proc_by_id` runs
	/// `hook` with BYOND's raw values unless the hook declines the call.
	///
	/// The hook remains active until removed by [`Proc::unhook`],
	/// [`Byond::unhook`], [`Byond::clear_hooks`], or world shutdown.
	///
	/// # Errors
	///
	/// - [`HookFailure::NoWorld`] if no world is initialized.
	/// - [`HookFailure::ProcNotFound`] if the proc no longer exists.
	/// - [`HookFailure::CallsBypassDetour`] on Linux BYOND builds before
	///   `516.1664`, where proc calls do not reach `call_proc_by_id`.
	/// - [`HookFailure::AlreadyHooked`] if this library already has a managed
	///   or raw hook on this proc.
	///
	/// # Safety
	///
	/// `hook` must uphold the [`RawProcHook`] contract. When returning `1`, it
	/// must write a value holding one reference into `out` and release each
	/// argument once. When returning any other value, it must leave both
	/// untouched.
	pub unsafe fn hook_raw(&self, hook: RawProcHook) -> Result<(), HookFailure> {
		self.hookable()?;
		if calls_bypass_detour() {
			return Err(HookFailure::CallsBypassDetour);
		}
		hook_by_id(self.byond(), self.id(), Hook::Raw(hook))
	}

	/// Removes this library's managed or raw hook from this proc, returning
	/// `true` if one was installed.
	///
	/// A hook registered with `#[hook("...")]` is reinstalled when the next
	/// world initializes. A hook may remove itself while running: the
	/// in-progress call finishes in the hook, and subsequent calls execute the
	/// proc's DM code.
	pub fn unhook(&self) -> bool {
		unhook_by_id(self.byond(), self.id())
	}

	/// Returns `true` if this library has a managed or raw hook on this proc.
	///
	/// Hooks installed by other auxtools libraries in the same world are not
	/// visible.
	pub fn is_hooked(&self) -> bool {
		hook_at(self.byond(), self.id()).is_some()
	}
}

#[no_mangle]
extern "C" fn on_runtime(error: *const c_char) {
	let Some(byond) = Byond::entered_by_byond() else {
		return;
	};
	let str = crate::string::text_of(unsafe { CStr::from_ptr(error) }.to_bytes());

	for func in inventory::iter::<RuntimeErrorHook> {
		let _ = crate::catch_panic(|| func.0(byond, &str));
	}
}

fn call_hook(byond: Byond, hook: ProcHook, call: &HookCall) -> DMResult {
	crate::catch_panic(|| hook(byond, call)).unwrap_or_else(|panic| Err(crate::runtime!("panicked: {}", crate::panic_message(&*panic))))
}

fn hook_failed(byond: Byond, path: &str, error: &Error) {
	if let Some(trace) = crate::proc::find_override(byond, "/proc/auxtools_stack_trace", 0) {
		let _ = trace.call((format!("{} HookPath: {}", error.message(), path),));
	}
}

fn run_managed(byond: Byond, hook: ProcHook, call: HookCall) -> raw_types::values::Value {
	match call_hook(byond, hook, &call) {
		Ok(result) => std::mem::ManuallyDrop::new(result).raw,
		Err(e) => {
			hook_failed(byond, &call.path, &e);
			byond.null().raw
		}
	}
}

pub(crate) fn calls_bypass_detour() -> bool {
	cfg!(unix) && crate::version::get().1 < crate::registry::builds::LINUX_CALLS_REACH_DETOUR
}

static RETURN_DOT: [u32; 1] = [0x00];

pub(crate) unsafe fn proc_starting(ctx: *mut raw_types::procs::ExecutionContext) {
	if std::ptr::eq(*(*ctx).bytecode() as *const u32, RETURN_DOT.as_ptr()) {
		return;
	}
	let Some(byond) = Byond::entered_by_byond() else {
		return;
	};
	let instance = *(*ctx).proc_instance();
	if crate::on_proc_call(byond, (*instance).proc, (*instance).src.tag) && *(*ctx).bytecode_offset() == 0 {
		if let Some(proc) = Proc::from_id(byond, (*instance).proc) {
			let (now, _) = proc.bytecode_mut_ptr();
			if !now.is_null() {
				*(*ctx).bytecode_mut() = now;
			}
		}
	}

	let proc_id = (*instance).proc;
	if HOOKED_LOW_WORDS[proc_id.0 as usize & 0xFFFF] == 0 {
		return;
	}
	let (hook, path) = match hook_at(byond, proc_id) {
		None | Some(Hook::Raw(_)) => return,
		Some(Hook::Managed(hook, path)) => (hook, path)
	};
	let call = HookCall {
		src: Value::from_raw_borrowed((*instance).src),
		usr: Value::from_raw_borrowed((*instance).usr),
		args: raw_types::slice((*instance).args(), (*instance).args_count() as usize)
			.iter()
			.map(|v| Value::from_raw_borrowed(*v))
			.collect(),
		path
	};
	*(*ctx).dot_mut() = run_managed(byond, hook, call);
	*(*ctx).bytecode_mut() = RETURN_DOT.as_ptr() as *mut u32;
	*(*ctx).bytecode_offset_mut() = 0;
}

#[no_mangle]
extern "C" fn call_proc_by_id_hook(
	ret: *mut raw_types::values::Value,
	usr_raw: raw_types::values::Value,
	proc_type: u32,
	proc_id: raw_types::procs::ProcId,
	override_depth: u32,
	src_raw: raw_types::values::Value,
	args_ptr: *mut raw_types::values::Value,
	num_args: usize,
	_callback: u32,
	_callback_value: u32
) -> u8 {
	let Some(byond) = Byond::entered_by_byond() else {
		return 0;
	};
	crate::on_proc_call(byond, proc_id, src_raw.tag);

	let (hook, path) = match hook_at(byond, proc_id) {
		None => {
			crate::observers::observe_unhandled(byond, proc_id);
			return 0;
		}
		Some(Hook::Raw(hook)) => {
			let answer = unsafe { hook(ret, src_raw, usr_raw, args_ptr, num_args as u32, proc_type, override_depth, proc_id) };
			if answer == 1 || answer == 2 {
				return answer;
			}
			crate::observers::observe_unhandled(byond, proc_id);
			return 0;
		}
		Some(Hook::Managed(hook, path)) => (hook, path)
	};

	let call = unsafe {
		HookCall {
			src: Value::from_raw_borrowed(src_raw),
			usr: Value::from_raw_borrowed(usr_raw),
			args: raw_types::slice(args_ptr, num_args).iter().map(|v| Value::from_raw_owned(*v)).collect(),
			path
		}
	};

	let result = run_managed(byond, hook, call);
	unsafe {
		*ret = result;
	}
	1
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn proc_ids_sharing_low_bits_share_a_count() {
		let (first, second) = (raw_types::procs::ProcId(1), raw_types::procs::ProcId(0x10001));
		mark_low_word(first);
		mark_low_word(second);
		unmark_low_word(first);
		assert_ne!(unsafe { HOOKED_LOW_WORDS[1] }, 0);
		unmark_low_word(second);
		assert_eq!(unsafe { HOOKED_LOW_WORDS[1] }, 0);
	}
}

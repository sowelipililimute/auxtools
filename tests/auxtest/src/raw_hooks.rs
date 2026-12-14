use std::sync::{
	atomic::{AtomicU32, Ordering},
	Mutex
};

use auxtools::{
	internals::{raw_types::values, version},
	*
};

const NATIVE: f32 = 42.0;
const ARGUMENT: &str = "an argument only raw hooks are called with";
const DISCARDED: &str = "a raw hook result nobody is going to look at";
const PROC_TYPE_ARGLIST: u32 = 0x08;

static HANDLED_ENTRIES: AtomicU32 = AtomicU32::new(0);
static HANDLED_ID: AtomicU32 = AtomicU32::new(u32::MAX);
static ARGLIST_ENTRIES: AtomicU32 = AtomicU32::new(0);
static DECLINED_ENTRIES: AtomicU32 = AtomicU32::new(0);
static NEW_ENTRIES: AtomicU32 = AtomicU32::new(0);
static INNER_CALLS_RAN_DM: AtomicU32 = AtomicU32::new(0);

static LEFT_OVER: Mutex<Option<ProcId>> = Mutex::new(None);
static BEFORE_FAILED_INIT: Mutex<Option<(ProcId, Result<(), HookFailure>)>> = Mutex::new(None);

const NATIVE_RAW: values::Value = values::Value {
	tag: values::ValueTag::Number,
	data: values::ValueData { number: NATIVE }
};

unsafe fn release(args: *const values::Value, arg_count: u32) {
	for i in 0..arg_count as usize {
		drop(Value::from_raw_owned(*args.add(i)));
	}
}

unsafe extern "C" fn handled(
	out: *mut values::Value,
	_: values::Value,
	_: values::Value,
	args: *const values::Value,
	arg_count: u32,
	proc_type: u32,
	_: u32,
	proc_id: ProcId
) -> u8 {
	if proc_type & PROC_TYPE_ARGLIST != 0 {
		ARGLIST_ENTRIES.fetch_add(1, Ordering::Relaxed);
		return 0;
	}
	HANDLED_ENTRIES.fetch_add(1, Ordering::Relaxed);
	HANDLED_ID.store(proc_id.index(), Ordering::Relaxed);
	release(args, arg_count);
	*out = NATIVE_RAW;
	1
}

unsafe extern "C" fn declined(
	_: *mut values::Value,
	_: values::Value,
	_: values::Value,
	_: *const values::Value,
	_: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	DECLINED_ENTRIES.fetch_add(1, Ordering::Relaxed);
	0
}

unsafe extern "C" fn stray(
	_: *mut values::Value,
	_: values::Value,
	_: values::Value,
	_: *const values::Value,
	_: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	2
}

unsafe extern "C" fn discarded(
	out: *mut values::Value,
	_: values::Value,
	_: values::Value,
	args: *const values::Value,
	arg_count: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	let Ok(byond) = Byond::try_new() else {
		return 0;
	};
	let Ok(string) = byond.string_ref(DISCARDED) else {
		return 0;
	};
	NEW_ENTRIES.fetch_add(1, Ordering::Relaxed);
	let result = Value::from(string);
	release(args, arg_count);
	*out = std::mem::ManuallyDrop::new(result).raw();
	1
}

unsafe extern "C" fn unhooks_itself(
	out: *mut values::Value,
	_: values::Value,
	_: values::Value,
	args: *const values::Value,
	arg_count: u32,
	_: u32,
	_: u32,
	proc_id: ProcId
) -> u8 {
	let Ok(byond) = Byond::try_new() else {
		return 0;
	};
	let Some(proc) = byond.proc_by_id(proc_id) else {
		return 0;
	};
	proc.unhook();
	if proc.call(()).is_ok_and(|inner| is_dm(&inner)) {
		INNER_CALLS_RAN_DM.fetch_add(1, Ordering::Relaxed);
	}
	release(args, arg_count);
	*out = NATIVE_RAW;
	1
}

unsafe extern "C" fn constant(
	out: *mut values::Value,
	_: values::Value,
	_: values::Value,
	args: *const values::Value,
	arg_count: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	release(args, arg_count);
	*out = NATIVE_RAW;
	1
}

fn managed(byond: Byond, _: &HookCall) -> DMResult {
	Ok(byond.number(NATIVE))
}

fn calls_bypass_detour() -> bool {
	cfg!(unix) && version::get().1 < 1664
}

fn find(byond: Byond, path: &str) -> DMResult<Proc> {
	byond.proc(path).ok_or_else(|| runtime!("test_raw_hooks: no proc at {}", path))
}

fn call(byond: Byond, path: &str, args: impl IntoArgs) -> DMResult {
	find(byond, path)?.call(args)
}

fn is_native(value: &Value) -> bool {
	value.as_number().is_ok_and(|n| n == NATIVE)
}

fn is_dm(value: &Value) -> bool {
	value.to_string_lossy().is_ok_and(|s| s == "dm")
}

fn is_argument(value: &Value) -> bool {
	value.to_string_lossy().is_ok_and(|s| s == ARGUMENT)
}

fn reset_counters() {
	for counter in [&HANDLED_ENTRIES, &ARGLIST_ENTRIES, &DECLINED_ENTRIES, &NEW_ENTRIES, &INNER_CALLS_RAN_DM] {
		counter.store(0, Ordering::Relaxed);
	}
	HANDLED_ID.store(u32::MAX, Ordering::Relaxed);
}

fn ensure<S: Into<String>>(ok: bool, message: S) -> DMResult<()> {
	if ok {
		return Ok(());
	}
	Err(runtime!(format!("test_raw_hooks: {}", message.into())))
}

fn count(counter: &AtomicU32) -> u32 {
	counter.load(Ordering::Relaxed)
}

pub fn hook_left_over_again(byond: Byond) -> DMResult<()> {
	let Some(id) = *LEFT_OVER.lock().unwrap() else {
		return Ok(());
	};
	let proc = byond
		.proc_by_id(id)
		.ok_or_else(|| runtime!("test_raw_hooks: the proc left hooked for the next world is gone"))?;
	unsafe { proc.hook_raw(constant) }.map_err(|e| runtime!("test_raw_hooks: hooking {} again failed: {}", proc.path(), e))
}

pub fn hook_before_failed_init(byond: Byond) {
	let proc = byond.proc("/proc/auxtest_raw_after_failed_init").unwrap();
	let hooked = unsafe { proc.hook_raw(constant) };
	*BEFORE_FAILED_INIT.lock().unwrap() = Some((proc.id(), hooked));
}

byond_ffi_fn! {
	fn auxtest_raw_cleared_by_failed_init(byond: Byond) -> String {
	match BEFORE_FAILED_INIT.lock().unwrap().take() {
		None => "nothing was hooked before the failed init".to_owned(),
		Some((_, Err(HookFailure::CallsBypassDetour))) if calls_bypass_detour() => "SUCCESS".to_owned(),
		Some((_, Err(e))) => format!("hooking before the failed init gave {}", e),
		Some((id, Ok(()))) => match auxtools::internals::procs::from_id(byond, id) {
			None => "the proc hooked before the failed init is gone".to_owned(),
			Some(proc) if proc.is_hooked() => "a raw hook outlived a failed init".to_owned(),
			Some(_) => "SUCCESS".to_owned()
		}
	}
	}
}

fn unhook_by_path(byond: Byond) -> DMResult<()> {
	find(byond, "/proc/auxtest_raw_managed")?
		.hook(managed)
		.map_err(|e| runtime!("test_raw_hooks: hooking /proc/auxtest_raw_managed failed: {}", e))?;
	ensure(
		is_native(&call(byond, "/proc/auxtest_raw_call_managed", ())?),
		"a hook installed with Proc::hook did not run"
	)?;
	ensure(
		byond.unhook("/proc/auxtest_raw_managed"),
		"Byond::unhook returned false for a hooked proc"
	)?;
	ensure(
		!byond.unhook("/proc/auxtest_raw_managed"),
		"Byond::unhook returned true for the same proc twice"
	)?;
	ensure(
		is_dm(&call(byond, "/proc/auxtest_raw_call_managed", ())?),
		"a hook removed by hooks::unhook still ran"
	)?;
	ensure(
		!byond.unhook("/proc/auxtest_raw_no_such_proc"),
		"Byond::unhook returned true for a path with no proc"
	)
}

#[hook("/proc/auxtest_raw_hooks")]
fn test_raw_hooks(byond: Byond) {
	if let Some(id) = LEFT_OVER.lock().unwrap().take() {
		let left_over = byond
			.proc_by_id(id)
			.ok_or_else(|| runtime!("test_raw_hooks: the proc left hooked by the previous world is gone"))?;
		ensure(!left_over.is_hooked(), "a raw hook outlived the previous world's shutdown")?;
		ensure(
			is_dm(&call(byond, "/proc/auxtest_raw_call_left_over", ())?),
			"a raw hook from the previous world still ran"
		)?;
	}

	unhook_by_path(byond)?;

	let handled_proc = find(byond, "/proc/auxtest_raw_handled")?;
	if calls_bypass_detour() {
		let refused = unsafe { handled_proc.hook_raw(handled) };
		ensure(
			matches!(refused, Err(HookFailure::CallsBypassDetour)),
			"hook_raw on a build where calls bypass the detour was not refused"
		)?;
		return byond.value(true);
	}

	reset_counters();
	let unhooks_itself_proc = find(byond, "/proc/auxtest_raw_unhooks_itself")?;
	let left_over_proc = find(byond, "/proc/auxtest_raw_left_over")?;
	let raw_hooks: [(&Proc, RawProcHook); 7] = [
		(&handled_proc, handled),
		(&find(byond, "/proc/auxtest_raw_declined")?, declined),
		(&find(byond, "/proc/auxtest_raw_stray")?, stray),
		(&find(byond, "/datum/auxtest_raw_new/New")?, discarded),
		(&unhooks_itself_proc, unhooks_itself),
		(&left_over_proc, constant),
		(&find(byond, "/datum/auxtest_raw_parent/proc/f")?, constant)
	];
	for (proc, hook) in raw_hooks {
		unsafe { proc.hook_raw(hook) }.map_err(|e| runtime!("test_raw_hooks: hooking {} failed: {}", proc.path(), e))?;
	}

	let argument = byond.string_ref(ARGUMENT)?;
	let argument_value = Value::from(&argument);

	let before = crate::ref_count(&argument);
	for _ in 0..3 {
		let result = call(byond, "/proc/auxtest_raw_call_handled", (&argument_value,))?;
		ensure(is_native(&result), "a call from DM did not return the raw hook's result")?;
	}
	ensure(
		count(&HANDLED_ENTRIES) == 3,
		format!("the raw hook ran {} times for 3 calls", count(&HANDLED_ENTRIES))
	)?;
	ensure(
		count(&HANDLED_ID) == handled_proc.id().index(),
		format!(
			"the raw hook was handed proc ID {}, expected {}",
			count(&HANDLED_ID),
			handled_proc.id().index()
		)
	)?;
	ensure(
		crate::ref_count(&argument) == before,
		format!(
			"handled calls left {} references to their argument, expected {}",
			crate::ref_count(&argument),
			before
		)
	)?;

	let result = call(byond, "/proc/auxtest_raw_call_declined", (&argument_value,))?;
	ensure(is_argument(&result), "a declined call did not run the DM proc with its argument")?;
	drop(result);
	ensure(
		count(&DECLINED_ENTRIES) == 1,
		format!("the declining raw hook ran {} times for one call", count(&DECLINED_ENTRIES))
	)?;
	ensure(
		crate::ref_count(&argument) == before,
		format!(
			"a declined call left {} references to its argument, expected {}",
			crate::ref_count(&argument),
			before
		)
	)?;

	let result = call(byond, "/proc/auxtest_raw_call_parent", (&argument_value,))?;
	ensure(is_native(&result), "a raw hook on a parent did not run for ..()")?;
	ensure(
		crate::ref_count(&argument) == before,
		format!(
			"a raw hook reached through ..() left {} references to its argument, expected {}",
			crate::ref_count(&argument),
			before
		)
	)?;

	ensure(
		is_dm(&call(byond, "/proc/auxtest_raw_call_stray", ())?),
		"a raw hook that answered 2 was read as handled"
	)?;

	let result = call(byond, "/proc/auxtest_raw_call_arglist", ())?;
	ensure(
		count(&ARGLIST_ENTRIES) == 1,
		"a call with arglist() did not reach the raw hook with the arglist bit set"
	)?;
	ensure(is_dm(&result), "declining a call with arglist() did not run the DM proc")?;

	let discarded_string = byond.string_ref(DISCARDED)?;
	let before = crate::ref_count(&discarded_string);
	call(byond, "/proc/auxtest_raw_new", ())?;
	ensure(count(&NEW_ENTRIES) == 1, "new did not run the raw New() hook")?;
	ensure(
		crate::ref_count(&discarded_string) == before,
		format!(
			"a discarded raw hook result left {} references, expected {}",
			crate::ref_count(&discarded_string),
			before
		)
	)?;

	let result = call(byond, "/proc/auxtest_raw_call_unhooks_itself", ())?;
	ensure(is_native(&result), "a raw hook that unhooked itself did not return its own result")?;
	ensure(
		count(&INNER_CALLS_RAN_DM) == 1,
		"a raw hook that unhooked itself did not reach the DM proc when it called it"
	)?;
	ensure(!unhooks_itself_proc.is_hooked(), "a raw hook that unhooked itself is still installed")?;

	let refused = unsafe { find(byond, "/proc/auxtest_hooked_global")?.hook_raw(handled) };
	ensure(
		matches!(refused, Err(HookFailure::AlreadyHooked)),
		"hook_raw on a proc with a #[hook] was not refused"
	)?;
	let refused = handled_proc.hook(managed);
	ensure(
		matches!(refused, Err(HookFailure::AlreadyHooked)),
		"Proc::hook on a proc with a raw hook was not refused"
	)?;
	let refused = unsafe { handled_proc.hook_raw(constant) };
	ensure(
		matches!(refused, Err(HookFailure::AlreadyHooked)),
		"hook_raw on a proc with a raw hook was not refused"
	)?;

	ensure(handled_proc.unhook(), "Proc::unhook returned false for a proc with a raw hook")?;
	ensure(!handled_proc.unhook(), "Proc::unhook returned true for the same proc twice")?;
	ensure(!handled_proc.is_hooked(), "is_hooked is true after Proc::unhook")?;
	let entries = count(&HANDLED_ENTRIES);
	let result = call(byond, "/proc/auxtest_raw_call_handled", (&argument_value,))?;
	ensure(
		is_dm(&result) && count(&HANDLED_ENTRIES) == entries,
		"a raw hook removed by Proc::unhook still ran"
	)?;

	ensure(
		is_native(&call(byond, "/proc/auxtest_raw_call_left_over", ())?),
		"the raw hook left for the next world did not run"
	)?;
	*LEFT_OVER.lock().unwrap() = Some(left_over_proc.id());

	byond.value(true)
}

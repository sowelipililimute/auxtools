use std::{
	cell::RefCell,
	ops::ControlFlow,
	sync::atomic::{AtomicU32, Ordering}
};

use auxtools::*;

const DISCARDED: &str = "a hook result nobody is going to look at";

#[hook("/datum/auxtest_discard/New")]
fn discard_new(byond: Byond) {
	byond.string(DISCARDED)
}

#[hook("/proc/auxtest_hooked_global")]
fn hooked_global(byond: Byond, x: Value) {
	Ok(byond.number(x.as_number()? + 1.0))
}

mod written {
	use auxtools::*;

	#[hook]
	pub fn public_hook() -> DMResult<()> {
		Ok(())
	}

	#[hook("/proc/auxtest_cfg_off")]
	#[cfg(any())]
	fn cfg_off() {
		compile_error!("#[hook] dropped a #[cfg] attribute")
	}

	byond_ffi_fn! {
		#[cfg(any())]
		fn auxtest_ffi_cfg_off() {
			compile_error!("byond_ffi_fn! dropped a #[cfg] attribute")
		}
	}

	#[init(world)]
	#[cfg(any())]
	fn init_cfg_off(_: Byond) -> Result<(), String> {
		compile_error!("#[init] dropped a #[cfg] attribute")
	}

	#[shutdown(world)]
	#[cfg(any())]
	fn shutdown_cfg_off(_: Byond) {
		compile_error!("#[shutdown] dropped a #[cfg] attribute")
	}

	#[runtime_handler]
	#[cfg(any())]
	fn runtime_handler_cfg_off(_: Byond, _: &str) {
		compile_error!("#[runtime_handler] dropped a #[cfg] attribute")
	}
}

const _: ProcHook = written::public_hook;

static NESTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn nested_lifecycle(byond: Byond, during: &str, entry_points: &[&str]) {
	let mut failures = vec![];
	for entry_point in entry_points {
		let result = byond
			.proc("/proc/auxtest_nested_lifecycle")
			.ok_or_else(|| runtime!("/proc/auxtest_nested_lifecycle is missing"))
			.and_then(|proc| proc.call((*entry_point,)))
			.and_then(|result| result.to_string_lossy());
		match result {
			Ok(text) if text.starts_with("FAILED") => {}
			other => failures.push(format!("{} during {} returned {:?}", entry_point, during, other))
		}
	}
	NESTED.lock().unwrap().extend(failures);
}

#[init(world)]
fn nested_init(byond: Byond) -> Result<(), String> {
	nested_lifecycle(byond, "#[init(world)]", &[
		"auxtools_init",
		"auxtest_init_from_rust",
		"auxtools_shutdown",
		"auxtools_full_shutdown"
	]);
	Ok(())
}

#[shutdown(world)]
fn nested_shutdown(byond: Byond) {
	nested_lifecycle(byond, "#[shutdown(world)]", &[
		"auxtools_init",
		"auxtest_init_from_rust",
		"auxtools_shutdown",
		"auxtools_full_shutdown"
	]);
}

#[hook("/datum/auxtest_hooked/proc/hooked_method")]
fn hooked_method(byond: Byond, x: Value) {
	Ok(byond.number(x.as_number()? * 2.0))
}

#[hook("/datum/auxtest_parent/proc/implicit")]
fn parent_implicit(x: Value) {
	Ok(x)
}

#[hook("/datum/auxtest_parent/proc/explicit")]
fn parent_explicit(x: Value) {
	Ok(x)
}

#[hook("/datum/auxtest_parent_new/New")]
fn parent_new(x: Value) {
	Ok(x)
}

fn parent_calls(byond: Byond) -> DMResult<()> {
	let argument = byond.string_ref("an argument a hooked parent hands back")?;
	let argument_value = Value::from(&argument);
	let null = byond.null();

	let mut missed = vec![];
	for (path, shape, expected) in [
		("/proc/auxtest_parent_implicit", "..()", &argument_value),
		("/proc/auxtest_parent_explicit", "..(x)", &argument_value),
		("/proc/auxtest_parent_by_name", "..() in a proc called by name", &argument_value),
		("/proc/auxtest_parent_unhooked", "..() into an unhooked parent", &argument_value),
		("/proc/auxtest_parent_two_levels", "..() two levels up", &argument_value),
		(
			"/proc/auxtest_parent_two_levels_by_name",
			"..() two levels up in a proc called by name",
			&argument_value
		),
		("/proc/auxtest_parent_new", "..() in a New() called by new", &argument_value),
		("/proc/auxtest_parent_orphan", "..(x) with no DM parent", &null)
	] {
		let before = crate::ref_count(&argument);
		let parent_call = byond.proc(path).ok_or_else(|| runtime!("test_hooks: {} not found", path))?;
		let result = parent_call.call((&argument_value,))?;
		if result != *expected {
			missed.push(format!("{shape} returned {result:?}"));
		}
		drop(result);
		if crate::ref_count(&argument) != before {
			missed.push(format!(
				"{shape} left {} references to its argument, expected {before}",
				crate::ref_count(&argument)
			));
		}
	}
	if !missed.is_empty() {
		return Err(runtime!("test_hooks: parent calls missed: {}", missed.join("; ")));
	}
	Ok(())
}

#[hook("/proc/auxtest_skips_an_arg")]
fn skips_an_arg(byond: Byond, _: Value, second: &Value, third: Value) {
	Ok(byond.number(second.as_number()? + third.as_number()? * 10.0))
}

#[hook("/proc/auxtest_names_an_arg_args")]
fn names_an_arg_args(byond: Byond, args: Value, next: &Value) {
	Ok(byond.number(args.as_number()? + next.as_number()? * 10.0))
}

#[hook("/proc/auxtest_panics")]
fn panics() {
	panic!("auxtest asked for this panic");
}

byond_ffi_fn! {
	fn auxtest_ffi_panics() -> &'static str {
		if true {
			panic!("auxtest asked for this panic");
		}
		"unreachable"
	}
}

static FFI_CALLS: AtomicU32 = AtomicU32::new(0);

byond_ffi_fn! {
	fn auxtest_ffi_needs_byond(_byond: Byond) -> &'static str {
		"ran"
	}
}

byond_ffi_fn! {
	fn auxtest_ffi_before_init(needs: &str, byond: Option<Byond>) -> String {
		let first = FFI_CALLS.fetch_add(1, Ordering::Relaxed) == 0;
		match (first, byond.is_some(), needs) {
			(true, false, "") | (false, true, "ran") => "SUCCESS".to_owned(),
			(true, ..) => format!("before the first init, Byond::try_new gave a Byond: {}, and a body that takes a Byond gave {:?}", byond.is_some(), needs),
			(false, ..) => format!("after the first init, Byond::try_new gave a Byond: {}, and a body that takes a Byond gave {:?}", byond.is_some(), needs)
		}
	}
}

static KEPT: ByondCell<RefCell<Option<(Proc, Value)>>> = ByondCell::new(|| RefCell::new(None));

byond_ffi_fn! {
	fn auxtest_between_worlds(byond: Byond) -> String {
		let mut failures = std::mem::take(&mut *NESTED.lock().unwrap());
		match byond.world().get(byond_string!("name")) {
			Err(e) if e.kind() == ErrorKind::NoWorld => {}
			other => failures.push(format!("reading world.name with byond_string! between worlds gave {:?}", other.map(|v| v.to_string())))
		}
		if byond.proc("/proc/auxtest_hooks").is_some() {
			failures.push("a proc was found between worlds".to_owned());
		}
		if !matches!(byond.hook("/proc/auxtest_hooks", hooked_global), Err(HookFailure::NoWorld)) {
			failures.push("hooking a path between worlds was not refused with NoWorld".to_owned());
		}
		match KEPT.get(byond).ok().and_then(|kept| kept.borrow_mut().take()) {
			None => failures.push("nothing was kept from the world".to_owned()),
			Some((proc, value)) => {
				if !matches!(proc.hook(hooked_global), Err(HookFailure::NoWorld)) {
					failures.push("hooking a proc kept from the last world was not refused with NoWorld".to_owned());
				}
				if !proc.parameter_names().is_empty() {
					failures.push("a proc kept from the last world read parameter names between worlds".to_owned());
				}
				drop(value);
			}
		}
		if byond.turf(1, 1, 1).is_ok() {
			failures.push("a turf was found between worlds".to_owned());
		}
		failures.extend(crate::observers::refused_between_worlds(byond));
		if failures.is_empty() {
			"SUCCESS".to_owned()
		} else {
			failures.join("; ")
		}
	}
}

static WORK_RUNS: AtomicU32 = AtomicU32::new(0);
static WORK_OFF_THREAD: AtomicU32 = AtomicU32::new(0);
static PANICKING_WORK_RUNS: AtomicU32 = AtomicU32::new(0);

fn check_work(byond: Byond) -> DMResult<()> {
	WORK_RUNS.store(0, Ordering::Relaxed);
	PANICKING_WORK_RUNS.store(0, Ordering::Relaxed);
	let queued = std::thread::spawn(|| {
		let mut runs = 0;
		run_on_byond_thread(move |_| {
			runs += 1;
			WORK_RUNS.store(runs, Ordering::Relaxed);
			if Byond::try_new().is_err() {
				WORK_OFF_THREAD.fetch_add(1, Ordering::Relaxed);
			}
			if runs == 3 {
				ControlFlow::Break(())
			} else {
				ControlFlow::Continue(())
			}
		});
		run_on_byond_thread(|_| {
			PANICKING_WORK_RUNS.fetch_add(1, Ordering::Relaxed);
			panic!("auxtest asked for this panic");
		});
	});
	queued
		.join()
		.map_err(|_| runtime!("test_hooks: queueing work from another thread panicked"))?;
	let length = byond
		.proc("/proc/auxtest_length")
		.ok_or_else(|| runtime!("test_hooks: no /proc/auxtest_length"))?;
	for _ in 0..5 {
		length.call(((),))?;
	}
	let (runs, panicking) = (WORK_RUNS.load(Ordering::Relaxed), PANICKING_WORK_RUNS.load(Ordering::Relaxed));
	if runs != 3 || panicking != 1 || WORK_OFF_THREAD.load(Ordering::Relaxed) != 0 {
		return Err(runtime!(
			"test_hooks: work queued with run_on_byond_thread ran {} times (expected 3) and work that panicked {} times (expected 1), {} times off \
			 BYOND's thread",
			runs,
			panicking,
			WORK_OFF_THREAD.load(Ordering::Relaxed)
		));
	}
	Ok(())
}

static REENTERED: ByondCell<bool> =
	ByondCell::new(|| Byond::try_new().is_ok_and(|byond| matches!(REENTERED.get(byond), Err(e) if e.kind() == ErrorKind::ReentrantInit)));

static LATE_WORLD_LOAD: WorldLoad = WorldLoad {
	prepare: |_| Ok(()),
	ready: |_, _| {},
	failed: |_, _| {}
};

#[hook("/proc/auxtest_hooks")]
fn test_hooks(byond: Byond) {
	if !*REENTERED.get(byond)? {
		return Err(runtime!(
			"test_hooks: ByondCell::get did not return ErrorKind::ReentrantInit when re-entered from its initializer"
		));
	}

	if init_on_world_load(&LATE_WORLD_LOAD).is_ok() {
		return Err(runtime!("test_hooks: init_on_world_load succeeded after auxtools_init"));
	}

	let held = byond.string_ref(DISCARDED)?;

	let before = crate::ref_count(&held);
	byond.proc("/proc/auxtest_new_discard").unwrap().call(())?;
	if crate::ref_count(&held) != before {
		return Err(runtime!("test_hooks: a discarded hook result kept its reference"));
	}

	let by_id = byond.proc("/proc/auxtest_hooked_global").unwrap().call((41.0,))?;
	if by_id.as_number()? != 42.0 {
		return Err(runtime!("test_hooks: calling a hooked global proc from Rust did not reach the hook"));
	}

	let datum = byond.proc("/proc/auxtest_new_hooked").unwrap().call(())?;
	let by_name = datum.call("hooked_method", (21.0,))?;
	if by_name.as_number()? != 42.0 {
		return Err(runtime!("test_hooks: calling a hooked datum proc from Rust did not reach the hook"));
	}

	parent_calls(byond)?;

	let skipped = byond.proc("/proc/auxtest_skips_an_arg").unwrap().call((1.0, 2.0, 3.0))?;
	if skipped.as_number()? != 32.0 {
		return Err(runtime!(
			"test_hooks: a hook with a `_` argument returned {}, expected 32",
			skipped.as_number()?
		));
	}

	let named_args = byond.proc("/proc/auxtest_names_an_arg_args").unwrap().call([1.0, 2.0])?;
	if named_args.as_number()? != 21.0 {
		return Err(runtime!(
			"test_hooks: a hook with an argument named `args` returned {}, expected 21",
			named_args.as_number()?
		));
	}

	let before = crate::ref_count(&held);
	match datum.call("hooked\0method", (&held,)) {
		Err(e) if e.kind() == ErrorKind::NulInString => {}
		other => {
			return Err(runtime!(
				"test_hooks: a call to a proc name with a NUL gave {:?}",
				other.map(|v| v.to_string())
			))
		}
	}
	if crate::ref_count(&held) != before {
		return Err(runtime!(
			"test_hooks: a call with a bad name leaked a reference to its argument: {} references, expected {}",
			crate::ref_count(&held),
			before
		));
	}

	let hooked = byond.proc("/proc/auxtest_hooked_global").unwrap();
	if !hooked.is_hooked() {
		return Err(runtime!("test_hooks: a hooked proc did not report its hook"));
	}
	if !matches!(hooked.hook(hooked_global), Err(HookFailure::AlreadyHooked)) {
		return Err(runtime!("test_hooks: hooking a hooked proc again was not refused"));
	}

	let off_thread = std::thread::spawn(|| Byond::try_new().err()).join();
	if !matches!(off_thread, Ok(Some(ByondUnavailable::OffThread))) {
		return Err(runtime!("test_hooks: Byond::try_new off BYOND's thread did not give OffThread"));
	}

	check_work(byond)?;

	*KEPT.get(byond)?.borrow_mut() = Some((hooked, datum));
	byond.value(true)
}

use std::{
	ops::ControlFlow,
	sync::{
		atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
		Mutex
	}
};

use auxtools::{
	internals::{
		observers::{self, SleepWatchSpan},
		raw_types::values,
		version
	},
	*
};

const SPIN: u64 = 10_000_000;
const BUILT: u32 = 7;

static BUMPS: AtomicU32 = AtomicU32::new(0);
static UNHANDLED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static BEGINS: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
static DECLINED_RETURNED_AT: AtomicU64 = AtomicU64::new(0);
static EXCLUDED_TICKS: AtomicU64 = AtomicU64::new(0);
static ENDS: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
static OTHER_ENDS: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
static UNTIMED: AtomicU32 = AtomicU32::new(u32::MAX);
static SLEEPS: Mutex<Vec<Option<u32>>> = Mutex::new(Vec::new());
static ENTERS: AtomicU32 = AtomicU32::new(0);
static LEAVES: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static OTHER_LEAVES: AtomicU32 = AtomicU32::new(0);
static INSIDE_READER: Mutex<Option<(u32, usize)>> = Mutex::new(None);
static LEFT_FIRED: AtomicU32 = AtomicU32::new(0);
static LEFT_ARMED: AtomicBool = AtomicBool::new(false);
static FORCING: AtomicBool = AtomicBool::new(false);
static BEFORE_FAILED_INIT: Mutex<Option<Result<(), HookFailure>>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Sample {
	proc: u32,
	hooked: bool,
	token: u64,
	inclusive: u64,
	self_time: u64,
	ended_at: u64
}

fn bumps() -> *const u32 {
	BUMPS.as_ptr().cast_const()
}

fn spin() {
	let start = observers::profile_clock_now();
	while observers::profile_clock_now().wrapping_sub(start) < SPIN {}
}

fn on_unhandled(_: Byond, proc: ProcId) {
	UNHANDLED.lock().unwrap().push(proc.index());
}

extern "C" fn begin(proc: ProcId) -> u64 {
	BEGINS.lock().unwrap().push((proc.index(), observers::profile_clock_now()));
	if proc.index() == UNTIMED.load(Ordering::Relaxed) {
		return 0;
	}
	u64::from(proc.index()) + 1
}

extern "C" fn end(proc: ProcId, hooked: bool, token: u64, inclusive: u64, self_time: u64) {
	ENDS.lock().unwrap().push(Sample {
		proc: proc.index(),
		hooked,
		token,
		inclusive,
		self_time,
		ended_at: observers::profile_clock_now()
	});
}

extern "C" fn other_end(proc: ProcId, hooked: bool, token: u64, inclusive: u64, self_time: u64) {
	OTHER_ENDS.lock().unwrap().push(Sample {
		proc: proc.index(),
		hooked,
		token,
		inclusive,
		self_time,
		ended_at: observers::profile_clock_now()
	});
}

fn on_sleep(_: Byond, caller: Option<ProcId>) {
	SLEEPS.lock().unwrap().push(caller.map(ProcId::index));
}

extern "C" fn enter() -> u32 {
	ENTERS.fetch_add(1, Ordering::Relaxed);
	BUILT
}

extern "C" fn leave(built: u32) {
	LEAVES.lock().unwrap().push(built);
}

extern "C" fn other_leave(_: u32) {
	OTHER_LEAVES.fetch_add(1, Ordering::Relaxed);
}

fn left_fired() {
	LEFT_FIRED.fetch_add(1, Ordering::Relaxed);
}

fn left_unhandled(_: Byond, _: ProcId) {
	left_fired();
}

extern "C" fn left_begin(_: ProcId) -> u64 {
	left_fired();
	0
}

extern "C" fn left_end(_: ProcId, _: bool, _: u64, _: u64, _: u64) {
	left_fired();
}

fn left_sleep(_: Byond, _: Option<ProcId>) {
	left_fired();
}

extern "C" fn left_enter() -> u32 {
	left_fired();
	0
}

extern "C" fn left_leave(_: u32) {}

const HANDLED_RAW: values::Value = values::Value {
	tag: values::ValueTag::Number,
	data: values::ValueData { number: 1.0 }
};

unsafe extern "C" fn answers_handled(
	out: *mut values::Value,
	_: values::Value,
	_: values::Value,
	args: *const values::Value,
	arg_count: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	for i in 0..arg_count as usize {
		drop(Value::from_raw_owned(*args.add(i)));
	}
	*out = HANDLED_RAW;
	1
}

unsafe extern "C" fn answers_declined(
	_: *mut values::Value,
	_: values::Value,
	_: values::Value,
	_: *const values::Value,
	_: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	spin();
	DECLINED_RETURNED_AT.store(observers::profile_clock_now(), Ordering::Relaxed);
	0
}

unsafe extern "C" fn answers_ran_part(
	_: *mut values::Value,
	_: values::Value,
	_: values::Value,
	_: *const values::Value,
	_: u32,
	_: u32,
	_: u32,
	_: ProcId
) -> u8 {
	spin();
	2
}

#[hook("/proc/auxtest_obs_managed")]
fn obs_managed(byond: Byond) {
	byond.value(true)
}

#[hook("/proc/auxtest_obs_excluded")]
fn obs_excluded(byond: Byond) {
	let start = observers::profile_clock_now();
	spin();
	let ticks = observers::profile_clock_now().wrapping_sub(start);
	EXCLUDED_TICKS.store(ticks, Ordering::Relaxed);
	observers::add_profile_excluded_ticks(byond, ticks);
	byond.value(true)
}

#[hook("/proc/auxtest_obs_child")]
fn obs_child(byond: Byond) {
	spin();
	byond.value(true)
}

#[hook("/proc/auxtest_obs_inside_reader")]
fn obs_inside_reader(byond: Byond) {
	*INSIDE_READER.lock().unwrap() = Some((ENTERS.load(Ordering::Relaxed), LEAVES.lock().unwrap().len()));
	byond.value(true)
}

#[hook("/proc/auxtest_obs_swap_profiler")]
fn obs_swap_profiler(byond: Byond) {
	observers::set_call_profiler(byond, Some((begin, other_end))).map_err(refused)?;
	byond.value(true)
}

#[hook("/proc/auxtest_obs_replace_bracket")]
fn obs_replace_bracket(byond: Byond) {
	observers::set_caller_reader_bracket(byond, Some((&[], enter, other_leave))).map_err(refused)?;
	byond.value(true)
}

byond_ffi_fn! {
	fn auxtest_obs_bump() {
		BUMPS.fetch_add(1, Ordering::Relaxed);
	}
}

fn calls_bypass_detour() -> bool {
	cfg!(unix) && version::get().1 < 1664
}

fn refused(e: HookFailure) -> Error {
	runtime!("test_observers: arming an observer failed: {}", e)
}

fn find(byond: Byond, path: &str) -> DMResult<Proc> {
	byond.proc(path).ok_or_else(|| runtime!("test_observers: no proc at {}", path))
}

fn call(byond: Byond, path: &str) -> DMResult {
	find(byond, path)?.call(())
}

fn ensure<S: Into<String>>(ok: bool, message: S) -> DMResult<()> {
	if ok {
		return Ok(());
	}
	Err(runtime!(format!("test_observers: {}", message.into())))
}

fn arm_left(byond: Byond, reader: ProcId) -> Result<(), HookFailure> {
	LEFT_FIRED.store(0, Ordering::Relaxed);
	observers::set_unhandled_call_observer(byond, Some(left_unhandled))?;
	observers::set_call_profiler(byond, Some((left_begin, left_end)))?;
	unsafe { observers::set_sleep_watch(byond, Some((bumps(), left_sleep)))? };
	observers::set_caller_reader_bracket(byond, Some((&[reader], left_enter, left_leave)))
}

fn force_detour() {
	FORCING.store(true, Ordering::Relaxed);
	run_on_byond_thread(|_| match FORCING.load(Ordering::Relaxed) {
		true => ControlFlow::Continue(()),
		false => ControlFlow::Break(())
	});
}

fn calls_left_alone(byond: Byond) -> DMResult<bool> {
	LEFT_FIRED.store(0, Ordering::Relaxed);
	force_detour();
	let called = ["/proc/auxtest_obs_plain", "/proc/auxtest_obs_call_bump", "/proc/auxtest_obs_reader"]
		.iter()
		.try_for_each(|path| call(byond, path).map(drop));
	FORCING.store(false, Ordering::Relaxed);
	called?;
	Ok(LEFT_FIRED.load(Ordering::Relaxed) == 0)
}

fn refused_everywhere(byond: Byond, reader: ProcId) -> DMResult {
	let refusals = [
		observers::set_unhandled_call_observer(byond, Some(on_unhandled)),
		observers::set_call_profiler(byond, Some((begin, end))),
		unsafe { observers::set_sleep_watch(byond, Some((bumps(), on_sleep))) },
		observers::set_caller_reader_bracket(byond, Some((&[reader], enter, leave)))
	];
	ensure(
		refusals.iter().all(|refusal| matches!(refusal, Err(HookFailure::CallsBypassDetour))),
		"arming an observer on a build where calls bypass the detour was not refused"
	)?;
	byond.value(true)
}

fn unhandled_calls(byond: Byond, procs: &[(&Proc, u32)]) -> DMResult<()> {
	UNHANDLED.lock().unwrap().clear();
	observers::set_unhandled_call_observer(byond, Some(on_unhandled)).map_err(refused)?;
	for (proc, _) in procs {
		for _ in 0..3 {
			proc.call(())?;
		}
	}
	observers::set_unhandled_call_observer(byond, None).map_err(refused)?;
	for (proc, _) in procs {
		proc.call(())?;
	}
	let seen = std::mem::take(&mut *UNHANDLED.lock().unwrap());
	for (proc, expected) in procs {
		let count = seen.iter().filter(|id| **id == proc.id().index()).count() as u32;
		ensure(
			count == *expected,
			format!(
				"the unhandled call observer saw {} of 3 calls to {}, expected {}",
				count,
				proc.path(),
				expected
			)
		)?;
	}
	Ok(())
}

fn queued_work_keeps_observers(byond: Byond, plain: &Proc) -> DMResult<()> {
	static RAN: AtomicBool = AtomicBool::new(false);
	RAN.store(false, Ordering::Relaxed);
	UNHANDLED.lock().unwrap().clear();
	observers::set_unhandled_call_observer(byond, Some(on_unhandled)).map_err(refused)?;
	run_on_byond_thread(|_| {
		RAN.store(true, Ordering::Relaxed);
		ControlFlow::Break(())
	});
	call(byond, "/proc/auxtest_obs_plain_twice")?;
	observers::set_unhandled_call_observer(byond, None).map_err(refused)?;
	ensure(RAN.load(Ordering::Relaxed), "work queued while an observer was set did not run")?;
	let seen = std::mem::take(&mut *UNHANDLED.lock().unwrap());
	let count = seen.iter().filter(|id| **id == plain.id().index()).count();
	ensure(
		count == 2,
		format!("the unhandled call observer saw {} of 2 calls made after queued work ran", count)
	)
}

fn work_survives_its_own_calls(plain: &Proc) -> DMResult<()> {
	static RUNS: AtomicU32 = AtomicU32::new(0);
	RUNS.store(0, Ordering::Relaxed);
	let plain_path = plain.path().to_owned();
	run_on_byond_thread(move |byond| {
		if RUNS.fetch_add(1, Ordering::Relaxed) > 0 {
			return ControlFlow::Break(());
		}
		let _ = call(byond, &plain_path);
		ControlFlow::Continue(())
	});
	plain.call(())?;
	plain.call(())?;
	ensure(
		RUNS.load(Ordering::Relaxed) == 2,
		format!(
			"queued work that called a proc and asked to run again ran {} times over two calls, expected 2",
			RUNS.load(Ordering::Relaxed)
		)
	)
}

fn sample(samples: &[Sample], proc: &Proc) -> DMResult<Sample> {
	let mut matching = samples.iter().filter(|sample| sample.proc == proc.id().index());
	match (matching.next(), matching.next()) {
		(Some(sample), None) => Ok(*sample),
		_ => Err(runtime!(
			"test_observers: one call to {} did not end exactly one profile sample",
			proc.path()
		))
	}
}

fn profiles(byond: Byond, hooked: &[(&Proc, bool)], excluded: &Proc) -> DMResult<()> {
	let grandparent = find(byond, "/proc/auxtest_obs_grandparent")?;
	let parent = &find(byond, "/proc/auxtest_obs_parent")?;
	let child = &find(byond, "/proc/auxtest_obs_child")?;
	let swaps = find(byond, "/proc/auxtest_obs_swap_profiler")?;
	let clamps = observers::profile_clamps(byond);
	UNTIMED.store(child.id().index(), Ordering::Relaxed);
	BEGINS.lock().unwrap().clear();
	ENDS.lock().unwrap().clear();
	OTHER_ENDS.lock().unwrap().clear();
	observers::set_call_profiler(byond, Some((begin, end))).map_err(refused)?;
	for (proc, _) in hooked {
		proc.call(())?;
	}
	grandparent.call(())?;
	excluded.call(())?;
	swaps.call(())?;
	observers::set_call_profiler(byond, None).map_err(refused)?;
	let begins = std::mem::take(&mut *BEGINS.lock().unwrap());
	let ends = std::mem::take(&mut *ENDS.lock().unwrap());
	let other_ends = std::mem::take(&mut *OTHER_ENDS.lock().unwrap());
	ensure(
		!ends.iter().chain(&other_ends).any(|sample| sample.proc == swaps.id().index()),
		"a call that replaced the profiler ended a profile sample"
	)?;

	for (proc, expected) in hooked {
		let sample = sample(&ends, proc)?;
		ensure(
			sample.hooked == *expected,
			format!(
				"the profile sample of {} had hooked {}, expected {}",
				proc.path(),
				sample.hooked,
				expected
			)
		)?;
		ensure(
			sample.token == u64::from(proc.id().index()) + 1,
			format!("the profile sample of {} did not get its begin token back", proc.path())
		)?;
	}
	for proc in hooked.iter().map(|(proc, _)| *proc).chain([&grandparent, parent, child, excluded]) {
		let opened = begins.iter().filter(|(id, _)| *id == proc.id().index()).count();
		ensure(opened == 1, format!("one call to {} began {} profile samples", proc.path(), opened))?;
	}

	ensure(
		sample(&ends, hooked[1].0)?.inclusive >= SPIN,
		"the profile sample of a call a raw hook answered 2 for left out the hook's time"
	)?;
	let declined = sample(&ends, hooked[2].0)?;
	ensure(
		declined.inclusive <= declined.ended_at.wrapping_sub(DECLINED_RETURNED_AT.load(Ordering::Relaxed)),
		"the profile sample of a call a raw hook answered 0 for kept the hook's time"
	)?;
	let excluded_sample = sample(&ends, excluded)?;
	let (_, excluded_began) = begins.iter().find(|(id, _)| *id == excluded.id().index()).copied().unwrap_or_default();
	ensure(
		excluded_sample.inclusive
			<= excluded_sample
				.ended_at
				.wrapping_sub(excluded_began)
				.saturating_sub(EXCLUDED_TICKS.load(Ordering::Relaxed)),
		"the profile sample of a call kept the ticks it excluded"
	)?;
	let (grandparent_sample, parent_sample, child_sample) = (sample(&ends, &grandparent)?, sample(&ends, parent)?, sample(&ends, child)?);
	ensure(child_sample.token == 0, "the call whose begin returned 0 got another token back")?;
	ensure(
		child_sample.inclusive >= SPIN && parent_sample.self_time + child_sample.inclusive == parent_sample.inclusive,
		"a call's self time kept the time of a call it made whose begin returned 0"
	)?;
	ensure(
		grandparent_sample.self_time + parent_sample.inclusive == grandparent_sample.inclusive,
		"a call's self time kept the time of a call two levels down"
	)?;
	ensure(observers::profile_clamps(byond) == clamps, "profile samples were clamped")
}

fn sleep_watch(byond: Byond, call_bump: &Proc, test: ProcId) -> DMResult<()> {
	SLEEPS.lock().unwrap().clear();
	unsafe { observers::set_sleep_watch(byond, Some((bumps(), on_sleep))) }.map_err(refused)?;
	call_bump.call(())?;
	let seen = std::mem::take(&mut *SLEEPS.lock().unwrap());
	ensure(
		seen == [Some(call_bump.id().index()), Some(test.index())],
		format!(
			"the sleep watch named {:?} for a rise inside {}, expected the callers {:?}",
			seen,
			call_bump.path(),
			[call_bump.id().index(), test.index()]
		)
	)?;

	let span = SleepWatchSpan::open(byond);
	BUMPS.fetch_add(1, Ordering::Relaxed);
	drop(span);
	drop(SleepWatchSpan::open(byond));
	let seen = std::mem::take(&mut *SLEEPS.lock().unwrap());
	ensure(
		seen == [Some(test.index())],
		format!("a SleepWatchSpan named {:?} for one rise, expected [{}]", seen, test.index())
	)?;

	unsafe { observers::set_sleep_watch(byond, None) }.map_err(refused)?;
	call_bump.call(())?;
	ensure(SLEEPS.lock().unwrap().is_empty(), "the sleep watch still ran after it was cleared")
}

fn caller_reader_bracket(byond: Byond, plain: &Proc) -> DMResult<()> {
	let reader = find(byond, "/proc/auxtest_obs_reader")?;
	let replaces = find(byond, "/proc/auxtest_obs_reader_replaces")?;
	let throws = find(byond, "/proc/auxtest_obs_reader_throws")?;
	let readers = [reader.id(), replaces.id(), throws.id()];
	ENTERS.store(0, Ordering::Relaxed);
	OTHER_LEAVES.store(0, Ordering::Relaxed);
	LEAVES.lock().unwrap().clear();
	*INSIDE_READER.lock().unwrap() = None;
	observers::set_caller_reader_bracket(byond, Some((&readers, enter, leave))).map_err(refused)?;

	reader.call(())?;
	ensure(
		*INSIDE_READER.lock().unwrap() == Some((1, 0)),
		"a reader's DM code did not run between enter and leave"
	)?;
	ensure(
		*LEAVES.lock().unwrap() == [BUILT],
		"leave did not run once with enter's answer after a reader returned"
	)?;
	plain.call(())?;
	ensure(ENTERS.load(Ordering::Relaxed) == 1, "a proc outside the bracket ran enter")?;

	replaces.call(())?;
	ensure(
		*LEAVES.lock().unwrap() == [BUILT, BUILT] && OTHER_LEAVES.load(Ordering::Relaxed) == 0,
		"a reader that replaced the bracket did not run the leave it entered with"
	)?;

	LEAVES.lock().unwrap().clear();
	observers::set_caller_reader_bracket(byond, Some((&readers, enter, leave))).map_err(refused)?;
	for missing in [u32::MAX, u32::MAX - 1] {
		let unknown = [reader.id(), ProcId::new(missing)];
		ensure(
			matches!(
				observers::set_caller_reader_bracket(byond, Some((&unknown, enter, other_leave))),
				Err(HookFailure::ProcNotFound)
			),
			format!("a caller-reader bracket naming proc {} was not refused", missing)
		)?;
	}
	let caught = call(byond, "/proc/auxtest_obs_call_reader_throws")?;
	observers::set_caller_reader_bracket(byond, None).map_err(refused)?;
	ensure(
		caught.to_string_lossy().is_ok_and(|s| s == "caught"),
		"the runtime error in a reader was not caught by its caller"
	)?;
	ensure(
		*LEAVES.lock().unwrap() == [BUILT],
		"leave did not run once with enter's answer after a reader raised a runtime error"
	)
}

#[hook("/proc/auxtest_observers")]
fn test_observers(byond: Byond) {
	let reader = find(byond, "/proc/auxtest_obs_reader")?;
	if calls_bypass_detour() {
		return refused_everywhere(byond, reader.id());
	}
	if LEFT_ARMED.swap(false, Ordering::Relaxed) {
		ensure(calls_left_alone(byond)?, "an observer set in the previous world still ran")?;
	}

	let plain = find(byond, "/proc/auxtest_obs_plain")?;
	let declined = find(byond, "/proc/auxtest_obs_declined")?;
	let handled = find(byond, "/proc/auxtest_obs_handled")?;
	let ran_part = find(byond, "/proc/auxtest_obs_ran_part")?;
	let managed = find(byond, "/proc/auxtest_obs_managed")?;
	let raw_hooks: [(&Proc, RawProcHook); 3] = [(&declined, answers_declined), (&handled, answers_handled), (&ran_part, answers_ran_part)];
	for (proc, hook) in raw_hooks {
		unsafe { proc.hook_raw(hook) }.map_err(|e| runtime!("test_observers: hooking {} failed: {}", proc.path(), e))?;
	}

	unhandled_calls(byond, &[(&plain, 3), (&declined, 3), (&handled, 0), (&ran_part, 0), (&managed, 0)])?;
	queued_work_keeps_observers(byond, &plain)?;
	work_survives_its_own_calls(&plain)?;
	profiles(
		byond,
		&[(&handled, true), (&ran_part, true), (&declined, false), (&plain, false), (&managed, true)],
		&find(byond, "/proc/auxtest_obs_excluded")?
	)?;
	let test = find(byond, "/proc/auxtest_observers")?.id();
	sleep_watch(byond, &find(byond, "/proc/auxtest_obs_call_bump")?, test)?;
	caller_reader_bracket(byond, &plain)?;

	SLEEPS.lock().unwrap().clear();
	unsafe { observers::set_sleep_watch(byond, Some((bumps(), on_sleep))) }.map_err(refused)?;
	byond.value(true)
}

#[hook("/proc/auxtest_observers_last")]
fn test_observers_last(byond: Byond) {
	if calls_bypass_detour() {
		return byond.value(true);
	}
	let do_tests = find(byond, "/proc/do_tests")?.id().index();
	let seen = std::mem::take(&mut *SLEEPS.lock().unwrap());
	ensure(
		seen == [Some(do_tests)],
		format!(
			"the sleep watch named {:?} for a rise in a frame that did not enter through the detour, expected [{}]",
			seen, do_tests
		)
	)?;

	let reader = find(byond, "/proc/auxtest_obs_reader")?.id();
	arm_left(byond, reader).map_err(refused)?;
	byond.clear_hooks();
	ensure(calls_left_alone(byond)?, "an observer still ran after Byond::clear_hooks")?;
	crate::raw_hooks::hook_left_over_again(byond)?;
	arm_left(byond, reader).map_err(refused)?;
	LEFT_ARMED.store(true, Ordering::Relaxed);
	byond.value(true)
}

pub fn refused_between_worlds(byond: Byond) -> Option<String> {
	match observers::set_unhandled_call_observer(byond, Some(on_unhandled)) {
		Err(HookFailure::NoWorld) => None,
		other => Some(format!("setting an observer between worlds gave {:?}, expected NoWorld", other.err()))
	}
}

pub fn arm_before_failed_init(byond: Byond) {
	let armed = find(byond, "/proc/auxtest_obs_reader")
		.map_err(|_| HookFailure::ProcNotFound)
		.and_then(|reader| arm_left(byond, reader.id()));
	*BEFORE_FAILED_INIT.lock().unwrap() = Some(armed);
}

byond_ffi_fn! {
	fn auxtest_obs_force_detour() -> String {
		force_detour();
		LEFT_FIRED.load(Ordering::Relaxed).to_string()
	}
}

byond_ffi_fn! {
	fn auxtest_observers_cleared_by_failed_init(fired: &str) -> String {
		FORCING.store(false, Ordering::Relaxed);
		match BEFORE_FAILED_INIT.lock().unwrap().take() {
			None => "nothing was armed before the failed init".to_owned(),
			Some(Err(HookFailure::CallsBypassDetour)) if calls_bypass_detour() => "SUCCESS".to_owned(),
			Some(Err(e)) => format!("arming observers before the failed init gave {}", e),
			Some(Ok(())) if fired == LEFT_FIRED.load(Ordering::Relaxed).to_string() => "SUCCESS".to_owned(),
			Some(Ok(())) => "an observer set before a failed init still ran".to_owned()
		}
	}
}

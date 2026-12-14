use std::cell::{Cell, RefCell};

use crate::{hooks::HookFailure, raw_types, Byond, ByondStatic, ProcId};

/// Called for every proc call reaching auxtools' call detour that no hook
/// handles or partly runs, before BYOND runs the proc's DM code. Panicking
/// aborts the process.
///
/// See [`set_unhandled_call_observer`].
pub type UnhandledCallObserver = fn(Byond, ProcId);

/// Called when a proc call opens a profile sample.
///
/// The returned token is passed back to [`ProfileEnd`] unchanged. Must not
/// call DM procs. Panicking aborts the process.
pub type ProfileBegin = extern "C" fn(proc_id: ProcId) -> u64;

/// Called when a proc call whose sample [`ProfileBegin`] opened returns, if
/// the same `end` is still set.
///
/// `hooked` is `true` when a hook ran some or all of the call: a managed hook,
/// or a raw hook that answered `1` or `2`. `inclusive` is the call's time,
/// including the calls it made, with excluded ticks taken out. `self_time` is
/// `inclusive` with the inclusive time of those calls taken out. Both are in
/// the units of [`profile_clock_now`]. Not called when a BYOND runtime error
/// unwinds through the call. Must not call DM procs. Panicking aborts the
/// process.
pub type ProfileEnd = extern "C" fn(proc_id: ProcId, hooked: bool, sample_token: u64, inclusive: u64, self_time: u64);

/// Called when a value BYOND keeps rises across a proc call. Panicking aborts
/// the process.
///
/// See [`set_sleep_watch`].
pub type SleepObserver = fn(Byond, Option<ProcId>);

/// Called before a proc in the caller-reader bracket runs.
///
/// A nonzero answer is passed to the matching [`CallerReaderLeave`]; `0` skips
/// it. Panicking aborts the process.
pub type CallerReaderEnter = extern "C" fn() -> u32;

/// Called after a proc in the caller-reader bracket returns or a BYOND runtime
/// error unwinds through it, with the answer of the [`CallerReaderEnter`] call
/// that opened it. Panicking aborts the process.
pub type CallerReaderLeave = extern "C" fn(built: u32);

/// Counters of profile samples whose time came out negative and was clamped to
/// zero. Both stay `0` unless the profile accounting is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileClamps {
	/// Samples whose excluded ticks exceeded their wall time.
	pub excluded: u64,
	/// Samples whose calls' inclusive time exceeded their own inclusive time.
	pub children: u64
}

extern "C" {
	static mut call_proc_by_id_profile_begin: Option<ProfileBegin>;
	static mut call_proc_by_id_profile_end: Option<ProfileEnd>;
	static mut call_proc_by_id_profile_tsc: u8;
	static mut call_proc_by_id_profile_excluded: u64;
	static call_proc_by_id_profile_clamps: u64;
	static call_proc_by_id_profile_self_clamps: u64;
	fn call_proc_by_id_profile_now() -> u64;

	static mut call_proc_by_id_pending_nested: *const u32;
	fn call_proc_by_id_current_caller(out: *mut u32) -> u8;

	static mut call_proc_by_id_caller_readers: *const u8;
	static mut call_proc_by_id_caller_reader_count: u32;
	static mut call_proc_by_id_caller_reader_enter: Option<CallerReaderEnter>;
	static mut call_proc_by_id_caller_reader_leave: Option<CallerReaderLeave>;
}

static UNHANDLED: ByondStatic<Cell<Option<UnhandledCallObserver>>> = ByondStatic::new(Cell::new(None));
static SLEEP: ByondStatic<Cell<Option<SleepObserver>>> = ByondStatic::new(Cell::new(None));
static READERS: ByondStatic<RefCell<Vec<u8>>> = ByondStatic::new(RefCell::new(Vec::new()));

fn armable(byond: Byond) -> Result<(), HookFailure> {
	if !crate::proc::tables_live(byond) {
		return Err(HookFailure::NoWorld);
	}
	if crate::hooks::calls_bypass_detour() {
		return Err(HookFailure::CallsBypassDetour);
	}
	Ok(())
}

fn update_armed(byond: Byond) {
	let armed = UNHANDLED.get(byond).get().is_some()
		|| SLEEP.get(byond).get().is_some()
		|| unsafe { call_proc_by_id_profile_end.is_some() || call_proc_by_id_caller_reader_count != 0 };
	crate::set_observers_armed(armed);
}

/// Sets or clears the observer called for every proc call reaching auxtools'
/// call detour that no hook handles or partly runs.
///
/// That is a call to a proc with no hook from this library, or a call a raw
/// hook declined with an answer other than `1` or `2`, in which case the
/// observer runs after the raw hook returns. Replaces any earlier observer.
/// While any observer in this module is set, every proc call reaching the
/// detour takes auxtools' full call path instead of skipping it. World
/// shutdown and [`Byond::clear_hooks`] clear it.
///
/// # Errors
///
/// When setting an observer:
///
/// - [`HookFailure::NoWorld`] if no world is initialized.
/// - [`HookFailure::CallsBypassDetour`] on Linux BYOND builds before
///   `516.1664`, where proc calls do not reach the call detour.
pub fn set_unhandled_call_observer(byond: Byond, observer: Option<UnhandledCallObserver>) -> Result<(), HookFailure> {
	if observer.is_some() {
		armable(byond)?;
	}
	UNHANDLED.get(byond).set(observer);
	update_armed(byond);
	Ok(())
}

pub(crate) fn observe_unhandled(byond: Byond, proc_id: ProcId) {
	if let Some(observer) = UNHANDLED.get(byond).get() {
		observer(byond, proc_id);
	}
}

/// Sets or clears the call profiler, a pair of callbacks that bracket every
/// proc call reaching auxtools' call detour.
///
/// `begin` runs before the call's hook or DM code and `end` after it, unless a
/// BYOND runtime error unwinds through the call. When a raw hook declines with
/// an answer other than `2`, the sample restarts after the hook returns, so
/// the hook's time is billed to the caller instead. Time spent in `begin` and
/// `end` is excluded from every sample. Replaces any earlier profiler; calls
/// already running when `end` changes end no sample. World shutdown
/// and [`Byond::clear_hooks`] clear it. Select the clock with
/// [`set_profile_clock_tsc`] before setting a profiler.
///
/// # Errors
///
/// As for [`set_unhandled_call_observer`].
pub fn set_call_profiler(byond: Byond, profiler: Option<(ProfileBegin, ProfileEnd)>) -> Result<(), HookFailure> {
	if profiler.is_some() {
		armable(byond)?;
	}
	unsafe {
		call_proc_by_id_profile_end = None;
		call_proc_by_id_profile_begin = profiler.map(|(begin, _)| begin);
		call_proc_by_id_profile_end = profiler.map(|(_, end)| end);
	}
	update_armed(byond);
	Ok(())
}

/// Selects the profile clock: the CPU's time stamp counter, in cycles, when
/// `tsc` is `true`, or a steady clock in nanoseconds (the default).
///
/// Only select the time stamp counter on a CPU whose counter runs at a
/// constant rate. The choice survives world shutdown and
/// [`Byond::clear_hooks`].
pub fn set_profile_clock_tsc(_: Byond, tsc: bool) {
	unsafe {
		call_proc_by_id_profile_tsc = u8::from(tsc);
	}
}

/// Returns the current reading of the profile clock selected by
/// [`set_profile_clock_tsc`].
pub fn profile_clock_now() -> u64 {
	unsafe { call_proc_by_id_profile_now() }
}

/// Removes `ticks` of the profile clock from every profile sample open now.
///
/// Use it for time a profiler spends on its own work inside a call, measured
/// with [`profile_clock_now`].
pub fn add_profile_excluded_ticks(_: Byond, ticks: u64) {
	unsafe {
		call_proc_by_id_profile_excluded = call_proc_by_id_profile_excluded.wrapping_add(ticks);
	}
}

/// Returns how many profile samples were clamped since the library loaded.
pub fn profile_clamps(_: Byond) -> ProfileClamps {
	unsafe {
		ProfileClamps {
			excluded: call_proc_by_id_profile_clamps,
			children: call_proc_by_id_profile_self_clamps
		}
	}
}

/// Sets or clears the sleep watch.
///
/// The watch reads the `u32` at `counter` before and after every proc call
/// reaching auxtools' call detour.
/// When the value after is greater, `observer` runs with the proc that made
/// the call. A call that started while no watch on `counter` was set is not
/// checked. A call made by a proc whose frame did not enter through auxtools'
/// call detour, such as one resumed after `sleep`, names the proc running in
/// BYOND's current frame instead. The observer receives `None` when neither
/// names a proc. Replaces any earlier watch. World shutdown and
/// [`Byond::clear_hooks`] clear it.
///
/// # Errors
///
/// As for [`set_unhandled_call_observer`].
///
/// # Safety
///
/// `counter` must stay readable until the watch is cleared or replaced.
pub unsafe fn set_sleep_watch(byond: Byond, watch: Option<(*const u32, SleepObserver)>) -> Result<(), HookFailure> {
	if watch.is_some() {
		armable(byond)?;
	}
	call_proc_by_id_pending_nested = watch.map_or(std::ptr::null(), |(counter, _)| counter);
	SLEEP.get(byond).set(watch.map(|(_, observer)| observer));
	update_armed(byond);
	Ok(())
}

/// Extends the sleep watch over code that is not a proc call through auxtools'
/// call detour, such as a call into a BYOND builtin.
///
/// Reads the sleep watch's counter when opened and again when dropped, and
/// runs the observer with the proc making the current call when it rose. Does
/// nothing unless a sleep watch on the same counter is set both when the span
/// opens and when it is dropped.
pub struct SleepWatchSpan {
	byond: Byond,
	counter: *const u32,
	before: u32
}

impl SleepWatchSpan {
	#[must_use]
	pub fn open(byond: Byond) -> Self {
		let counter = unsafe { call_proc_by_id_pending_nested };
		let before = if counter.is_null() { 0 } else { unsafe { *counter } };
		Self { byond, counter, before }
	}
}

impl Drop for SleepWatchSpan {
	fn drop(&mut self) {
		if self.counter.is_null() || self.counter != unsafe { call_proc_by_id_pending_nested } || unsafe { *self.counter } <= self.before {
			return;
		}
		let mut caller = 0;
		let named = unsafe { call_proc_by_id_current_caller(&raw mut caller) } != 0;
		report_sleep(self.byond, named.then_some(ProcId(caller)));
	}
}

fn report_sleep(byond: Byond, caller: Option<ProcId>) {
	let Some(observer) = SLEEP.get(byond).get() else {
		return;
	};
	observer(byond, caller.or_else(caller_from_current_frame));
}

fn caller_from_current_frame() -> Option<ProcId> {
	unsafe {
		let context = *raw_types::funcs::CURRENT_EXECUTION_CONTEXT;
		if context.is_null() {
			return None;
		}
		let instance = *(*context).proc_instance();
		if instance.is_null() {
			return None;
		}
		Some((*instance).proc)
	}
}

#[no_mangle]
extern "C" fn call_proc_by_id_sleep_rose(caller: ProcId) {
	if let Some(byond) = Byond::entered_by_byond() {
		report_sleep(byond, Some(caller));
	}
}

#[no_mangle]
extern "C" fn call_proc_by_id_sleep_rose_unnamed() {
	if let Some(byond) = Byond::entered_by_byond() {
		report_sleep(byond, None);
	}
}

/// Sets or clears the caller-reader bracket.
///
/// Every call to a proc in `readers` that reaches auxtools' call detour runs
/// `enter` before the proc's hook or DM code. When `enter` answers nonzero,
/// `leave` runs with that answer after the call returns or a BYOND runtime
/// error unwinds through it. A call keeps the `leave` that was set when
/// it entered, even if the bracket changes during the call. Replaces any
/// earlier bracket. World shutdown and [`Byond::clear_hooks`] clear it.
///
/// # Errors
///
/// As for [`set_unhandled_call_observer`], and [`HookFailure::ProcNotFound`]
/// if a proc in `readers` does not exist. A refused call leaves the earlier
/// bracket set.
pub fn set_caller_reader_bracket(byond: Byond, bracket: Option<(&[ProcId], CallerReaderEnter, CallerReaderLeave)>) -> Result<(), HookFailure> {
	if let Some((readers, ..)) = bracket {
		armable(byond)?;
		if readers.iter().any(|id| crate::proc::entry_by_id(*id).is_null()) {
			return Err(HookFailure::ProcNotFound);
		}
	}
	let (readers, enter, leave) = match bracket {
		Some((readers, enter, leave)) => (readers, Some(enter), Some(leave)),
		None => (&[][..], None, None)
	};
	let count = readers.iter().map(|id| id.0 + 1).max().unwrap_or(0);
	let mut bits = vec![0u8; count.div_ceil(8) as usize];
	for id in readers {
		bits[(id.0 >> 3) as usize] |= 1 << (id.0 & 7);
	}
	let mut stored = READERS.get(byond).borrow_mut();
	unsafe {
		call_proc_by_id_caller_reader_count = 0;
		*stored = bits;
		call_proc_by_id_caller_readers = stored.as_ptr();
		call_proc_by_id_caller_reader_enter = enter;
		call_proc_by_id_caller_reader_leave = leave;
		call_proc_by_id_caller_reader_count = count;
	}
	drop(stored);
	update_armed(byond);
	Ok(())
}

pub(crate) fn clear(byond: Byond) {
	UNHANDLED.get(byond).set(None);
	SLEEP.get(byond).set(None);
	unsafe {
		call_proc_by_id_profile_end = None;
		call_proc_by_id_profile_begin = None;
		call_proc_by_id_pending_nested = std::ptr::null();
		call_proc_by_id_caller_reader_count = 0;
		call_proc_by_id_caller_reader_enter = None;
		call_proc_by_id_caller_reader_leave = None;
		call_proc_by_id_caller_readers = std::ptr::null();
	}
	READERS.get(byond).borrow_mut().clear();
	crate::set_observers_armed(false);
}

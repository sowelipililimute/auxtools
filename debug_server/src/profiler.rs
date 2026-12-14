use std::{
	cell::{Cell, RefCell},
	collections::HashMap,
	time::Instant
};

use auxtools::{
	internals::{
		instruction_hook::{ticks_since_last, time_instructions, timestamp},
		procs::ProcInternals,
		raw_types
	},
	*
};

use auxtools_protocol::{ProfiledInstruction, ProfiledTotal};

const MOST_CALLS: usize = 1024;

const CODE_CACHE_SLOTS: usize = 256;

const FLOOR_HITS: u64 = 256;

#[derive(Clone, Copy, Default)]
struct Counter {
	hits: u64,
	timed: u64,
	ticks: u64,
	callee_ticks: u64,
	callee_timed: u64
}

struct Code {
	proc: u32,
	bytecode: usize,
	calls: u64,
	index: Box<[u32]>,
	counters: Vec<Counter>,
	offsets: Vec<u16>
}

#[derive(Clone, Copy)]
struct At(*mut Code, u32);

impl At {
	const NONE: Self = Self(std::ptr::null_mut(), 0);

	unsafe fn counter<'a>(self) -> Option<&'a mut Counter> {
		unsafe { self.0.as_mut() }.and_then(|code| code.counters.get_mut(self.1 as usize))
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Frame {
	ctx: usize,
	instance: usize
}

impl Frame {
	const NONE: Self = Self { ctx: 0, instance: 0 };

	unsafe fn of(ctx: *mut raw_types::procs::ExecutionContext) -> Self {
		if ctx.is_null() {
			return Self::NONE;
		}
		Self {
			ctx: ctx as usize,
			instance: unsafe { *(*ctx).proc_instance() } as usize
		}
	}
}

struct Call {
	caller: Frame,
	counter: At,
	ran: u64,
	timed: u64
}

struct Trail {
	last: Frame,
	last_parent: Frame,
	last_counter: At,
	last_opcode: u32,
	calls: Vec<Call>,
	ran: u64,
	timed: u64
}

impl Default for Trail {
	fn default() -> Self {
		Self {
			last: Frame::NONE,
			last_parent: Frame::NONE,
			last_counter: At::NONE,
			last_opcode: 0,
			calls: Vec::new(),
			ran: 0,
			timed: 0
		}
	}
}

pub struct Profiler {
	only: Option<Vec<u32>>,
	codes: HashMap<(u32, usize), Option<Box<Code>>>,
	cache: [(u32, usize, *mut Code); CODE_CACHE_SLOTS],
	trail: Trail,
	interrupted: Trail,
	sleep: u32,
	evaluating: bool,
	started: (Instant, u64),
	stopped: Option<(Instant, u64, f64)>
}

struct Profiling {
	profiler: RefCell<Option<Box<Profiler>>>,
	running: Cell<bool>
}

static PROFILING: ByondCell<Profiling> = ByondCell::new(|| Profiling {
	profiler: RefCell::new(None),
	running: Cell::new(false)
});

pub fn start(byond: Byond, only: Option<Vec<u32>>) {
	let Ok(profiling) = PROFILING.get(byond) else {
		return;
	};
	if let Ok(mut profiler) = profiling.profiler.try_borrow_mut() {
		*profiler = Some(Box::new(Profiler::new(only)));
		profiling.running.set(true);
		time_instructions(byond, true);
	}
}

pub fn stop(byond: Byond) {
	let Ok(profiling) = PROFILING.get(byond) else {
		return;
	};
	if profiling.running.replace(false) {
		time_instructions(byond, false);
		if let Ok(Some(profiler)) = profiling.profiler.try_borrow_mut().as_deref_mut() {
			profiler.stopped = Some((Instant::now(), timestamp(), profiler.floor()));
		}
	}
}

pub fn discard(byond: Byond) {
	stop(byond);
	let discarded = PROFILING
		.get(byond)
		.ok()
		.and_then(|profiling| profiling.profiler.try_borrow_mut().ok().map(|mut profiler| profiler.take()));
	drop(discarded);
}

pub fn exists(byond: Byond) -> bool {
	PROFILING
		.get(byond)
		.is_ok_and(|profiling| profiling.profiler.try_borrow().is_ok_and(|profiler| profiler.is_some()))
}

pub fn running(byond: Byond) -> bool {
	PROFILING.get(byond).is_ok_and(|profiling| profiling.running.get())
}

#[shutdown(world)]
fn profiler_shutdown(byond: Byond) {
	discard(byond);
}

#[inline]
pub fn enter(byond: Byond, ctx: *mut raw_types::procs::ExecutionContext, evaluating: bool) {
	let Ok(profiling) = PROFILING.get(byond) else {
		return;
	};
	if profiling.running.get() {
		if let Ok(Some(profiler)) = profiling.profiler.try_borrow_mut().as_deref_mut() {
			unsafe { profiler.enter(byond, ctx, evaluating) };
		}
	}
}

pub(crate) fn can_jump(opcode: u32) -> bool {
	use dmasm::Opcode::*;
	[
		Jmp,
		Jnz,
		Jz,
		Spawn,
		Switch,
		PickSwitch,
		SwitchRange,
		JmpOr,
		JmpAnd,
		JmpLoop,
		JnzLoop,
		JzLoop,
		ForRange,
		ForRangeStep,
		Try,
		Catch,
		TryJmp,
		SetCacheJmpIfNull,
		SetCachePopJmpIfNull
	]
	.iter()
	.any(|op| op.word() == opcode)
}

impl Profiler {
	fn new(only: Option<Vec<u32>>) -> Self {
		Profiler {
			only,
			codes: HashMap::new(),
			cache: [(0, 0, std::ptr::null_mut()); CODE_CACHE_SLOTS],
			trail: Trail::default(),
			interrupted: Trail::default(),
			sleep: dmasm::Opcode::Sleep.word(),
			evaluating: false,
			started: (Instant::now(), timestamp()),
			stopped: None
		}
	}

	unsafe fn enter(&mut self, byond: Byond, ctx: *mut raw_types::procs::ExecutionContext, evaluating: bool) {
		if evaluating != self.evaluating {
			self.evaluating = evaluating;
			let left = std::mem::replace(&mut self.trail, std::mem::take(&mut self.interrupted));
			if evaluating {
				self.interrupted = left;
			}
		}
		let spent = ticks_since_last(byond);
		let (frame, parent, bytecode, offset) = unsafe {
			(
				Frame::of(ctx),
				Frame::of(*(*ctx).next_context()),
				*(*ctx).bytecode(),
				*(*ctx).bytecode_offset() as usize
			)
		};

		let mut returned = None;
		let followed = if frame == self.trail.last {
			offset != 0 || can_jump(self.trail.last_opcode)
		} else if parent == self.trail.last && self.trail.last != Frame::NONE {
			true
		} else if let Some(depth) = self.trail.calls.iter().rposition(|call| call.caller == frame) {
			returned = Some(depth);
			true
		} else {
			frame == self.trail.last_parent
		};
		if let Some(spent) = spent.filter(|_| followed && self.trail.last_opcode != self.sleep) {
			self.trail.ran += spent;
			self.trail.timed += 1;
			if let Some(counter) = unsafe { self.trail.last_counter.counter() } {
				counter.ticks += spent;
				counter.timed += 1;
			}
		}

		if !followed {
			self.trail.calls.clear();
		} else if let Some(depth) = returned {
			self.trail.calls.truncate(depth + 1);
			if let Some(call) = self.trail.calls.pop() {
				if let Some(counter) = unsafe { call.counter.counter() } {
					counter.callee_ticks += self.trail.ran - call.ran;
					counter.callee_timed += self.trail.timed - call.timed;
				}
			}
		} else if frame != self.trail.last && parent == self.trail.last && self.trail.calls.len() < MOST_CALLS {
			self.trail.calls.push(Call {
				caller: self.trail.last,
				counter: self.trail.last_counter,
				ran: self.trail.ran,
				timed: self.trail.timed
			});
		}

		let code = self.code(bytecode, unsafe { (*(frame.instance as *mut raw_types::procs::ProcInstance)).proc });
		self.trail.last_counter = match unsafe { code.as_mut() } {
			Some(code) => {
				if offset == 0 && !(frame == self.trail.last && followed) {
					code.calls += 1;
				}
				code.hit(offset).map_or(At::NONE, |at| At(code, at))
			}
			None => At::NONE
		};
		self.trail.last = frame;
		self.trail.last_parent = parent;
		self.trail.last_opcode = crate::instruction_hooking::original_opcode(unsafe { bytecode.add(offset) });
	}

	fn code(&mut self, bytecode: *mut u32, proc: raw_types::procs::ProcId) -> *mut Code {
		let address = bytecode as usize;
		let slot = (address >> 3 ^ address >> 11 ^ proc.index() as usize) % CODE_CACHE_SLOTS;
		let (cached_proc, cached_address, cached) = self.cache[slot];
		if cached_address == address && cached_proc == proc.index() {
			return cached;
		}
		let only = &self.only;
		let code = self
			.codes
			.entry((proc.index(), address))
			.or_insert_with(|| Self::measured(only.as_deref(), bytecode, proc));
		let code = code.as_deref_mut().map_or(std::ptr::null_mut(), std::ptr::from_mut);
		self.cache[slot] = (proc.index(), address, code);
		code
	}

	fn measured(only: Option<&[u32]>, bytecode: *mut u32, proc: raw_types::procs::ProcId) -> Option<Box<Code>> {
		if only.is_some_and(|only| !only.contains(&proc.index())) {
			return None;
		}
		let proc = crate::proc_by_id(proc)?;
		if crate::launched::is_helper(&proc) {
			return None;
		}
		let (current, len) = unsafe { proc.bytecode_mut_ptr() };
		let len = if current == bytecode {
			len as usize
		} else {
			auxtools::internals::bytecode::bytecode_at(crate::byond(), bytecode)?.len()
		};
		Some(Box::new(Code {
			proc: proc.id().index(),
			bytecode: bytecode as usize,
			calls: 0,
			index: vec![0; len].into_boxed_slice(),
			counters: vec![],
			offsets: vec![]
		}))
	}

	fn clock(&self) -> (f64, f64) {
		let (ended, ticks) = self
			.stopped
			.map_or_else(|| (Instant::now(), timestamp()), |(ended, ticks, _)| (ended, ticks));
		let elapsed = ended.duration_since(self.started.0);
		let ticks = ticks.wrapping_sub(self.started.1).max(1);
		(elapsed.as_nanos() as f64 / ticks as f64, elapsed.as_secs_f64())
	}

	fn floor(&self) -> f64 {
		if let Some((.., floor)) = self.stopped {
			return floor;
		}
		self.codes
			.values()
			.flatten()
			.flat_map(|code| &code.counters)
			.filter(|counter| counter.timed >= FLOOR_HITS)
			.map(|counter| counter.ticks as f64 / counter.timed as f64)
			.reduce(f64::min)
			.unwrap_or(0.0)
	}
}

impl Code {
	fn hit(&mut self, offset: usize) -> Option<u32> {
		let index = self.index.get_mut(offset)?;
		if *index == 0 {
			self.counters.push(Counter::default());
			self.offsets.push(offset as u16);
			*index = self.counters.len() as u32;
		}
		let at = *index - 1;
		self.counters[at as usize].hits += 1;
		Some(at)
	}
}

impl Counter {
	fn took(&self, floor: f64, ns: f64) -> (u64, u64) {
		let own = match self.timed {
			0 => 0.0,
			timed => (self.ticks as f64 / timed as f64 - floor).max(0.0) * self.hits as f64
		};
		let callee = (self.callee_ticks as f64 - floor * self.callee_timed as f64).max(0.0);
		((own * ns) as u64, (callee * ns) as u64)
	}
}

pub struct Totals {
	pub seconds: f64,
	pub running: bool,
	pub overhead: f64,
	pub codes: Vec<(u32, usize, ProfiledTotal)>
}

pub fn totals(byond: Byond) -> Option<Totals> {
	let profiler = PROFILING.get(byond).ok()?.profiler.try_borrow().ok()?;
	let profiler = profiler.as_ref()?;
	let (ns, seconds) = profiler.clock();
	let floor = profiler.floor();
	let mut codes = vec![];
	for code in profiler.codes.values().flatten() {
		let mut total = ProfiledTotal {
			calls: code.calls,
			hits: 0,
			own_ns: 0,
			callee_ns: 0
		};
		for counter in &code.counters {
			let (own, callee) = counter.took(floor, ns);
			total.hits += counter.hits;
			total.own_ns += own;
			total.callee_ns += callee;
		}
		if total.hits != 0 {
			codes.push((code.proc, code.bytecode, total));
		}
	}
	Some(Totals {
		seconds,
		running: running(byond),
		overhead: floor * ns,
		codes
	})
}

pub fn instructions(byond: Byond, proc: u32, bytecode: usize) -> Option<Vec<ProfiledInstruction>> {
	let profiler = PROFILING.get(byond).ok()?.profiler.try_borrow().ok()?;
	let profiler = profiler.as_ref()?;
	let code = profiler.codes.get(&(proc, bytecode))?.as_ref()?;
	let (ns, _) = profiler.clock();
	let floor = profiler.floor();
	let mut instructions: Vec<ProfiledInstruction> = (code.counters.iter().zip(&code.offsets))
		.map(|(counter, offset)| {
			let (own_ns, callee_ns) = counter.took(floor, ns);
			ProfiledInstruction {
				offset_words: *offset,
				hits: counter.hits,
				own_ns,
				callee_ns
			}
		})
		.collect();
	instructions.sort_by_key(|instruction| instruction.offset_words);
	Some(instructions)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn code_with(proc: u32, bytecode: usize, counters: Vec<Counter>) -> Option<Box<Code>> {
		let offsets = (0..counters.len() as u16).collect();
		Some(Box::new(Code {
			proc,
			bytecode,
			calls: 0,
			index: Box::new([]),
			counters,
			offsets
		}))
	}

	fn timed_counter(hits: u64, timed: u64, ticks: u64) -> Counter {
		Counter {
			hits,
			timed,
			ticks,
			callee_ticks: 0,
			callee_timed: 0
		}
	}

	#[test]
	fn floor_is_zero_when_empty_or_below_threshold() {
		let mut profiler = Profiler::new(None);
		assert_eq!(profiler.floor(), 0.0);
		profiler.codes.insert(
			(1, 0x1000),
			code_with(1, 0x1000, vec![
				timed_counter(10, 10, 1_000),
				timed_counter(FLOOR_HITS - 1, FLOOR_HITS - 1, (FLOOR_HITS - 1) * 50),
			])
		);
		assert_eq!(profiler.floor(), 0.0);
	}

	#[test]
	fn floor_requires_floor_hits_timed_intervals_not_hits() {
		let mut profiler = Profiler::new(None);
		profiler.codes.insert(
			(1, 0x1000),
			code_with(1, 0x1000, vec![timed_counter(FLOOR_HITS * 4, FLOOR_HITS - 1, (FLOOR_HITS - 1) * 10)])
		);
		assert_eq!(profiler.floor(), 0.0);

		profiler.codes.insert(
			(2, 0x2000),
			code_with(2, 0x2000, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 80)])
		);
		assert_eq!(profiler.floor(), 80.0);
	}

	#[test]
	fn floor_picks_lowest_fractional_average_across_offsets_procs_and_versions() {
		let mut profiler = Profiler::new(None);
		profiler.codes.insert(
			(1, 0x1000),
			code_with(1, 0x1000, vec![
				timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 50 + 128),
				timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 40 + 64),
			])
		);
		profiler.codes.insert(
			(1, 0x2000),
			code_with(1, 0x2000, vec![timed_counter(
				FLOOR_HITS * 2,
				FLOOR_HITS * 2,
				FLOOR_HITS * 2 * 30 + FLOOR_HITS
			)])
		);
		profiler.codes.insert(
			(2, 0x3000),
			code_with(2, 0x3000, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 30 + 64)])
		);
		assert_eq!(profiler.floor(), 30.25);
	}

	#[test]
	fn floor_ignores_excluded_and_helper_code_entries() {
		let mut profiler = Profiler::new(None);
		profiler.codes.insert((1, 0x1000), None);
		profiler.codes.insert((2, 0x2000), None);
		assert_eq!(profiler.floor(), 0.0);

		profiler.codes.insert(
			(3, 0x3000),
			code_with(3, 0x3000, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 42)])
		);
		profiler.codes.insert((4, 0x4000), None);
		assert_eq!(profiler.floor(), 42.0);
	}

	#[test]
	fn floor_keeps_counters_separate_for_addresses_16kib_apart() {
		let mut profiler = Profiler::new(None);
		let first = 0x1000;
		let second = first + 0x4000;
		let third = second + 0x4000;
		profiler.codes.insert(
			(1, first),
			code_with(1, first, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 100)])
		);
		profiler.codes.insert(
			(2, second),
			code_with(2, second, vec![timed_counter(FLOOR_HITS * 4, FLOOR_HITS * 4, FLOOR_HITS * 4 * 500)])
		);
		assert_eq!(profiler.floor(), 100.0);

		profiler.codes.insert(
			(3, third),
			code_with(3, third, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 75)])
		);
		assert_eq!(profiler.floor(), 75.0);
	}

	#[test]
	fn floor_stays_frozen_after_stop() {
		let mut profiler = Profiler::new(None);
		profiler.codes.insert(
			(1, 0x1000),
			code_with(1, 0x1000, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 120)])
		);
		let frozen = profiler.floor();
		assert_eq!(frozen, 120.0);
		profiler.stopped = Some((Instant::now(), timestamp(), frozen));

		profiler.codes.insert(
			(2, 0x2000),
			code_with(2, 0x2000, vec![timed_counter(FLOOR_HITS, FLOOR_HITS, FLOOR_HITS * 10)])
		);
		assert_eq!(profiler.floor(), 120.0);
	}

	#[test]
	fn counter_took_subtracts_floor_clamps_to_zero_and_handles_untimed_hits() {
		let untimed = Counter {
			hits: 10,
			timed: 0,
			ticks: 0,
			callee_ticks: 0,
			callee_timed: 0
		};
		assert_eq!(untimed.took(50.0, 2.0), (0, 0));

		let below_floor = Counter {
			hits: 10,
			timed: 10,
			ticks: 400,
			callee_ticks: 150,
			callee_timed: 5
		};
		assert_eq!(below_floor.took(50.0, 2.0), (0, 0));

		let above_floor = Counter {
			hits: 10,
			timed: 4,
			ticks: 400,
			callee_ticks: 500,
			callee_timed: 4
		};
		assert_eq!(above_floor.took(50.0, 2.0), (1000, 600));
	}
}

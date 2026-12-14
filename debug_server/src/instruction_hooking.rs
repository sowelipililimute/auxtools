use std::{
	borrow::Cow,
	collections::HashMap,
	sync::{
		atomic::{AtomicU16, Ordering},
		LazyLock, Mutex, PoisonError
	}
};

use auxtools::{
	internals::{procs::ProcInternals, raw_types},
	*
};

use auxtools_protocol::{BreakpointReason, ContinueKind};

use crate::server::{Evaluation, Server};

const OPCODE_DBGFILE: u32 = 0x84;
const OPCODE_DBGLINE: u32 = 0x85;
const OPCODE_THROW: u32 = 0x12D;
const OPCODE_DEBUG_BREAK: u32 = 0x1337;
const OPCODE_DEBUG_OPERAND: u32 = 0x1338;

#[shutdown(world)]
fn instruction_hooking_shutdown(_: auxtools::Byond) {
	unhook_all();
}

#[derive(PartialEq, Eq, Copy, Clone)]
struct ProcInstanceRef(u16);

static LAST_MARK: AtomicU16 = AtomicU16::new(0x8000);

impl ProcInstanceRef {
	fn new(ptr: *mut raw_types::procs::ProcInstance) -> Self {
		let mark = match LAST_MARK.load(Ordering::Relaxed) {
			u16::MAX => 0x8001,
			last => last + 1
		};
		LAST_MARK.store(mark, Ordering::Relaxed);
		unsafe {
			(*ptr).mega_hack = mark;
		}
		Self(mark)
	}

	fn is(&self, ptr: *mut raw_types::procs::ProcInstance) -> bool {
		unsafe { self.0 == (*ptr).mega_hack }
	}

	unsafe fn is_frame(&self, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		unsafe { self.is(*(*ctx).proc_instance()) && !self.is_copy(ctx) }
	}

	unsafe fn is_copy(&self, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		unsafe {
			let mut at = *(*ctx).next_context();
			while !at.is_null() {
				if self.is(*(*at).proc_instance()) {
					return true;
				}
				at = *(*at).next_context();
			}
			false
		}
	}

	unsafe fn forget_copy(&self, ctx: *mut raw_types::procs::ExecutionContext) {
		unsafe {
			let instance = *(*ctx).proc_instance();
			if self.is(instance) && self.is_copy(ctx) {
				(*instance).mega_hack = 0;
			}
		}
	}
}

#[derive(Copy, Clone)]
enum DebuggerAction {
	None,
	Pause,
	StepOver {
		target: ProcInstanceRef,
		caller: Option<ProcInstanceRef>
	},
	StepInto {
		parent: ProcInstanceRef,
		caller: Option<ProcInstanceRef>
	},
	BreakOnNext,
	StepOut {
		target: ProcInstanceRef
	},
	StepOverInstruction {
		target: ProcInstanceRef,
		caller: Option<ProcInstanceRef>
	},
	StepIntoInstruction {
		parent: ProcInstanceRef,
		caller: Option<ProcInstanceRef>
	}
}

pub(crate) struct Stepper {
	action: DebuggerAction,
	last_frame: *mut raw_types::procs::ExecutionContext,
	last_opcode: u32,
	pause_asked: Option<std::time::Instant>,
	stepped_over: Vec<*mut u32>
}

impl Stepper {
	pub(crate) const fn new() -> Self {
		Self {
			action: DebuggerAction::None,
			last_frame: std::ptr::null_mut(),
			last_opcode: 0,
			pause_asked: None,
			stepped_over: Vec::new()
		}
	}

	pub(crate) fn stop(&mut self) {
		self.action = DebuggerAction::None;
		self.stepped_over.clear();
	}

	pub(crate) fn starts_call(&self, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		unsafe { *(*ctx).bytecode_offset() == 0 && !(ctx == self.last_frame && crate::profiler::can_jump(self.last_opcode)) }
	}

	unsafe fn step_over_breakpoint(&mut self, opcode_ptr: *mut u32, original: &[u32]) {
		unsafe { unarm(opcode_ptr, original) };
		self.stepped_over.push(opcode_ptr);
	}

	fn rearm_stepped_over(&mut self) {
		if self.stepped_over.is_empty() {
			return;
		}
		rearm(self.stepped_over.drain(..));
	}
}

fn rearm(stepped_over: impl Iterator<Item = *mut u32>) {
	let map = ORIGINAL_BYTECODE.lock().unwrap();
	for opcode_ptr in stepped_over {
		if let Some(original) = map.get(&PtrKey::new(opcode_ptr)) {
			unsafe { arm(opcode_ptr, original.len()) };
		}
	}
}

const PAUSE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(1);

const unsafe fn words_mut<'a>(ptr: *mut u32, count: usize) -> &'a mut [u32] {
	if ptr.is_null() || count == 0 {
		return &mut [];
	}
	unsafe { std::slice::from_raw_parts_mut(ptr, count) }
}

const unsafe fn unarm(opcode_ptr: *mut u32, original: &[u32]) {
	unsafe { std::ptr::copy_nonoverlapping(original.as_ptr(), opcode_ptr, original.len()) };
}

unsafe fn arm(opcode_ptr: *mut u32, length: usize) {
	let words = unsafe { std::slice::from_raw_parts_mut(opcode_ptr, length) };
	words[0] = OPCODE_DEBUG_BREAK;
	words[1..].fill(OPCODE_DEBUG_OPERAND);
}

#[derive(PartialEq, Eq, Hash)]
struct PtrKey(usize);

impl PtrKey {
	fn new(ptr: *mut u32) -> Self {
		unsafe { Self(std::mem::transmute(ptr)) }
	}
}

static ORIGINAL_BYTECODE: LazyLock<Mutex<HashMap<PtrKey, Vec<u32>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

static STEPPED_OVER_WHILE_HELD: Mutex<Vec<PtrKey>> = Mutex::new(Vec::new());

pub(crate) fn rearm_stepped_over_while_held() {
	let mut stepped_over = STEPPED_OVER_WHILE_HELD.lock().unwrap_or_else(PoisonError::into_inner);
	if !stepped_over.is_empty() {
		rearm(stepped_over.drain(..).map(|key| key.0 as *mut u32));
	}
}

pub(crate) fn runs_while_held(ctx: *mut raw_types::procs::ExecutionContext) {
	rearm_stepped_over_while_held();
	Evaluation::runs(ctx);
	let opcode_ptr = unsafe { (*(*ctx).bytecode()).add(*(*ctx).bytecode_offset() as usize) };
	if unsafe { *opcode_ptr } != OPCODE_DEBUG_BREAK {
		return;
	}
	let unarmed = match ORIGINAL_BYTECODE.lock().unwrap().get(&PtrKey::new(opcode_ptr)) {
		Some(original) => {
			unsafe { unarm(opcode_ptr, original) };
			true
		}
		None => false
	};
	if unarmed {
		STEPPED_OVER_WHILE_HELD
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.push(PtrKey::new(opcode_ptr));
	}
}

fn runs_another_procs_code(ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe {
		let instance = *(*ctx).proc_instance();
		crate::proc_by_id((*instance).proc).is_some_and(|proc| !std::ptr::eq(proc.bytecode_mut_ptr().0, *(*ctx).bytecode()))
	}
}

fn is_generated_proc(ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe {
		let instance = *(*ctx).proc_instance();
		if let Some(proc) = crate::proc_by_id((*instance).proc) {
			return proc.path().ends_with("(init)");
		}
	}

	true
}

fn get_proc_ctx(stack_id: u32) -> (*mut raw_types::procs::ExecutionContext, *mut raw_types::procs::ExecutionContext) {
	unsafe {
		let running = *raw_types::funcs::CURRENT_EXECUTION_CONTEXT;
		let caller = *(*running).next_context();
		let running = (running, caller);
		if stack_id == 0 {
			return running;
		}

		let buffer = (*raw_types::funcs::SUSPENDED_PROCS_BUFFER).buffer;
		let std::ops::Range { start: front, end: back } = raw_types::funcs::suspended_range();

		if back - front < stack_id as usize {
			return running;
		}

		let instance = *buffer.add(front + (stack_id - 1) as usize);
		let mut caller = std::ptr::null_mut();
		let mut ctx = (*instance).context;
		loop {
			let callee = *(*ctx).next_context();
			if callee.is_null() {
				return (ctx, caller);
			}
			caller = ctx;
			ctx = callee;
		}
	}
}

unsafe fn mark_caller(ctx: *mut raw_types::procs::ExecutionContext) -> Option<ProcInstanceRef> {
	if ctx.is_null() || crate::proc_by_id(unsafe { (**(*ctx).proc_instance()).proc }).is_some_and(|proc| crate::launched::runs_spawns(&proc)) {
		return None;
	}
	Some(ProcInstanceRef::new(unsafe { *(*ctx).proc_instance() }))
}

fn handle_breakpoint(server: &mut Server, ctx: *mut raw_types::procs::ExecutionContext, reason: BreakpointReason) -> Option<DebuggerAction> {
	let action = server.handle_breakpoint(ctx, reason)?;

	Some(match action {
		ContinueKind::Continue => DebuggerAction::None,
		ContinueKind::StepOver { stack_id } => {
			let (ctx, caller) = get_proc_ctx(stack_id);
			DebuggerAction::StepOver {
				target: ProcInstanceRef::new(unsafe { *(*ctx).proc_instance() }),
				caller: unsafe { mark_caller(caller) }
			}
		}
		ContinueKind::StepInto { stack_id } => {
			let (ctx, caller) = get_proc_ctx(stack_id);
			DebuggerAction::StepInto {
				parent: ProcInstanceRef::new(unsafe { *(*ctx).proc_instance() }),
				caller: unsafe { mark_caller(caller) }
			}
		}
		ContinueKind::StepOverInstruction { stack_id } => {
			let (ctx, caller) = get_proc_ctx(stack_id);
			DebuggerAction::StepOverInstruction {
				target: ProcInstanceRef::new(unsafe { *(*ctx).proc_instance() }),
				caller: unsafe { mark_caller(caller) }
			}
		}
		ContinueKind::StepIntoInstruction { stack_id } => {
			let (ctx, caller) = get_proc_ctx(stack_id);
			DebuggerAction::StepIntoInstruction {
				parent: ProcInstanceRef::new(unsafe { *(*ctx).proc_instance() }),
				caller: unsafe { mark_caller(caller) }
			}
		}
		ContinueKind::StepOut { stack_id } => {
			let (_, caller) = get_proc_ctx(stack_id);
			match unsafe { mark_caller(caller) } {
				Some(target) => DebuggerAction::StepOut { target },
				None => {
					server.step_ended();
					DebuggerAction::None
				}
			}
		}
	})
}

fn proc_instance_is_in_stack(mut ctx: *mut raw_types::procs::ExecutionContext, proc_ref: ProcInstanceRef) -> bool {
	unsafe {
		let mut found = false;

		while !ctx.is_null() {
			if proc_ref.is(*(*ctx).proc_instance()) {
				found = true;
				break;
			}
			ctx = *(*ctx).next_context();
		}

		found
	}
}

fn proc_instance_is_suspended(proc_ref: ProcInstanceRef) -> bool {
	unsafe {
		let buffer = (*raw_types::funcs::SUSPENDED_PROCS_BUFFER).buffer;
		let mut found = false;

		for x in raw_types::funcs::suspended_range() {
			let instance = *buffer.add(x);

			if proc_instance_is_in_stack((*instance).context, proc_ref) {
				found = true;
				break;
			}
		}

		found
	}
}

#[runtime_handler]
fn handle_runtime(byond: Byond, error: &str) {
	let ctx = unsafe { *raw_types::funcs::CURRENT_EXECUTION_CONTEXT };
	crate::coverage::runtime_error(byond, ctx);
	if crate::server_held() {
		if !unsafe { in_try_above_expression(byond, ctx) } {
			let inspect = crate::guard(|| {
				Evaluation::runtime(byond, error, ctx);
				Evaluation::take_interactive_stop(byond, error, ctx)
			})
			.unwrap_or(false);
			if inspect {
				crate::on_server(|server| {
					server.inspect_eval_runtime(byond, ctx, error);
				});
			}
		}
		return;
	}
	crate::on_server(|server| unsafe {
		server.spawn_runtime(byond, error, ctx);
		server.note_unwinding(ctx);

		let reason = BreakpointReason::Runtime {
			message: error.to_string(),
			caught: in_try(ctx)
		};
		if let Some(action) = handle_breakpoint(server, ctx, reason) {
			server.stepping.action = action;
			auxtools::internals::instruction_hook::hear_all();
		}
	});
}

unsafe fn in_try(mut ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe {
		while !ctx.is_null() {
			if *(*ctx).throw_handler() != 0 {
				return true;
			}
			ctx = *(*ctx).next_context();
		}
	}
	false
}

unsafe fn in_try_above_expression(byond: Byond, mut ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe {
		while !ctx.is_null() {
			if *(*ctx).throw_handler() != 0 {
				return true;
			}
			if crate::server::is_expression_frame(byond, ctx) {
				return false;
			}
			ctx = *(*ctx).next_context();
		}
	}
	false
}

unsafe fn thrown(ctx: *mut raw_types::procs::ExecutionContext) -> String {
	let size = unsafe { *(*ctx).stack_size() } as usize;
	if size == 0 {
		return "unnamed exception".to_owned();
	}
	let value = unsafe { Value::from_raw_borrowed(*(*(*ctx).stack()).add(size - 1)) };
	if let Ok(name) = value.get(byond_string!("name")) {
		if let Ok(text) = name.to_string_lossy() {
			return text;
		}
		if name != crate::byond().null() {
			if let Ok(text) = name.format() {
				return text;
			}
		}
	}
	match value.to_string_lossy() {
		Ok(text) => text,
		Err(_) => value.format().unwrap_or_else(|_| "unnamed exception".to_owned())
	}
}

pub(crate) const fn is_breakpoint_word(word: u32) -> bool {
	matches!(word, OPCODE_DEBUG_BREAK | OPCODE_DEBUG_OPERAND)
}

pub(crate) fn is_breakpoint(ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe { *(*(*ctx).bytecode()).add(*(*ctx).bytecode_offset() as usize) == OPCODE_DEBUG_BREAK }
}

unsafe fn in_helper(ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	let id = unsafe { (**(*ctx).proc_instance()).proc };
	crate::proc_by_id(id).is_some_and(|proc| crate::launched::is_helper(&proc))
}

#[inline(always)]
pub(crate) fn passes(byond: Byond, server: &mut Server, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	unsafe {
		let opcode = *(*(*ctx).bytecode()).add(*(*ctx).bytecode_offset() as usize);
		if opcode == OPCODE_DEBUG_BREAK
			|| opcode == OPCODE_THROW
			|| !matches!(server.stepping.action, DebuggerAction::None)
			|| !server.stepping.stepped_over.is_empty()
			|| server.has_watches()
			|| crate::profiler::running(byond)
			|| crate::waker::wants_world()
		{
			return false;
		}
		crate::waker::alive();
		server.stepping.last_frame = ctx;
		server.stepping.last_opcode = opcode;
		true
	}
}

pub(crate) fn rest(byond: Byond, server: &mut Server) {
	if !auxtools::internals::instruction_hook::hears_all() {
		return;
	}
	let rested = crate::coverage::with_heard(byond, auxtools::internals::instruction_hook::hear_only)
		.unwrap_or_else(|| auxtools::internals::instruction_hook::hear_only(&[OPCODE_THROW]));
	if !rested {
		return;
	}
	server.stepping.last_frame = std::ptr::null_mut();
	if crate::waker::wants_world() {
		auxtools::internals::instruction_hook::hear_all();
	}
}

impl Server {
	pub(crate) fn handle_instruction(&mut self, ctx: *mut raw_types::procs::ExecutionContext) {
		let server = self;
		server.stepping.rearm_stepped_over();

		if server.process() {
			server.stepping.action = DebuggerAction::Pause;
			server.stepping.pause_asked = Some(std::time::Instant::now());
		}

		let opcode_ptr = unsafe { (*(*ctx).bytecode()).add(*(*ctx).bytecode_offset() as usize) };
		let opcode = unsafe { *opcode_ptr };
		let is_dbgline = opcode == OPCODE_DBGLINE;

		let mut did_breakpoint = false;

		if server.has_watches() {
			server.end_unwound_watches(ctx);
			if let Some(changes) = server.watched_changes(ctx) {
				if let Some(action) = handle_breakpoint(server, ctx, BreakpointReason::Data { changes }) {
					server.stepping.action = action;
					did_breakpoint = true;
				}
			}
		}

		unsafe {
			let action = if did_breakpoint { DebuggerAction::None } else { server.stepping.action };

			match action {
				DebuggerAction::StepOver { target: frame, .. }
				| DebuggerAction::StepInto { parent: frame, .. }
				| DebuggerAction::StepOut { target: frame }
				| DebuggerAction::StepOverInstruction { target: frame, .. }
				| DebuggerAction::StepIntoInstruction { parent: frame, .. } => {
					if server.stepping.starts_call(ctx) {
						(**(*ctx).proc_instance()).mega_hack = 0;
					}
					frame.forget_copy(ctx);
				}
				_ => {}
			}
			server.stepping.last_frame = ctx;
			server.stepping.last_opcode = original_opcode(opcode_ptr);

			match action {
				DebuggerAction::None => {}

				DebuggerAction::Pause if server.stepping.pause_asked.is_some_and(|asked| asked.elapsed() < PAUSE_PATIENCE) && in_helper(ctx) => {}

				DebuggerAction::Pause => {
					server.stepping.action = DebuggerAction::None;
					server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Pause).unwrap_or(DebuggerAction::None);
					did_breakpoint = true;
				}

				DebuggerAction::BreakOnNext if is_dbgline || opcode == OPCODE_DBGFILE => {}

				DebuggerAction::BreakOnNext => {
					server.stepping.action = DebuggerAction::None;
					server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Step).unwrap_or(DebuggerAction::None);
					did_breakpoint = true;
				}

				DebuggerAction::StepOver { target, caller } => {
					if is_dbgline && target.is_frame(ctx) {
						server.stepping.action = DebuggerAction::BreakOnNext;
					} else if !proc_instance_is_in_stack(ctx, target) && !proc_instance_is_suspended(target) {
						server.stepping.action = DebuggerAction::None;
						if caller.is_some_and(|caller| caller.is_frame(ctx)) {
							server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Step).unwrap_or(DebuggerAction::None);
							did_breakpoint = true;
						} else {
							server.step_ended();
						}
					}
				}

				DebuggerAction::StepInto { parent, caller } => {
					if !is_generated_proc(ctx) {
						let is_in_parent = parent.is_frame(ctx);

						if is_dbgline && is_in_parent {
							server.stepping.action = DebuggerAction::BreakOnNext;
						} else if !is_in_parent {
							let in_stack = proc_instance_is_in_stack(ctx, parent);
							let is_suspended = proc_instance_is_suspended(parent);

							if !in_stack && !is_suspended {
								server.stepping.action = DebuggerAction::None;
								if caller.is_some_and(|caller| caller.is_frame(ctx)) {
									server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Step).unwrap_or(DebuggerAction::None);
									did_breakpoint = true;
								} else {
									server.step_ended();
								}
							} else if in_stack && is_dbgline {
								server.stepping.action = DebuggerAction::BreakOnNext;
							}
						}
					}
				}

				DebuggerAction::StepOverInstruction { target: frame, caller } | DebuggerAction::StepIntoInstruction { parent: frame, caller } => {
					let into = matches!(action, DebuggerAction::StepIntoInstruction { .. });
					let here = frame.is_frame(ctx) || (into && proc_instance_is_in_stack(ctx, frame));
					let over = !here && !proc_instance_is_in_stack(ctx, frame) && !proc_instance_is_suspended(frame);
					if here || over {
						server.stepping.action = DebuggerAction::None;
						if here || caller.is_some_and(|caller| caller.is_frame(ctx)) {
							server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Step).unwrap_or(DebuggerAction::None);
							did_breakpoint = true;
						} else {
							server.step_ended();
						}
					}
				}

				DebuggerAction::StepOut { target } => {
					if !is_generated_proc(ctx) {
						if target.is_frame(ctx) {
							server.stepping.action = DebuggerAction::None;
							server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Step).unwrap_or(DebuggerAction::None);
							did_breakpoint = true;
						} else {
							let in_stack = proc_instance_is_in_stack(ctx, target);
							let is_suspended = proc_instance_is_suspended(target);

							if !in_stack && !is_suspended {
								server.stepping.action = DebuggerAction::None;
								server.step_ended();
							}
						}
					}
				}
			}
		}

		if original_opcode(opcode_ptr) == OPCODE_THROW {
			server.note_unwinding(ctx);
			unsafe {
				let (message, caught) = (thrown(ctx), in_try(ctx));
				if did_breakpoint {
					server.journal_runtime(ctx, &message, caught);
				} else if let Some(action) = handle_breakpoint(server, ctx, BreakpointReason::Runtime { message, caught }) {
					server.stepping.action = action;
					did_breakpoint = true;
				}
			}
		}

		let opcode = unsafe { *opcode_ptr };
		if opcode == OPCODE_DEBUG_BREAK {
			if !did_breakpoint && !runs_another_procs_code(ctx) {
				let stepping = server.stepping.action;
				server.stepping.action = DebuggerAction::None;
				server.stepping.action = handle_breakpoint(server, ctx, BreakpointReason::Breakpoint).unwrap_or(stepping);
			}

			let map = ORIGINAL_BYTECODE.lock().unwrap();
			if let Some(original) = map.get(&PtrKey::new(opcode_ptr)) {
				unsafe {
					if original.first() == Some(&OPCODE_DBGLINE) {
						match server.stepping.action {
							DebuggerAction::StepOver { target: frame, .. } | DebuggerAction::StepInto { parent: frame, .. }
								if frame.is_frame(ctx) =>
							{
								server.stepping.action = DebuggerAction::BreakOnNext;
							}
							_ => {}
						}
					}

					server.stepping.step_over_breakpoint(opcode_ptr, original);
				}
			}
		}

		if server.has_watches() {
			server.end_returning_watches(ctx);
		}
	}
}

#[derive(Debug)]
pub enum InstructionHookError {
	InvalidOffset,
	NoOwnCode
}

fn instruction_length(proc: &Proc, offset: u32) -> Option<usize> {
	crate::code_index::of(proc).instruction_length(offset)
}

pub fn hook_instruction(proc: &Proc, offset: u32) -> Result<(), InstructionHookError> {
	let instruction_length = instruction_length(proc, offset).ok_or(InstructionHookError::InvalidOffset)?;
	unsafe { auxtools::internals::bytecode::own_code(proc) }.map_err(|_| InstructionHookError::NoOwnCode)?;

	let bytecode;
	let opcode;
	let opcode_ptr;

	unsafe {
		bytecode = {
			let (ptr, count) = proc.bytecode_mut_ptr();
			words_mut(ptr, count as usize)
		};

		opcode_ptr = bytecode.as_mut_ptr().add(offset as usize);
		opcode = *opcode_ptr;
	}

	if opcode == OPCODE_DEBUG_BREAK {
		return Ok(());
	}

	unsafe {
		ORIGINAL_BYTECODE.lock().unwrap().insert(
			PtrKey::new(opcode_ptr),
			std::slice::from_raw_parts(opcode_ptr, instruction_length).to_vec()
		);
	}

	unsafe { arm(opcode_ptr, instruction_length) };
	Ok(())
}

#[derive(Debug)]
pub enum InstructionUnhookError {
	InvalidOffset
}

pub fn unhook_instruction(proc: &Proc, offset: u32) -> Result<(), InstructionUnhookError> {
	instruction_length(proc, offset).ok_or(InstructionUnhookError::InvalidOffset)?;

	let opcode_ptr = unsafe {
		let bytecode = {
			let (ptr, count) = proc.bytecode_mut_ptr();
			words_mut(ptr, count as usize)
		};

		bytecode.as_mut_ptr().add(offset as usize)
	};

	let mut map = ORIGINAL_BYTECODE.lock().unwrap();
	if let Some(original) = map.get(&PtrKey::new(opcode_ptr)) {
		unsafe {
			std::ptr::copy_nonoverlapping(original.as_ptr(), opcode_ptr, original.len());
		}

		map.remove(&PtrKey::new(opcode_ptr));
	}

	Ok(())
}

pub fn unhook_all() {
	for (opcode_ptr, original) in ORIGINAL_BYTECODE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).drain() {
		unsafe {
			std::ptr::copy_nonoverlapping(original.as_ptr(), opcode_ptr.0 as *mut u32, original.len());
		}
	}
	STEPPED_OVER_WHILE_HELD.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

pub(crate) fn original_opcode(opcode_ptr: *mut u32) -> u32 {
	let opcode = unsafe { *opcode_ptr };
	if opcode != OPCODE_DEBUG_BREAK {
		return opcode;
	}
	let original = ORIGINAL_BYTECODE
		.lock()
		.unwrap()
		.get(&PtrKey::new(opcode_ptr))
		.and_then(|original| original.first().copied());
	original.unwrap_or(opcode)
}

pub(crate) fn original_dbg_line(opcode_ptr: *mut u32) -> Option<u32> {
	let opcode = unsafe { *opcode_ptr };
	if opcode == OPCODE_DBGLINE {
		return Some(unsafe { *opcode_ptr.add(1) });
	}
	if opcode != OPCODE_DEBUG_BREAK {
		return None;
	}
	ORIGINAL_BYTECODE
		.lock()
		.unwrap()
		.get(&PtrKey::new(opcode_ptr))
		.and_then(|original| (original.first() == Some(&OPCODE_DBGLINE)).then(|| original.get(1).copied()).flatten())
}

#[cfg(test)]
pub(crate) fn with_patched<R>(patches: &[(*mut u32, &[u32])], work: impl FnOnce() -> R) -> R {
	struct Guard(Vec<(*mut u32, Vec<u32>)>);
	impl Drop for Guard {
		fn drop(&mut self) {
			let mut map = ORIGINAL_BYTECODE.lock().unwrap_or_else(PoisonError::into_inner);
			for (ptr, original) in self.0.drain(..) {
				unsafe { unarm(ptr, &original) };
				map.remove(&PtrKey::new(ptr));
			}
		}
	}
	let mut saved = Vec::with_capacity(patches.len());
	{
		let mut map = ORIGINAL_BYTECODE.lock().unwrap_or_else(PoisonError::into_inner);
		for &(ptr, original) in patches {
			let original = original.to_vec();
			map.insert(PtrKey::new(ptr), original.clone());
			unsafe { arm(ptr, original.len()) };
			saved.push((ptr, original));
		}
	}
	let _guard = Guard(saved);
	work()
}

pub fn hooked_offsets(proc: &Proc) -> Vec<u32> {
	let (start, count) = unsafe { proc.bytecode_mut_ptr() };
	let start = start as usize;
	let end = start + count as usize * std::mem::size_of::<u32>();

	let mut offsets: Vec<u32> = ORIGINAL_BYTECODE
		.lock()
		.unwrap()
		.keys()
		.filter(|ptr| (start..end).contains(&ptr.0))
		.map(|ptr| ((ptr.0 - start) / std::mem::size_of::<u32>()) as u32)
		.collect();
	offsets.sort_unstable();
	offsets
}

pub fn original_code(proc: &Proc) -> Cow<'_, [u32]> {
	let mut code = Cow::Borrowed(unsafe { proc.bytecode_ref() });
	let start = code.as_ptr() as usize;
	unhook_copy(start, &mut code);
	code
}

pub(crate) fn original_words(start: *const u32, hooked: Vec<u32>) -> Vec<u32> {
	let mut code = Cow::Owned(hooked);
	unhook_copy(start as usize, &mut code);
	code.into_owned()
}

fn unhook_copy(start: usize, code: &mut Cow<'_, [u32]>) {
	let words = start..start + std::mem::size_of_val::<[u32]>(code);
	for (opcode_ptr, original) in ORIGINAL_BYTECODE.lock().unwrap().iter() {
		if !words.contains(&opcode_ptr.0) {
			continue;
		}
		let offset = (opcode_ptr.0 - start) / std::mem::size_of::<u32>();
		if let Some(hooked) = code.to_mut().get_mut(offset..offset + original.len()) {
			hooked.copy_from_slice(original);
		}
	}
}

pub fn hooked_at(proc: &Proc, offset: usize) -> bool {
	let code = unsafe { proc.bytecode_ref() };
	let Some(&word) = code.get(offset) else {
		return false;
	};
	let at = code.as_ptr() as usize + offset * std::mem::size_of::<u32>();
	ORIGINAL_BYTECODE.lock().unwrap().iter().any(|(opcode_ptr, original)| {
		let within = at.checked_sub(opcode_ptr.0).map(|bytes| bytes / std::mem::size_of::<u32>());
		within.and_then(|within| original.get(within)).is_some_and(|&was| was != word)
	})
}

pub fn unpatched(start: *const u32, mut bytecode: Vec<u32>) -> Vec<u32> {
	for (opcode_ptr, original) in ORIGINAL_BYTECODE.lock().unwrap().iter() {
		let Some(offset) = opcode_ptr.0.checked_sub(start as usize).map(|bytes| bytes / std::mem::size_of::<u32>()) else {
			continue;
		};

		if let Some(hooked) = bytecode.get_mut(offset..offset + original.len()) {
			hooked.copy_from_slice(original);
		}
	}

	bytecode
}

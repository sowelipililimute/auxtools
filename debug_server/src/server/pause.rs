use super::*;

pub(super) struct State {
	pub(super) active: OnceCell<Vec<debug::StackFrame>>,
	pub(super) suspended: OnceCell<Vec<Vec<debug::StackFrame>>>,
	pub(super) sleeping: usize,
	pub(super) variables: RefCell<Vec<Variables>>,
	pub(super) variables_to_refs: RefCell<HashMap<Variables, VariablesRef>>,
	pub(super) sleeping_frames: RefCell<Vec<SleepingFrame>>,
	pub(super) sleeping_frame_ids: RefCell<HashMap<SleepingFrame, u32>>,
	eval_stub: Option<usize>
}

pub(super) const EVAL_FRAMES: u32 = 1 << 29;
pub(super) const SLEEPING_FRAMES: u32 = 1 << 30;
pub(super) const EVAL_VARS_BASE: i32 = 1 << 28;

const ENDING_LIMIT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) struct SleepingFrame {
	pub(super) thread: u32,
	pub(super) depth: usize,
	pub(super) instance: usize
}

impl State {
	pub(super) fn new() -> Self {
		Self {
			active: OnceCell::new(),
			suspended: OnceCell::new(),
			sleeping: DEFAULT_SLEEPING_STACKS as usize,
			variables: RefCell::new(vec![]),
			variables_to_refs: RefCell::new(HashMap::new()),
			sleeping_frames: RefCell::new(vec![]),
			sleeping_frame_ids: RefCell::new(HashMap::new()),
			eval_stub: None
		}
	}

	pub(super) fn for_evaluation(active: Vec<debug::StackFrame>, stub_ctx: usize) -> Self {
		let frames = OnceCell::new();
		let _ = frames.set(active);
		let suspended = OnceCell::new();
		let _ = suspended.set(vec![]);
		Self {
			active: frames,
			suspended,
			sleeping: 0,
			variables: RefCell::new(vec![]),
			variables_to_refs: RefCell::new(HashMap::new()),
			sleeping_frames: RefCell::new(vec![]),
			sleeping_frame_ids: RefCell::new(HashMap::new()),
			eval_stub: Some(stub_ctx)
		}
	}

	pub(super) const fn is_evaluation(&self) -> bool {
		self.eval_stub.is_some()
	}

	pub(super) fn is_eval_stub(&self, frame: &debug::StackFrame) -> bool {
		self.eval_stub == Some(frame.context as usize)
	}

	pub(super) fn active_frame_id(&self, depth: usize) -> Option<u32> {
		let depth = u32::try_from(depth).ok()?;
		if self.is_evaluation() {
			EVAL_FRAMES.checked_add(depth).filter(|&id| id < SLEEPING_FRAMES)
		} else {
			(depth < EVAL_FRAMES).then_some(depth)
		}
	}

	pub(super) fn active_frame_depth(&self, id: u32) -> Option<usize> {
		if self.is_evaluation() {
			(EVAL_FRAMES..SLEEPING_FRAMES).contains(&id).then(|| (id - EVAL_FRAMES) as usize)
		} else {
			(id < EVAL_FRAMES).then_some(id as usize)
		}
	}

	pub(super) fn sleeping_frame_id(&self, frame: SleepingFrame) -> u32 {
		let mut frames = self.sleeping_frames.borrow_mut();
		*self.sleeping_frame_ids.borrow_mut().entry(frame).or_insert_with(|| {
			frames.push(frame);
			SLEEPING_FRAMES + (frames.len() as u32 - 1)
		})
	}

	pub(super) fn sleeping_frame(&self, id: u32) -> Option<SleepingFrame> {
		self.sleeping_frames.borrow().get(id.checked_sub(SLEEPING_FRAMES)? as usize).copied()
	}

	pub(super) fn invalidate_stacks(&mut self) {
		self.active = OnceCell::new();
		self.suspended = OnceCell::new();
	}

	pub(super) fn active(&self) -> &Vec<debug::StackFrame> {
		self.active.get_or_init(|| debug::CallStacks::active(crate::byond()))
	}

	pub(super) fn suspended(&self) -> &Vec<Vec<debug::StackFrame>> {
		self.suspended
			.get_or_init(|| debug::CallStacks::suspended_first(crate::byond(), self.sleeping))
	}

	pub(super) fn read_sleeping(&mut self, sleeping: usize) {
		if sleeping > self.sleeping {
			self.sleeping = sleeping;
			self.suspended = OnceCell::new();
		}
	}

	pub(super) fn get_ref(&self, vars: Variables) -> VariablesRef {
		let mut variables_to_refs = self.variables_to_refs.borrow_mut();
		let mut variables = self.variables.borrow_mut();
		(*variables_to_refs.entry(vars.clone()).or_insert_with(|| {
			let offset = i32::try_from(variables.len()).ok().and_then(|n| n.checked_add(1));
			let raw = match (self.is_evaluation(), offset) {
				(true, Some(offset)) => EVAL_VARS_BASE.checked_add(offset).unwrap_or(0),
				(false, Some(offset)) if offset < EVAL_VARS_BASE => offset,
				_ => 0
			};
			if raw != 0 {
				variables.push(vars);
			}
			VariablesRef(raw)
		}))
		.clone()
	}

	pub(super) fn get_variables(&self, reference: VariablesRef) -> Option<Variables> {
		let variables = self.variables.borrow();
		let index = if self.is_evaluation() {
			usize::try_from(reference.0.checked_sub(EVAL_VARS_BASE)?).ok()?.checked_sub(1)?
		} else {
			if reference.0 >= EVAL_VARS_BASE {
				return None;
			}
			usize::try_from(reference.0).ok()?.checked_sub(1)?
		};
		variables.get(index).cloned()
	}
}

pub(super) struct DeferredEnding {
	pub(super) asking: Asking,
	pub(super) command: String
}

pub(super) enum EvalInspection {
	Idle,
	Running {
		owner: ClientId,
		asking: Asking,
		token: u64,
		arg_names: Vec<String>
	},
	Inspecting {
		outer_pause: Box<Pausing>
	},
	Finishing {
		owner: ClientId,
		finish_asking: Option<Asking>,
		abandoned: bool,
		deferred_ending: Option<DeferredEnding>
	},
	Abandoned
}

impl EvalInspection {
	pub(super) const fn is_abandoned(&self) -> bool {
		matches!(self, Self::Finishing { abandoned: true, .. } | Self::Abandoned)
	}
}

pub(super) struct Pausing {
	pub(super) state: Option<State>,
	pub(super) paused: Option<(Stop, Vec<breakpoints::Claimant>)>,
	pub(super) ending: Option<Instant>,
	pub(super) stepper: Option<ClientId>
}

impl Pausing {
	pub(super) const fn new() -> Self {
		Self {
			state: None,
			paused: None,
			ending: None,
			stepper: None
		}
	}

	pub(super) fn shown(stack: &[debug::StackFrame]) -> &[debug::StackFrame] {
		match stack.iter().rposition(|frame| !crate::launched::runs_spawns(&frame.proc)) {
			Some(last) => &stack[..=last],
			None => stack
		}
	}

	pub(super) fn only_runs_spawns(instance: *mut raw_types::procs::ProcInstance) -> bool {
		let mut ctx = unsafe { (*instance).context };
		while !ctx.is_null() {
			let proc = crate::proc_by_id(unsafe { (**(*ctx).proc_instance()).proc });
			if !proc.is_some_and(|proc| crate::launched::runs_spawns(&proc)) {
				return false;
			}
			ctx = unsafe { *(*ctx).next_context() };
		}
		true
	}

	pub(super) fn thread_of(&self, stack: &[debug::StackFrame]) -> u32 {
		Self::shown(stack)
			.last()
			.map_or(0, |frame| unsafe { (*frame.instance).argslist_idx.id }.wrapping_add(1))
	}

	pub(super) fn stack_position(&self, thread: u32) -> Option<usize> {
		let state = self.state.as_ref()?;
		if thread == 0 {
			return Some(0);
		}
		let is = |stack: &[debug::StackFrame]| self.thread_of(stack) == thread;
		if is(state.active()) {
			return Some(0);
		}
		if state.is_evaluation() {
			return None;
		}
		state.suspended().iter().position(|stack| is(stack)).map(|at| at + 1)
	}

	pub(super) fn is_eval_stub(&self, frame: &debug::StackFrame) -> bool {
		self.state.as_ref().is_some_and(|state| state.is_eval_stub(frame))
	}

	pub(super) fn get_stack(&self, position: usize) -> Option<&Vec<debug::StackFrame>> {
		let state = self.state.as_ref()?;

		if position == 0 {
			return Some(state.active());
		}

		if state.is_evaluation() {
			return None;
		}

		state.suspended().get(position - 1)
	}

	pub(super) fn get_stack_frame(&self, frame_index: u32) -> Option<&debug::StackFrame> {
		let state = self.state.as_ref()?;
		if let Some(depth) = state.active_frame_depth(frame_index) {
			return state.active().get(depth);
		}
		if state.is_evaluation() {
			return None;
		}

		let frame = state.sleeping_frame(frame_index)?;
		let position = self.stack_position(frame.thread).filter(|&position| position != 0)?;
		self.get_stack(position)?
			.get(frame.depth)
			.filter(|found| found.instance as usize == frame.instance)
	}

	pub(super) fn stop_for(&self, client: Option<ClientId>) -> Option<Stop> {
		let (stop, paused_by) = self.paused.as_ref()?;
		Some(Stop {
			paused_by: (paused_by.iter()).filter(|by| Some(by.client) == client).map(|by| by.id).collect(),
			..stop.clone()
		})
	}

	pub(super) fn frame_asleep(&self, frame_index: u32) -> bool {
		let sleeping = self.state.as_ref().and_then(|state| state.sleeping_frame(frame_index));
		sleeping.is_some_and(|frame| frame.depth == 0)
	}

	pub(super) fn ending(&self) -> bool {
		self.ending.is_some_and(|since| since.elapsed() < ENDING_LIMIT)
	}
}

impl Server {
	pub(super) fn handle_stacks(&mut self, sleeping: Option<u32>) {
		if let Some(state) = self.pause.state.as_ref().filter(|state| state.is_evaluation()) {
			let stack = state.active();
			let stacks = if stack.is_empty() {
				vec![]
			} else {
				let (name, file, line) = if state.is_eval_stub(&stack[0]) {
					(EVALUATION_FRAME.to_owned(), None, None)
				} else {
					let (file, line) = self.codes.frame_place(&stack[0], false);
					(unnamed::proc_name(&stack[0].proc), file, line)
				};
				vec![Stack {
					id: self.pause.thread_of(stack),
					name,
					file,
					line,
					sleeping: false
				}]
			};
			self.answer(Response::Stacks { stacks, sleeping: 0 });
			return;
		}
		let sleeping = sleeping.unwrap_or(DEFAULT_SLEEPING_STACKS) as usize;
		let mut asleep = 0;
		if let Some(state) = &mut self.pause.state {
			let helpers: Vec<bool> = debug::CallStacks::suspended_instances(crate::byond())
				.into_iter()
				.map(Pausing::only_runs_spawns)
				.collect();
			asleep = helpers.iter().filter(|&&helper| !helper).count();
			state.read_sleeping(stacks_to_read(&helpers, sleeping));
		}
		let stacks = match &self.pause.state {
			Some(state) => {
				let suspended = state
					.suspended()
					.iter()
					.filter(|stack| !stack.iter().all(|frame| crate::launched::runs_spawns(&frame.proc)))
					.take(sleeping);
				let listed = std::iter::once(state.active()).chain(suspended);
				listed
					.enumerate()
					.filter(|(_, stack)| !stack.is_empty())
					.map(|(position, stack)| {
						let (file, line) = self.codes.frame_place(&stack[0], position != 0);
						Stack {
							id: self.pause.thread_of(stack),
							name: unnamed::proc_name(&stack[0].proc),
							file,
							line,
							sleeping: position != 0
						}
					})
					.collect()
			}

			None => vec![]
		};

		self.answer(Response::Stacks {
			stacks,
			sleeping: asleep as u32
		});
	}

	pub(super) fn handle_stack_frames(&mut self, thread: u32, start_frame: Option<u32>, count: Option<u32>) {
		let position = self.pause.stack_position(thread);
		let response = match position.and_then(|position| self.pause.get_stack(position)) {
			Some(stack) => {
				let stack_id = position.unwrap_or(0);
				let thread = self.pause.thread_of(stack);
				let stack = Pausing::shown(stack);
				let start_frame = start_frame.unwrap_or(0);
				let end_frame = start_frame.saturating_add(count.unwrap_or(stack.len() as u32));

				let start_frame = start_frame as usize;
				let end_frame = end_frame as usize;

				let mut frames = vec![];

				for i in start_frame..end_frame {
					if i >= stack.len() {
						break;
					}

					let Some(id) = (match &self.pause.state {
						Some(state) if stack_id != 0 => Some(state.sleeping_frame_id(SleepingFrame {
							thread,
							depth: i,
							instance: stack[i].instance as usize
						})),
						Some(state) => state.active_frame_id(i),
						None => u32::try_from(i).ok()
					}) else {
						continue;
					};
					let info = if self.pause.is_eval_stub(&stack[i]) {
						StackFrame {
							id,
							instruction: InstructionRef {
								proc: ProcRef {
									path: EVALUATION_FRAME.to_owned(),
									override_id: 0
								},
								offset_words: stack[i].offset as u32
							},
							line: None,
							file: None,
							old_code: false,
							code: self.codes.code_of(&stack[i], false)
						}
					} else {
						self.codes.frame_info(&stack[i], id, stack_id != 0 && i == 0)
					};
					frames.push(info);
				}

				Response::StackFrames {
					frames,
					total_count: stack.len() as u32
				}
			}

			None => {
				if self.pause.state.is_none() {
					self.notify("received StackFrames request when not paused");
				}
				Response::StackFrames {
					frames: vec![],
					total_count: 0
				}
			}
		};

		self.answer(response);
	}

	pub fn journal_runtime(&mut self, ctx: *mut raw_types::procs::ExecutionContext, message: &str, caught: bool) {
		let stack = self.journal_stack();
		let spawn = self.spawns.spawn_running(ctx);
		self.journal(
			JournalEvent::Runtime {
				message: message.to_owned(),
				caught,
				stack,
				spawn
			},
			None
		);
	}

	pub(super) fn stop_for(&self, client: Option<ClientId>) -> Option<Stop> {
		self.pause.stop_for(client)
	}

	pub(super) fn outer_paused(&self) -> bool {
		match &self.eval_inspection {
			EvalInspection::Inspecting { outer_pause } => outer_pause.paused.is_some(),
			_ => self.pause.paused.is_some()
		}
	}

	fn outer_stop_for(&self, client: Option<ClientId>) -> Option<Stop> {
		match &self.eval_inspection {
			EvalInspection::Inspecting { outer_pause } => outer_pause.stop_for(client),
			_ => self.pause.stop_for(client)
		}
	}

	pub(crate) fn inspect_eval_runtime(&mut self, byond: Byond, ctx: *mut raw_types::procs::ExecutionContext, error: &str) {
		struct SavedEvalState {
			ran: *mut raw_types::procs::ExecutionContext,
			errors: eval::EvalErrors
		}
		impl Drop for SavedEvalState {
			fn drop(&mut self) {
				Evaluation::runs(self.ran);
				Evaluation::restore_all_errors(std::mem::take(&mut self.errors));
			}
		}

		let _saved = SavedEvalState {
			ran: Evaluation::ran(),
			errors: Evaluation::take_all_errors()
		};
		if !matches!(self.eval_inspection, EvalInspection::Running { .. }) {
			return;
		}
		let EvalInspection::Running {
			owner,
			asking,
			token,
			arg_names
		} = std::mem::replace(&mut self.eval_inspection, EvalInspection::Abandoned)
		else {
			unreachable!();
		};
		if !self.sessions.clients.contains_key(&owner) {
			self.eval_inspection = EvalInspection::Finishing {
				owner,
				finish_asking: None,
				abandoned: true,
				deferred_ending: None
			};
			return;
		}
		let Some(stub_ctx) = eval::expr_stub_in_chain(byond, ctx) else {
			self.eval_inspection = EvalInspection::Running {
				owner,
				asking,
				token,
				arg_names
			};
			return;
		};
		let eval_stack = capture_eval_stack(byond, stub_ctx, &arg_names);
		if eval_stack.is_empty() {
			self.eval_inspection = EvalInspection::Running {
				owner,
				asking,
				token,
				arg_names
			};
			return;
		}

		let at = unsafe {
			let proc = if ctx == stub_ctx {
				ProcRef {
					path: EVALUATION_FRAME.to_owned(),
					override_id: 0
				}
			} else {
				crate::proc_by_id((*(*(*ctx).proc_instance())).proc)
					.as_ref()
					.map(unnamed::proc_ref)
					.unwrap_or(ProcRef {
						path: String::new(),
						override_id: 0
					})
			};
			InstructionRef {
				proc,
				offset_words: u32::from(*(*ctx).bytecode_offset())
			}
		};
		let stop = Stop {
			reason: BreakpointReason::Runtime {
				message: error.to_owned(),
				caught: false
			},
			thread: self.pause.thread_of(&eval_stack),
			at,
			paused_by: vec![]
		};
		let eval_state = State::for_evaluation(eval_stack, stub_ctx as usize);
		let outer_pause = std::mem::replace(&mut self.pause, Pausing {
			state: Some(eval_state),
			paused: Some((stop.clone(), vec![])),
			ending: None,
			stepper: None
		});
		self.eval_inspection = EvalInspection::Inspecting {
			outer_pause: Box::new(outer_pause)
		};

		let mut finish_asking = None;
		let abandoned;
		let mut deferred_ending = None;
		let delivered = self.answer_to(asking, Response::EvalPaused { token, stop });
		if !delivered || !self.sessions.clients.contains_key(&owner) {
			abandoned = true;
		} else {
			loop {
				if !self.sessions.clients.contains_key(&owner) {
					abandoned = true;
					break;
				}
				let Some(request) = self.recv_request(Wait::Owner(owner)) else {
					abandoned = true;
					break;
				};
				let requester = self.sessions.requester();
				let is_owner = requester == Some(owner);
				match inspection_action(&request, is_owner) {
					InspectionAction::Finish { token: req_token, abandon } => {
						if req_token == token {
							finish_asking = self.sessions.asking.take();
							abandoned = abandon;
							break;
						}
						self.answer(Response::EvalBusy {
							message: "stale evaluation stop token".to_owned()
						});
					}
					InspectionAction::Status => {
						let paused = if is_owner {
							self.stop_for(requester)
						} else {
							self.outer_stop_for(requester)
						};
						self.answer(Response::Status { paused });
					}
					InspectionAction::ReadOnly => match request {
						Request::Read { frame_id, expression } => self.handle_read_in(frame_id, &expression, false),
						Request::Complete { frame_id, base, prefix } => {
							let names = self.complete_in(frame_id, base.as_deref(), &prefix, false);
							self.answer(Response::Complete(names));
						}
						_ => unreachable!()
					},
					InspectionAction::DeferEnding => {
						if let Request::Eval { command, .. } = request {
							if let Some(ending_asking) = self.sessions.asking.take() {
								deferred_ending = Some(DeferredEnding {
									asking: ending_asking,
									command
								});
								abandoned = true;
								break;
							}
						}
					}
					InspectionAction::Allow => {
						self.handle_request(request);
					}
					InspectionAction::Busy(message) => {
						self.answer(Response::EvalBusy { message: message.to_owned() });
					}
				}
				self.sessions.request_over();
			}
			self.sessions.request_over();
		}

		if let EvalInspection::Inspecting { outer_pause } = std::mem::replace(&mut self.eval_inspection, EvalInspection::Finishing {
			owner,
			finish_asking,
			abandoned,
			deferred_ending
		}) {
			self.pause = *outer_pause;
		}
	}

	pub fn handle_breakpoint(&mut self, ctx: *mut raw_types::procs::ExecutionContext, reason: BreakpointReason) -> Option<ContinueKind> {
		if let BreakpointReason::Runtime { message, caught } = &reason {
			self.journal_runtime(ctx, message, *caught);
		}

		let wanted = match &reason {
			BreakpointReason::Runtime { message, caught } => self.sessions.clients.values().any(|client| {
				let filter = if *caught { &client.caught } else { &client.uncaught };
				filter.as_ref().is_some_and(|filter| filter.takes(message))
			}),
			_ => self.sessions.has_debuggers() || self.sessions.hold.is_some()
		};
		if self.pause.ending() {
			return None;
		}

		let proc = unsafe { (*(*(*ctx).proc_instance())).proc };
		let offset = unsafe { *(*ctx).bytecode_offset() };
		if !wanted {
			if matches!(reason, BreakpointReason::Breakpoint) && self.breakpoints.claims.contains_key(&(proc, offset)) {
				self.log_without_pausing((proc, offset));
			}
			return None;
		}

		self.pause.state = Some(State::new());
		let mut paused_by = vec![];
		match reason {
			BreakpointReason::Breakpoint => match self.breakpoint_hit((proc, offset)) {
				Some(by) => paused_by = by,
				None => {
					self.pause.state = None;
					return None;
				}
			},

			BreakpointReason::Step | BreakpointReason::Pause | BreakpointReason::Runtime { .. } | BreakpointReason::Data { .. }
				if crate::instruction_hooking::is_breakpoint(ctx) =>
			{
				self.breakpoint_hit((proc, offset));
			}

			_ => {}
		}

		let at = unsafe {
			let proc = crate::proc_by_id((*(*(*ctx).proc_instance())).proc);
			InstructionRef {
				proc: proc.as_ref().map(unnamed::proc_ref).unwrap_or(ProcRef {
					path: String::new(),
					override_id: 0
				}),
				offset_words: u32::from(*(*ctx).bytecode_offset())
			}
		};
		let stop = Stop {
			reason,
			thread: self.pause.thread_of(self.pause.state.as_ref().unwrap().active()),
			at,
			paused_by: vec![]
		};
		self.pause.paused = Some((stop, paused_by));
		let clients: Vec<ClientId> = self.sessions.clients.keys().copied().collect();
		for client in clients {
			if let Some(stop) = self.stop_for(Some(client)) {
				self.tell(client, Response::BreakpointHit(stop));
			}
		}

		let mut unattended: Option<Instant> = None;
		loop {
			let mut wait = if self.sessions.hold.is_some() {
				Wait::Forever
			} else {
				Wait::WhileClients
			};
			if wait == Wait::WhileClients && !self.sessions.has_debuggers() {
				break;
			}
			if let (Wait::Forever, Some(max)) = (wait, self.sessions.hold_max) {
				if self.sessions.has_debuggers() {
					wait = Wait::Until(None);
				} else {
					wait = Wait::Until(Some(*unattended.get_or_insert_with(Instant::now) + max));
				}
			}
			let request = match self.recv_request(wait) {
				Some(request) => request,
				None => match wait {
					Wait::Until(Some(until)) if Instant::now() >= until => {
						self.let_hold_go();
						return Some(ContinueKind::Continue);
					}
					Wait::Until(_) => continue,
					_ => break
				}
			};

			if let Request::Continue { kind } = request {
				let position = |thread: u32| self.pause.stack_position(thread).unwrap_or(0) as u32;
				let kind = match kind {
					ContinueKind::Continue => ContinueKind::Continue,
					ContinueKind::StepOver { stack_id } => ContinueKind::StepOver {
						stack_id: position(stack_id)
					},
					ContinueKind::StepInto { stack_id } => ContinueKind::StepInto {
						stack_id: position(stack_id)
					},
					ContinueKind::StepOut { stack_id } => ContinueKind::StepOut {
						stack_id: position(stack_id)
					},
					ContinueKind::StepOverInstruction { stack_id } => ContinueKind::StepOverInstruction {
						stack_id: position(stack_id)
					},
					ContinueKind::StepIntoInstruction { stack_id } => ContinueKind::StepIntoInstruction {
						stack_id: position(stack_id)
					}
				};
				self.answer(Response::Ack);
				self.broadcast(Response::Resumed, self.sessions.requester());
				self.pause.state = None;
				self.pause.paused = None;
				self.sessions.hold = None;
				self.sessions.hold_max = None;
				self.pause.stepper = if kind == ContinueKind::Continue {
					None
				} else {
					self.sessions.requester()
				};
				self.sessions.request_over();
				return Some(kind);
			}

			if let Request::Eval { frame_id, command, ending } = request {
				self.handle_eval_request(frame_id, &command, ending);
				self.sessions.request_over();
				if self.pause.ending() {
					self.broadcast(Response::Resumed, None);
					self.pause.state = None;
					self.pause.paused = None;
					self.sessions.hold = None;
					self.sessions.hold_max = None;
					self.pause.stepper = None;
					return Some(ContinueKind::Continue);
				}
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				} else {
					break;
				}
				continue;
			}
			if let Request::EvalInteractive { frame_id, command, filter } = request {
				self.handle_eval_interactive(frame_id, &command, filter);
				self.sessions.request_over();
				if self.pause.ending() {
					self.broadcast(Response::Resumed, None);
					self.pause.state = None;
					self.pause.paused = None;
					self.sessions.hold = None;
					self.sessions.hold_max = None;
					self.pause.stepper = None;
					return Some(ContinueKind::Continue);
				}
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				} else {
					break;
				}
				continue;
			}
			if let Request::Render { frame_id, expression, depth } = request {
				self.handle_render(frame_id, &expression, depth);
				self.sessions.request_over();
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				} else {
					break;
				}
				continue;
			}
			if let Request::EvalOn { object, expression, depth } = request {
				self.handle_eval_on(&object, &expression, depth);
				self.sessions.request_over();
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				} else {
					break;
				}
				continue;
			}

			let runs_dm = matches!(
				request,
				Request::HotReload(_) | Request::Skin(_) | Request::Script(_) | Request::Reconnect | Request::Spawn { .. }
			);
			self.handle_request(request);
			self.sessions.request_over();
			if runs_dm {
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				}
			}
		}

		self.broadcast(Response::Resumed, None);
		self.pause.state = None;
		self.pause.paused = None;
		Some(ContinueKind::Continue)
	}

	pub(super) fn let_hold_go(&mut self) {
		let seconds = self.sessions.hold_max.map_or(0.0, |max| max.as_secs_f64());
		eprintln!("Debug Server: resumed after {}s without a debugger", seconds);
		self.sessions.hold = None;
		self.sessions.hold_max = None;
		self.pause.state = None;
		self.pause.paused = None;
		self.journal(JournalEvent::HoldEnded { seconds }, None);
		self.broadcast(Response::Resumed, None);
	}

	pub fn step_ended(&mut self) {
		let Some(id) = self.pause.stepper.take() else {
			return;
		};
		if let Some(client) = self.sessions.clients.get_mut(&id) {
			if !Sessions::deliver(client, &Response::StepEnded) {
				self.remove_client(id);
			}
		}
	}

	pub const fn world_carries_on(&mut self) {
		self.pause.ending = None;
	}
}

fn stacks_to_read(helpers: &[bool], wanted: usize) -> usize {
	if wanted == 0 {
		return 0;
	}
	let mut shown = 0;
	helpers
		.iter()
		.position(|&helper| {
			shown += usize::from(!helper);
			shown == wanted
		})
		.map_or(helpers.len(), |last| last + 1)
}

fn capture_eval_stack(byond: Byond, stub_ctx: *mut raw_types::procs::ExecutionContext, arg_names: &[String]) -> Vec<debug::StackFrame> {
	let mut stack = debug::CallStacks::active(byond);
	let Some(stub_at) = stack.iter().position(|frame| frame.context == stub_ctx) else {
		return vec![];
	};
	stack.truncate(stub_at + 1);
	if let Some(stub) = stack.last_mut() {
		let raw_args = std::mem::take(&mut stub.args);
		for (i, (_, value)) in raw_args.into_iter().enumerate() {
			match arg_names.get(i).map(String::as_str) {
				Some(eval::GLOBALS) => {}
				Some(".") => stub.dot = value,
				Some("src") => stub.src = value,
				Some("usr") => stub.usr = value,
				Some(name) => stub.args.push((byond.string_ref(name).ok(), value)),
				None => stub.args.push((None, value))
			}
		}
	}
	stack
}

pub(super) const OTHER_CLIENT_EVAL_BUSY: &str = "another client is inspecting an evaluation runtime error";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum InspectionAction {
	Allow,
	Finish { token: u64, abandon: bool },
	Status,
	ReadOnly,
	DeferEnding,
	Busy(&'static str)
}

pub(super) fn inspection_action(request: &Request, is_owner: bool) -> InspectionAction {
	match request {
		Request::Disconnect => unreachable!(),
		Request::FinishEval { token, abandon } => {
			if is_owner {
				InspectionAction::Finish {
					token: *token,
					abandon: *abandon
				}
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::Status => InspectionAction::Status,
		Request::Eval {
			frame_id: None,
			command,
			ending: true
		} if command == "world.Del()" || command == "world.Reboot()" => InspectionAction::DeferEnding,
		Request::Read { .. } | Request::Complete { .. } => {
			if is_owner {
				InspectionAction::ReadOnly
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::Stacks { .. }
		| Request::StackFrames { .. }
		| Request::Scopes { .. }
		| Request::Variables { .. }
		| Request::RenderVariables { .. } => {
			if is_owner {
				InspectionAction::Allow
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::CatchRuntimes { .. }
		| Request::JournalAdd(_)
		| Request::Defines(_)
		| Request::SourceGlobals(_)
		| Request::BuiltStatics(_)
		| Request::StdDef
		| Request::ByondVersion
		| Request::WorldInfo
		| Request::Uptime
		| Request::Files
		| Request::LinesWithCode { .. }
		| Request::Locate { .. }
		| Request::Offset { .. }
		| Request::Disassemble { .. }
		| Request::ProcInfo { .. }
		| Request::Breakpoints
		| Request::Journal { .. }
		| Request::Watcher
		| Request::HoldMax { .. }
		| Request::Reloader { .. }
		| Request::Configured => InspectionAction::Allow,
		Request::Continue { kind } => {
			if !is_owner {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			} else if *kind == ContinueKind::Continue {
				InspectionAction::Busy("use FinishEval to resume from an evaluation runtime stop")
			} else {
				InspectionAction::Busy(
					"stepping is not supported while inspecting an evaluation runtime error. Continue or abandon the evaluation instead"
				)
			}
		}
		Request::Eval { .. } | Request::EvalInteractive { .. } | Request::Render { .. } | Request::EvalOn { .. } | Request::Spawn { .. } => {
			if is_owner {
				InspectionAction::Busy(
					"cannot evaluate expressions while inspecting an evaluation runtime error. Continue or abandon the evaluation first"
				)
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::SetVariable { .. } => {
			if is_owner {
				InspectionAction::Busy("cannot modify variables while inspecting an evaluation runtime error")
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::HotReload(_) | Request::Skin(_) | Request::Script(_) | Request::Reconnect => {
			if is_owner {
				InspectionAction::Busy("cannot reload while inspecting an evaluation runtime error")
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::WatchInfo { .. } | Request::WatchSet { .. } | Request::WatchUnset { .. } | Request::WatchTrigger { .. } => {
			if is_owner {
				InspectionAction::Busy("cannot change data breakpoints while inspecting an evaluation runtime error")
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::BreakpointSet { .. } | Request::BreakpointUnset { .. } | Request::BreakpointTrigger { .. } => {
			if is_owner {
				InspectionAction::Busy("cannot change breakpoints while inspecting an evaluation runtime error")
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
		Request::Pause | Request::HoldPause | Request::Profile(_) | Request::Coverage | Request::GuestKey { .. } => {
			if is_owner {
				InspectionAction::Busy("cannot run this request while inspecting an evaluation runtime error")
			} else {
				InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::{
		inspection_action, stacks_to_read, ContinueKind, InspectionAction, Request, RuntimeFilter, State, Variables, VariablesRef, EVAL_FRAMES,
		EVAL_VARS_BASE, OTHER_CLIENT_EVAL_BUSY, SLEEPING_FRAMES
	};

	#[test]
	fn evaluation_frames_and_variables_use_disjoint_ranges() {
		let ordinary = State::new();
		let evaluation = State::for_evaluation(vec![], 1);

		assert_eq!(ordinary.active_frame_id(0), Some(0));
		assert_eq!(ordinary.active_frame_depth(0), Some(0));
		assert_eq!(ordinary.active_frame_depth(EVAL_FRAMES), None);
		assert_eq!(ordinary.active_frame_depth(SLEEPING_FRAMES), None);

		assert_eq!(evaluation.active_frame_id(0), Some(EVAL_FRAMES));
		assert_eq!(evaluation.active_frame_id(2), Some(EVAL_FRAMES + 2));
		assert_eq!(evaluation.active_frame_depth(EVAL_FRAMES + 2), Some(2));
		assert_eq!(evaluation.active_frame_depth(0), None);
		assert_eq!(evaluation.active_frame_depth(SLEEPING_FRAMES), None);

		let outer_ref = ordinary.get_ref(Variables::Builtins);
		let eval_ref = evaluation.get_ref(Variables::Builtins);
		assert_eq!(outer_ref, VariablesRef(1));
		assert_eq!(eval_ref, VariablesRef(EVAL_VARS_BASE + 1));
		assert!(ordinary.get_variables(outer_ref.clone()).is_some());
		assert!(ordinary.get_variables(eval_ref.clone()).is_none());
		assert!(evaluation.get_variables(eval_ref).is_some());
		assert!(evaluation.get_variables(outer_ref).is_none());
		assert!(ordinary.get_variables(VariablesRef(0)).is_none());
		assert!(evaluation.get_variables(VariablesRef(0)).is_none());
	}

	#[test]
	fn reads_past_helper_stacks_to_the_stacks_wanted() {
		assert_eq!(stacks_to_read(&[], 3), 0);
		assert_eq!(stacks_to_read(&[false, false, false, false], 2), 2);
		assert_eq!(stacks_to_read(&[true, true, false, true, false, false], 2), 5);
		assert_eq!(stacks_to_read(&[true, false, true, true], 5), 4);
		assert_eq!(stacks_to_read(&[true, false], 0), 0);
		assert_eq!(stacks_to_read(&[false, true], 0), 0);
	}

	#[test]
	fn inspection_request_policy_separates_owner_reads_from_mutations_and_other_clients() {
		assert_eq!(
			inspection_action(&Request::FinishEval { token: 7, abandon: false }, true),
			InspectionAction::Finish { token: 7, abandon: false }
		);
		assert_eq!(
			inspection_action(&Request::FinishEval { token: 7, abandon: true }, false),
			InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
		);
		assert_eq!(inspection_action(&Request::Status, true), InspectionAction::Status);
		assert_eq!(inspection_action(&Request::Status, false), InspectionAction::Status);
		assert_eq!(inspection_action(&Request::Stacks { sleeping: None }, true), InspectionAction::Allow);
		assert_eq!(
			inspection_action(&Request::Stacks { sleeping: None }, false),
			InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
		);
		assert_eq!(
			inspection_action(
				&Request::Read {
					frame_id: Some(0),
					expression: "x".to_owned()
				},
				true
			),
			InspectionAction::ReadOnly
		);
		assert_eq!(
			inspection_action(
				&Request::Eval {
					frame_id: None,
					command: "world.Del()".to_owned(),
					ending: true
				},
				false
			),
			InspectionAction::DeferEnding
		);
		assert_eq!(
			inspection_action(
				&Request::Eval {
					frame_id: None,
					command: "world.Reboot()".to_owned(),
					ending: true
				},
				false
			),
			InspectionAction::DeferEnding
		);
		assert_eq!(
			inspection_action(
				&Request::Eval {
					frame_id: None,
					command: "1 + 1".to_owned(),
					ending: true
				},
				false
			),
			InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
		);
		assert_eq!(
			inspection_action(
				&Request::Eval {
					frame_id: Some(0),
					command: "world.Reboot()".to_owned(),
					ending: true
				},
				false
			),
			InspectionAction::Busy(OTHER_CLIENT_EVAL_BUSY)
		);
		assert!(matches!(
			inspection_action(
				&Request::EvalInteractive {
					frame_id: None,
					command: "1".to_owned(),
					filter: RuntimeFilter::default()
				},
				true
			),
			InspectionAction::Busy(_)
		));
		assert!(matches!(
			inspection_action(&Request::Continue { kind: ContinueKind::StepOver { stack_id: 0 } }, true),
			InspectionAction::Busy(message) if message.contains("Continue or abandon")
		));
		assert!(matches!(
			inspection_action(
				&Request::SetVariable {
					vars: VariablesRef(1),
					name: "x".to_owned(),
					value: "2".to_owned()
				},
				true
			),
			InspectionAction::Busy(_)
		));
		assert_eq!(inspection_action(&Request::Files, false), InspectionAction::Allow);
	}
}

use super::*;

pub(super) const GLOBALS: &str = "global vars";

const EVAL_CODE_KEPT: usize = 256;

#[derive(PartialEq, Eq, Hash)]
pub(super) struct EvalCodeKey {
	generation: u32,
	command: String,
	names: Vec<String>,
	src_type: Option<String>,
	proc: Option<u32>
}

pub(crate) struct Evaluation {
	pub(super) eval_code: HashMap<EvalCodeKey, Result<(Assembled, Vec<String>, Vec<String>), CodeError>>
}

#[derive(Default)]
pub(super) struct EvalErrors {
	error: Option<String>,
	callee_errors: Vec<String>,
	callee_more: usize
}

struct InteractivePolicy {
	filter: RuntimeFilter,
	armed: bool
}

static EVAL_RAN: AtomicPtr<raw_types::procs::ExecutionContext> = AtomicPtr::new(std::ptr::null_mut());

static EVAL_ERRORS: Mutex<EvalErrors> = Mutex::new(EvalErrors {
	error: None,
	callee_errors: Vec::new(),
	callee_more: 0
});

static INTERACTIVE_POLICY: Mutex<Option<InteractivePolicy>> = Mutex::new(None);

#[shutdown(world)]
fn clear_interactive_policy_on_shutdown(_: Byond) {
	Evaluation::clear_interactive_policy();
}

struct InteractivePolicyGuard;

impl InteractivePolicyGuard {
	fn install(filter: RuntimeFilter) -> Self {
		*INTERACTIVE_POLICY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(InteractivePolicy { filter, armed: true });
		Self
	}
}

impl Drop for InteractivePolicyGuard {
	fn drop(&mut self) {
		Evaluation::clear_interactive_policy();
	}
}

pub(crate) struct ExprReturn(List);

impl ExprReturn {
	pub(crate) fn of(value: &Value) -> Option<Self> {
		value.as_list().ok().map(Self)
	}

	pub(crate) fn result(&self) -> Value {
		crate::entry(&self.0, 1u32).unwrap_or(crate::byond().null())
	}

	pub(crate) fn params(&self) -> impl Iterator<Item = Value> + '_ {
		(2..=self.0.len()).map(|i| crate::entry(&self.0, i).unwrap_or(crate::byond().null()))
	}
}

pub(crate) type StubCall = Result<Result<Value, Error>, String>;

pub(crate) enum StubRun {
	Returned(ExprReturn),
	StillRunning { background: Option<bool> },
	Runtime(Error),
	WorldEnded
}

#[derive(Clone)]
pub(super) struct CodeError {
	text: String,
	unknown: Option<String>,
	assembly: bool
}

impl CodeError {
	pub(super) fn compiled(error: dmasm::compiler::CompileError) -> Self {
		use dmasm::compiler::CompileError;
		let mut innermost = &error;
		while let CompileError::AtLine(_, inner) = innermost {
			innermost = inner;
		}
		let unknown = match innermost {
			CompileError::UndefinedVar(name) => Some(name.clone()),
			_ => None
		};
		CodeError {
			text: error.to_string(),
			unknown,
			assembly: false
		}
	}

	pub(super) fn assembled(error: dmasm::assembler::AssembleError) -> Self {
		use dmasm::assembler::AssembleError;
		let unknown = match &error {
			AssembleError::ProcNotFound(path) => Some(path.rsplit('/').next().unwrap_or(path).to_owned()),
			_ => None
		};
		CodeError {
			text: Evaluation::assemble_error(error),
			unknown,
			assembly: true
		}
	}

	pub(super) fn into_message(self) -> String {
		match self.unknown {
			Some(name) => Evaluation::unknown_name(self.text, &name),
			None => self.text
		}
	}
}

pub(super) fn with_expr_scope<R>(
	proc: Option<&Proc>,
	has_src_var: &dyn Fn(&str) -> bool,
	has_src_proc: &dyn Fn(&str) -> bool,
	work: impl FnOnce(&dmasm::compiler::ExprScope<'_>) -> R
) -> R {
	let static_local = |name: &str| match proc.map(|proc| hot_reload::frame_static(proc, name)) {
		Some(Ok(Some(id))) => Some(dmasm::compiler::ExprGlobal::Id(id)),
		Some(Err(hot_reload::Unresolved::Ambiguous(slots))) => Some(dmasm::compiler::ExprGlobal::Ambiguous { slots }),
		Some(Err(hot_reload::Unresolved::NotFound)) => Some(dmasm::compiler::ExprGlobal::NotFound),
		None | Some(Ok(None)) => None
	};
	let global = |name: &str| match hot_reload::evaluated_global(name) {
		Ok(id) => id.map(dmasm::compiler::ExprGlobal::Id),
		Err(slots) => Some(dmasm::compiler::ExprGlobal::Ambiguous { slots })
	};
	let scope = dmasm::compiler::ExprScope {
		static_local: &static_local,
		has_src_var,
		has_src_proc,
		global: &global,
		globals: GLOBALS,
		proc_ref: &crate::assemble_env::type_proc,
		proc_path: &crate::assemble_env::proc_path
	};
	work(&scope)
}

pub(super) struct InteractiveEval {
	pub(super) owner: ClientId,
	pub(super) asking: Asking,
	pub(super) token: u64,
	pub(super) filter: RuntimeFilter
}

pub(super) struct EvalRequest<'a> {
	pub(super) frame: Option<u32>,
	pub(super) command: &'a str,
	pub(super) src: Option<Value>,
	pub(super) given: Vec<(String, Value)>,
	pub(super) mode: EvalMode,
	pub(super) interactive: Option<InteractiveEval>
}

pub(super) enum EvalMode {
	Run,
	Queue(u64)
}

impl<'a> EvalRequest<'a> {
	pub(super) const fn new(frame: Option<u32>, command: &'a str) -> Self {
		Self {
			frame,
			command,
			src: None,
			given: vec![],
			mode: EvalMode::Run,
			interactive: None
		}
	}
}

pub(super) struct EvalOutcome {
	pub(super) value: Result<Value, String>,
	pub(super) still_running: bool,
	pub(super) notes: EvalNotes,
	pub(super) unknown: Option<String>
}

impl EvalOutcome {
	pub(super) fn failed(message: String) -> Self {
		Self {
			value: Err(message),
			still_running: false,
			notes: EvalNotes::default(),
			unknown: None
		}
	}
}

#[derive(Default)]
pub(super) struct EvalNotes {
	pub(super) warnings: Vec<String>,
	pub(super) callee_errors: Vec<String>,
	pub(super) callee_more: usize
}

impl Evaluation {
	pub(super) fn new() -> Self {
		Self { eval_code: HashMap::new() }
	}

	pub(crate) fn runs(ctx: *mut raw_types::procs::ExecutionContext) {
		EVAL_RAN.store(ctx, Ordering::Relaxed);
	}

	pub(super) fn ran() -> *mut raw_types::procs::ExecutionContext {
		EVAL_RAN.load(Ordering::Relaxed)
	}

	fn errors() -> std::sync::MutexGuard<'static, EvalErrors> {
		EVAL_ERRORS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
	}

	pub(super) fn begin() {
		Self::runs(std::ptr::null_mut());
		*Self::errors() = EvalErrors::default();
	}

	pub(super) fn forget_error() {
		Self::errors().error = None;
	}

	pub(super) fn take_error() -> Option<String> {
		Self::errors().error.take()
	}

	pub(super) fn take_all_errors() -> EvalErrors {
		std::mem::take(&mut *Self::errors())
	}

	pub(super) fn restore_all_errors(errors: EvalErrors) {
		*Self::errors() = errors;
	}

	pub(super) fn clear_interactive_policy() {
		*INTERACTIVE_POLICY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
	}

	pub(crate) fn take_interactive_stop(byond: Byond, message: &str, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		if ctx.is_null() || expr_stub_in_chain(byond, ctx).is_none() {
			return false;
		}
		let mut slot = INTERACTIVE_POLICY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
		let Some(policy) = slot.as_mut() else {
			return false;
		};
		if !policy.armed || !policy.filter.takes(message) {
			return false;
		}
		policy.armed = false;
		true
	}

	pub(crate) fn runtime(byond: Byond, message: &str, ctx: *mut raw_types::procs::ExecutionContext) {
		let in_callee = Self::called_by_expression(byond, ctx);
		if in_callee && Self::errors().callee_errors.len() >= MAX_CALLEE_ERRORS {
			Self::errors().callee_more += 1;
			return;
		}
		let error = Self::error_with_stack(byond, message, ctx);
		let mut errors = Self::errors();
		match in_callee {
			true => errors.callee_errors.push(error),
			false => errors.error = Some(error)
		}
	}

	pub(super) fn called_by_expression(byond: Byond, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		if ctx.is_null() || is_expression_frame(byond, ctx) {
			return false;
		}
		let mut at = unsafe { *(*ctx).next_context() };
		while !at.is_null() {
			if is_expression_frame(byond, at) {
				return true;
			}
			at = unsafe { *(*at).next_context() };
		}
		false
	}

	pub(super) fn error_with_stack(byond: Byond, message: &str, ctx: *mut raw_types::procs::ExecutionContext) -> String {
		let mut error = message.to_owned();
		let mut frames = vec![];
		let mut at = ctx;
		while !at.is_null() && !is_expression_frame(byond, at) {
			frames.push(Self::context_place(at));
			at = unsafe { *(*at).next_context() };
		}
		if !at.is_null() {
			for (i, place) in frames.iter().enumerate() {
				error += &format!("\n  {} {}", if i == 0 { "in" } else { "called by" }, place);
			}
			if !frames.is_empty() {
				error += "\n  called by the expression";
			}
		}
		error
	}

	pub(super) fn context_place(ctx: *mut raw_types::procs::ExecutionContext) -> String {
		let proc = crate::proc_by_id(unsafe { (**(*ctx).proc_instance()).proc });
		let mut place = match &proc {
			Some(proc) => unnamed::proc_name(proc),
			None => "(unknown proc)".to_owned()
		};
		let line = unsafe { (*ctx).filename().is_valid().then(|| *(*ctx).line()) };
		match (proc.as_ref().and_then(code_index::file_of), line) {
			(Some(file), Some(line)) => place += &format!("  {}:{}", file, line),
			(None, Some(line)) => place += &format!("  line {}", line),
			_ => {}
		}
		place
	}

	pub(super) fn callee_notes() -> EvalNotes {
		let mut errors = Self::errors();
		EvalNotes {
			warnings: vec![],
			callee_errors: std::mem::take(&mut errors.callee_errors),
			callee_more: std::mem::take(&mut errors.callee_more)
		}
	}

	pub(super) fn unknown_name(error: String, name: &str) -> String {
		if crate::macros::given() {
			return error;
		}
		format!("{error}. If {name} is a #define macro, it is available only after auxtools has read the project source")
	}

	pub(super) fn assemble_error(error: dmasm::assembler::AssembleError) -> String {
		use dmasm::assembler::AssembleError;
		let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
		match error {
			AssembleError::ProcNotFound(path) => format!("proc not found: {}", path),
			AssembleError::VariableNameNotFound(name) => format!("variable not found: {}", text(&name)),
			AssembleError::StringNotFound(string) => format!("string not found: {}", text(&string)),
			AssembleError::TypeNotFound(path) => format!("type not found: {}", path),
			AssembleError::ResourceNotFound(path) => format!("file not found: '{}'", path),
			other => format!("{:?}", other)
		}
	}

	pub(super) fn compile_eval(
		command: &str,
		arg_names: &[&str],
		scope: &dmasm::compiler::ExprScope
	) -> Result<(Vec<dmasm::Node>, Vec<String>, Vec<String>), CodeError> {
		let byond = crate::world_byond();
		if dmasm::compiler::is_body(command) {
			let body = dmasm::compiler::compile_body_in(command, arg_names, Some(scope), byond).map_err(CodeError::compiled)?;
			return Ok((body.nodes, body.locals, texts(&body.warnings)));
		}
		match dmasm::compiler::compile_expr_warned(command, arg_names, Some(scope), byond) {
			Ok((expr, warnings)) => Ok((expr, vec![], texts(&warnings))),
			Err(_) if command.trim().contains(['\n', ';']) => {
				let error = dmasm::compiler::compile_body_in(command, arg_names, Some(scope), byond).err();
				Err(error.map_or_else(
					|| CodeError {
						text: "invalid expression or proc body".to_owned(),
						unknown: None,
						assembly: false
					},
					CodeError::compiled
				))
			}
			Err(e) => Err(CodeError::compiled(e))
		}
	}

	pub(crate) fn call_with_locals(proc: &Proc, locals: &[String], args: &[&Value]) -> Result<Result<Value, Error>, String> {
		use auxtools::internals::runtime_tables::{self, ProcEntryWords};
		let world = crate::WorldWatch::start();
		let none = match locals.is_empty() {
			true => None,
			false => {
				let none = unsafe { runtime_tables::proc_entry(proc.id()) }
					.ok_or("could not read proc entry for /proc/auxtools_expr_stub")?
					.0[ProcEntryWords::LOCALS];
				let table = hot_reload::locals_table(locals, none)?;
				unsafe { runtime_tables::set_proc_entry_word(proc.id(), ProcEntryWords::LOCALS, table) };
				Some(none)
			}
		};
		let tries = Self::hide_tries();
		let result = proc.call(args);
		if !world.ended() {
			Self::show_tries(tries);
			if let Some(none) = none {
				unsafe { runtime_tables::set_proc_entry_word(proc.id(), ProcEntryWords::LOCALS, none) };
			}
		}
		Ok(result)
	}

	pub(crate) fn run_stub(
		proc: &Proc,
		code: Assembled,
		locals: &[String],
		args: &[&Value],
		through: impl FnOnce(&mut dyn FnMut() -> StubCall) -> StubCall
	) -> Result<StubRun, String> {
		let strings = code.install(proc)?;
		let asleep = Self::asleep_in(proc);
		let world = crate::WorldWatch::start();
		let result = through(&mut || Self::call_with_locals(proc, locals, args))?;
		if world.ended() {
			std::mem::forget(result);
			strings.forget();
			return Ok(StubRun::WorldEnded);
		}
		let runs_on: Vec<_> = Self::asleep_in(proc)
			.into_iter()
			.filter(|(frame, _)| !asleep.iter().any(|(before, _)| before == frame))
			.collect();
		let background = runs_on.first().map(|&(_, background)| background);
		let run = match result {
			Ok(value) => match ExprReturn::of(&value) {
				Some(returned) if runs_on.is_empty() || strings.outlives_run() => StubRun::Returned(returned),
				_ => StubRun::StillRunning { background }
			},
			Err(runtime) => StubRun::Runtime(runtime)
		};
		strings.after_run(runs_on.is_empty() && !matches!(run, StubRun::StillRunning { .. }));
		Ok(run)
	}

	fn asleep_in(proc: &Proc) -> Vec<(*mut raw_types::procs::ExecutionContext, bool)> {
		let stub_frame = |mut at: *mut raw_types::procs::ExecutionContext| {
			while !at.is_null() && unsafe { (**(*at).proc_instance()).proc } != proc.id() {
				at = unsafe { *(*at).next_context() };
			}
			let stub = (!at.is_null()).then_some(at)?;
			let mut background = false;
			while !at.is_null() {
				background |= unsafe { *(*at).background() } != 0;
				at = unsafe { *(*at).next_context() };
			}
			Some((stub, background))
		};
		debug::CallStacks::suspended_instances(crate::byond())
			.into_iter()
			.filter_map(|instance| stub_frame(unsafe { (*instance).context }))
			.collect()
	}

	pub(crate) fn hide_tries() -> Vec<(*mut raw_types::procs::ExecutionContext, u32)> {
		let mut hidden = vec![];
		let mut at = unsafe { *raw_types::funcs::CURRENT_EXECUTION_CONTEXT };
		while !at.is_null() {
			let handler = unsafe { *(*at).throw_handler() };
			if handler != 0 {
				hidden.push((at, handler));
				unsafe { *(*at).throw_handler_mut() = 0 };
			}
			at = unsafe { *(*at).next_context() };
		}
		hidden
	}

	pub(crate) fn show_tries(tries: Vec<(*mut raw_types::procs::ExecutionContext, u32)>) {
		for (ctx, handler) in tries {
			unsafe { *(*ctx).throw_handler_mut() = handler };
		}
	}

	pub(super) fn frame_is_live(ctx: *mut raw_types::procs::ExecutionContext) -> bool {
		let on = |mut at: *mut raw_types::procs::ExecutionContext| {
			while !at.is_null() {
				if at == ctx {
					return true;
				}
				at = unsafe { *(*at).next_context() };
			}
			false
		};
		on(unsafe { *raw_types::funcs::CURRENT_EXECUTION_CONTEXT })
			|| debug::CallStacks::suspended_instances(crate::byond())
				.into_iter()
				.any(|instance| on(unsafe { (*instance).context }))
	}
}

impl Server {
	pub(super) fn send_callee_errors(&mut self, notes: EvalNotes) {
		let Some(client) = self.sessions.requester() else {
			return;
		};
		self.send_callee_errors_to(client, notes);
	}

	pub(super) fn send_callee_errors_to(&mut self, client: ClientId, notes: EvalNotes) {
		let EvalNotes {
			warnings,
			callee_errors: errors,
			callee_more: more
		} = notes;
		let mut notes: Vec<String> = warnings.into_iter().map(|warning| format!("warning: {}", warning)).collect();
		notes.extend(
			errors
				.into_iter()
				.map(|error| format!("the evaluation continued after a runtime error in a called proc: {}", error))
		);
		if more > 0 {
			notes.push(format!("and {} more runtime errors in called procs", more));
		}
		for message in notes {
			self.tell(client, Response::Notification { message });
		}
	}

	pub(super) fn handle_command(&mut self, frame_id: Option<u32>, command: &str) -> String {
		match console::parse(command) {
			Ok(console::Command::Disassemble { proc: Some(proc), id }) => self.codes.handle_disassemble(proc, id),
			Ok(console::Command::Disassemble { proc: None, .. }) => match frame_id {
				Some(frame_id) => match self.pause.get_stack_frame(frame_id) {
					Some(frame) => {
						let proc = unnamed::proc_ref(&frame.proc);
						self.codes.handle_disassemble(&proc.path, proc.override_id)
					}
					None => "Could not find the stack frame.".to_owned()
				},
				None => "No stack frame selected".to_owned()
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::Skin) => match self.evaluating(crate::skin::state) {
				Ok(None) => "no skin".to_owned(),
				Ok(Some((resource, text))) => format!("resource {}\n{}", resource, text),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::Script) => self.evaluating(crate::client_script::state).unwrap_or_else(|e| format!("Failed: {}", e)),
			#[cfg(feature = "test-commands")]
			Ok(console::Command::FailReload(at)) => {
				hot_reload::fail_next(at);
				format!("the next reload fails at {:?}", at)
			}
			#[cfg(feature = "test-commands")]
			Ok(console::Command::StringReferences(text)) => match hot_reload::string_references(text) {
				Ok(count) => count.to_string(),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::LocalsReferences(proc)) => match hot_reload::locals_references(proc) {
				Ok((id, count, references)) => format!("table {}: {} slots, {} references", id, count, references),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::DeclaredReferences(path)) => match hot_reload::declared_references(path) {
				Ok((id, references)) => format!("table {}: {} references", id, references),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::ProcEntry(proc)) => hot_reload::proc_entry_words(proc).unwrap_or_else(|e| format!("Failed: {}", e)),
			#[cfg(feature = "test-commands")]
			Ok(console::Command::BoundsBlock(path)) => match hot_reload::bounds_block_words(path) {
				Ok([w0, w1, w2, w3, w4]) => format!("{:08x} {:08x} {:08x} {:08x} {:08x}", w0, w1, w2, w3, w4),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::InList { proc, param }) => match self.evaluating(|| hot_reload::in_list_values(proc, param)) {
				Ok(values) => values.join(","),
				Err(e) => format!("Failed: {}", e)
			},
			#[cfg(feature = "test-commands")]
			Ok(console::Command::NextSpawn(number)) => {
				spawn::number_next(number);
				format!("the next spawn is number {}", number)
			}
			Ok(console::Command::Help(text)) => text.to_owned(),
			Err(error) => error
		}
	}

	pub(super) fn frame_place(&self, frame_id: Option<u32>) -> (Option<String>, Option<u32>) {
		let frame = frame_id.and_then(|frame_id| Some((self.pause.get_stack_frame(frame_id)?, self.pause.frame_asleep(frame_id))));
		frame.map_or((None, None), |(frame, asleep)| {
			if self.pause.is_eval_stub(frame) {
				(None, None)
			} else {
				self.codes.frame_place(frame, asleep)
			}
		})
	}

	pub(super) fn eval_expr(&mut self, request: EvalRequest) -> EvalOutcome {
		let mut outcome = self.run_eval_expr(request);
		if let Some(name) = outcome.unknown.take() {
			outcome.value = outcome.value.map_err(|error| Evaluation::unknown_name(error, &name));
		}
		outcome
	}

	fn run_eval_expr(&mut self, request: EvalRequest) -> EvalOutcome {
		auxtools::internals::instruction_hook::hear_all();
		Evaluation::begin();
		let mut outcome = EvalOutcome {
			value: Ok(crate::byond().null()),
			still_running: false,
			notes: EvalNotes::default(),
			unknown: None
		};

		let result = self.compile_and_run_expr(request, &mut outcome);
		self.refresh_watches();

		if self.eval_inspection.is_abandoned() {
			let _ = Evaluation::callee_notes();
			let _ = Evaluation::take_error();
			outcome.value = result;
			return outcome;
		}

		let EvalNotes {
			callee_errors, callee_more, ..
		} = Evaluation::callee_notes();
		outcome.notes.callee_errors = callee_errors;
		outcome.notes.callee_more = callee_more;

		outcome.value = match Evaluation::take_error() {
			Some(error) => {
				outcome.unknown = None;
				Err(format!("runtime error: {}", error))
			}
			None => result
		};
		outcome
	}

	pub(super) fn compile_and_run_expr(&mut self, request: EvalRequest, outcome: &mut EvalOutcome) -> Result<Value, String> {
		enum ArgType {
			Dot,
			Usr,
			Src,
			Arg(u32),
			Local(u32),
			Given
		}

		let EvalRequest {
			frame: frame_id,
			command,
			src: given_src,
			given,
			mode,
			interactive
		} = request;

		let (file, line) = self.frame_place(frame_id);
		let command = &*crate::macros::expand(command, crate::macros::Place { file: file.as_deref(), line })?;

		let globals = unsafe { Value::new(ValueTag::GlobalVars, ValueData { id: 0 }) };
		let mut src = None;
		let mut proc = None;

		let (ctx, instance, mut args) = match frame_id {
			None => {
				let mut args = vec![];
				if let Some(object) = given_src {
					src = Some(object.clone());
					args.push(("src".to_owned(), object, ArgType::Given));
				}
				(std::ptr::null_mut(), std::ptr::null_mut(), args)
			}

			Some(frame_id) => {
				let asleep = self.pause.frame_asleep(frame_id);
				let Some(frame) = self.pause.get_stack_frame(frame_id) else {
					return Err(format!("frame {} does not exist", frame_id));
				};

				let frame_args = crate::byond().new_list().map_err(|e| e.to_string())?;
				for (_, value) in &frame.args {
					frame_args.append(value).map_err(|e| e.to_string())?;
				}
				if frame.src != crate::byond().null() {
					src = Some(frame.src.clone());
				}
				proc = Some(frame.proc.clone());

				let mut args = vec![
					("args".to_owned(), Value::from(frame_args), ArgType::Given),
					(".".to_owned(), frame.dot.clone(), ArgType::Dot),
					("usr".to_owned(), frame.usr.clone(), ArgType::Usr),
					("src".to_owned(), frame.src.clone(), ArgType::Src),
				];

				for (idx, arg) in frame.args.iter().enumerate() {
					if let Some(name) = &arg.0 {
						args.push((name.into(), arg.1.clone(), ArgType::Arg(idx as u32)));
					}
				}

				for (idx, (local, name)) in frame.locals.iter().zip(values::visible_locals(frame, asleep)).enumerate() {
					if let Some(name) = name {
						args.push((name, local.1.clone(), ArgType::Local(idx as u32)));
					}
				}

				(frame.context, frame.instance, args)
			}
		};

		args.push((GLOBALS.to_owned(), globals, ArgType::Given));
		for (name, value) in given.into_iter().rev() {
			args.insert(0, (name, value, ArgType::Given));
		}
		let arg_names: Vec<&str> = args.iter().map(|(name, ..)| name.as_str()).collect();
		let arg_values: Vec<&Value> = args.iter().map(|(_, value, _)| value).collect();

		let has_var = |object: &Value, name: &str| crate::byond().string_ref(name).is_ok_and(|name| object.get(name).is_ok());
		let has_src_var = |name: &str| src.as_ref().is_some_and(|src| has_var(src, name));
		let has_src_proc = |name: &str| src.as_ref().is_some_and(|src| crate::assemble_env::AssembleEnv::has_proc(src, name));
		let key = EvalCodeKey {
			generation: hot_reload::code_generation(),
			command: command.to_owned(),
			names: arg_names.iter().map(|name| (*name).to_owned()).collect(),
			src_type: src.as_ref().and_then(values::kind),
			proc: proc.as_ref().map(|proc| proc.id().index())
		};
		let compiled = match self.eval.eval_code.get(&key) {
			Some(compiled) => compiled.clone(),
			None => {
				let compiled = with_expr_scope(proc.as_ref(), &has_src_var, &has_src_proc, |scope| {
					Evaluation::compile_eval(command, &arg_names, scope).and_then(|(code, locals, warnings)| {
						let assembly = crate::assemble_env::assemble(&code).map_err(CodeError::assembled)?;
						Ok((assembly, locals, warnings))
					})
				});
				if !compiled.as_ref().is_err_and(|error| error.assembly) {
					if self.eval.eval_code.len() >= EVAL_CODE_KEPT {
						self.eval.eval_code.clear();
					}
					self.eval.eval_code.insert(key, compiled.clone());
				}
				compiled
			}
		};
		let (assembly, locals, warnings) = compiled.map_err(|error| {
			outcome.unknown = error.unknown;
			error.text
		})?;
		outcome.notes.warnings = warnings;
		if let EvalMode::Queue(number) = mode {
			self.spawns.queued.push_back(Spawn {
				number,
				code: assembly,
				locals,
				args: arg_values.into_iter().cloned().collect()
			});
			if let Some(inbox) = self.spawns.spawn_inbox.as_ref().and_then(|inbox| List::from_value(inbox).ok()) {
				if let Err(e) = inbox.append(number as f32) {
					self.spawns.queued.pop_back();
					return Err(format!("could not queue spawned code: {}", e));
				}
			}
			return Ok(crate::byond().null());
		}
		let proc = crate::byond()
			.proc("/proc/auxtools_expr_stub")
			.ok_or("this world has no /proc/auxtools_expr_stub for evaluating expressions")?;

		let interactive_guard = interactive.map(|interactive| {
			self.eval_inspection = EvalInspection::Running {
				owner: interactive.owner,
				asking: interactive.asking,
				token: interactive.token,
				arg_names: arg_names.iter().map(|name| (*name).to_owned()).collect()
			};
			InteractivePolicyGuard::install(interactive.filter)
		});

		#[cfg(feature = "test-commands")]
		if interactive_guard.is_some() && command == "\"__auxtools_interactive_panic__\"" {
			panic!("asked for with interactive panic");
		}

		let run = Evaluation::run_stub(&proc, assembly, &locals, &arg_values, |call| self.lend(call))?;
		drop(interactive_guard);
		match run {
			StubRun::WorldEnded => {
				std::mem::forget(args);
				std::panic::resume_unwind(Box::new(crate::WorldEnded));
			}
			_ if self.eval_inspection.is_abandoned() => Err("evaluation canceled".to_owned()),
			StubRun::Returned(returned) => {
				if frame_id.is_some() && !Evaluation::frame_is_live(ctx) {
					return Err("evaluation ended the selected frame".to_owned());
				}

				for (value, (.., slot)) in returned.params().zip(&args) {
					unsafe {
						match slot {
							ArgType::Dot => {
								let dot = (*ctx).dot_mut();
								let _ = Value::from_raw_owned(*dot);
								*dot = value.raw();
							}
							ArgType::Usr => {
								let _ = Value::from_raw_owned((*instance).usr);
								(*instance).usr = value.raw();
							}
							ArgType::Src => {
								let _ = Value::from_raw_owned((*instance).src);
								(*instance).src = value.raw();
							}
							ArgType::Arg(idx) => {
								let args = (*instance).args();
								let arg = args.add(*idx as usize);
								let _ = Value::from_raw_owned(*arg);
								(*arg) = value.raw();
							}
							ArgType::Local(idx) => {
								let locals = *(*ctx).locals();
								let local = locals.add(*idx as usize);
								let _ = Value::from_raw_owned(*local);
								(*local) = value.raw();
							}
							ArgType::Given => continue
						}
					}

					std::mem::forget(value);
				}

				Ok(returned.result())
			}
			StubRun::Runtime(error) => Err(format!("runtime error: {}", error.message())),
			StubRun::StillRunning { background } => {
				outcome.still_running = true;
				let background = background.unwrap_or_else(|| !Evaluation::ran().is_null() && unsafe { *(*Evaluation::ran()).background() } != 0);
				if background {
					Err(
						"evaluation aborted: BYOND moved the code to the background. The code is still running. Use `auxtools eval --spawn --wait` \
						 to wait for a result"
							.to_owned()
					)
				} else {
					Err(
						"evaluation aborted: the code slept. The code is still running. Use `auxtools eval --spawn --wait` to wait for a result"
							.to_owned()
					)
				}
			}
		}
	}

	pub(super) fn handle_eval_request(&mut self, frame_id: Option<u32>, command: &str, ending: bool) {
		if ending {
			self.pause.ending = Some(Instant::now());
		}
		let still_running = self.handle_eval(frame_id, command);
		if ending && !still_running {
			self.pause.ending = None;
		}
	}

	fn eval_response(
		&self,
		value: Result<Value, String>,
		still_running: bool,
		reached: Option<String>,
		frame_id: Option<u32>
	) -> Result<EvalResponse, EvalError> {
		value
			.map(|result| EvalResponse {
				value: values::stringify(&result),
				variables: self.pause.value_to_variables_ref(&result, reached, frame_id),
				kind: values::kind(&result),
				entries: values::entries(&result)
			})
			.map_err(|message| EvalError { message, still_running })
	}

	pub(super) fn handle_eval(&mut self, frame_id: Option<u32>, command: &str) -> bool {
		#[cfg(feature = "test-commands")]
		if command == "#panic" {
			panic!("asked for with #panic");
		}
		if let Some(command) = command.strip_prefix('#') {
			let response = self.handle_command(frame_id, command);
			self.answer(Response::Eval(Ok(EvalResponse {
				value: response,
				variables: None,
				kind: None,
				entries: None
			})));
			return false;
		}

		let reached = (!dmasm::compiler::is_body(command)).then(|| format!("({})", command));
		let EvalOutcome {
			value, still_running, notes, ..
		} = self.eval_expr(EvalRequest::new(frame_id, command));
		let response = self.eval_response(value, still_running, reached, frame_id);
		let still_running = matches!(&response, Err(error) if error.still_running);
		self.send_callee_errors(notes);
		self.answer(Response::Eval(response));
		still_running
	}

	pub(super) fn handle_eval_interactive(&mut self, frame_id: Option<u32>, command: &str, filter: RuntimeFilter) {
		if self.waiting_to_start || self.pause.ending() || command.starts_with('#') {
			self.handle_eval(frame_id, command);
			return;
		}
		let Some(asking) = self.sessions.asking else {
			self.handle_eval(frame_id, command);
			return;
		};
		self.next_eval_token = self.next_eval_token.wrapping_add(1).max(1);
		let token = self.next_eval_token;
		let reached = (!dmasm::compiler::is_body(command)).then(|| format!("({})", command));
		let mut guard = InteractiveEvalGuard::new(self);
		let EvalOutcome {
			value, still_running, notes, ..
		} = guard.server().eval_expr(EvalRequest {
			interactive: Some(InteractiveEval {
				owner: asking.client,
				asking,
				token,
				filter
			}),
			..EvalRequest::new(frame_id, command)
		});
		match guard.take_state() {
			EvalInspection::Idle => {
				let response = self.eval_response(value, still_running, reached, frame_id);
				self.send_callee_errors(notes);
				self.answer(Response::Eval(response));
			}
			EvalInspection::Running { asking, .. } => {
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				}
				self.sessions.asking = Some(asking);
				let response = self.eval_response(value, still_running, reached, frame_id);
				self.send_callee_errors(notes);
				self.answer(Response::Eval(response));
			}
			EvalInspection::Finishing {
				owner,
				finish_asking,
				abandoned,
				deferred_ending
			} => {
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				}
				if let Some(finish_asking) = finish_asking {
					let response = if abandoned {
						Err(EvalError {
							message: "evaluation canceled".to_owned(),
							still_running: false
						})
					} else {
						self.send_callee_errors_to(owner, notes);
						self.eval_response(value, still_running, reached, frame_id)
					};
					let outer = self.stop_for(Some(owner));
					let _ = self.answer_to(finish_asking, Response::EvalFinished { result: response, outer });
				}
				if let Some(DeferredEnding { asking, command }) = deferred_ending {
					self.sessions.asking = Some(asking);
					self.handle_eval_request(None, &command, true);
					self.sessions.request_over();
					if finish_asking.is_none() {
						let outer = (!self.pause.ending()).then(|| self.stop_for(Some(owner))).flatten();
						self.send_event_to(owner, Response::EvalFinished {
							result: Err(EvalError {
								message: "evaluation canceled".to_owned(),
								still_running: false
							}),
							outer
						});
					}
				}
			}
			EvalInspection::Inspecting { outer_pause, .. } => {
				self.pause = *outer_pause;
			}
			EvalInspection::Abandoned => {}
		}
	}

	pub(super) fn handle_eval_on(&mut self, object: &str, expression: &str, depth: Option<u32>) {
		let EvalOutcome {
			value, still_running, notes, ..
		} = match self.object_of(object) {
			Ok(object) => self.eval_expr(EvalRequest {
				src: Some(object),
				..EvalRequest::new(None, expression)
			}),
			Err(error) => EvalOutcome::failed(error)
		};
		let response = match depth {
			Some(depth) => Response::Render(value.map(|value| render::render(&value, depth))),
			None => Response::Eval(
				value
					.map(|result| EvalResponse {
						value: values::stringify(&result),
						variables: self.pause.value_to_variables_ref(&result, None, None),
						kind: values::kind(&result),
						entries: values::entries(&result)
					})
					.map_err(|message| EvalError { message, still_running })
			)
		};
		self.send_callee_errors(notes);
		self.answer(response);
	}

	pub(super) fn object_of(&mut self, reference: &str) -> Result<Value, String> {
		let text = reference.trim();
		let inner = text.strip_prefix('[').and_then(|text| text.strip_suffix(']')).unwrap_or(text);
		let id = inner
			.strip_prefix("0x")
			.or_else(|| inner.strip_prefix("0X"))
			.and_then(|hex| u32::from_str_radix(hex, 16).ok())
			.ok_or_else(|| format!("invalid object reference {}: expected a ref() value such as [0x2000001]", reference))?;
		let reference = format!("[0x{:x}]", id);
		let found = self.eval_expr(EvalRequest::new(None, &format!("locate(\"\\{}\")", reference))).value?;
		if found == crate::byond().null() {
			return Err(format!("object not found: {}", reference));
		}
		Ok(found)
	}

	pub(super) fn evaluating<T>(&mut self, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
		auxtools::internals::instruction_hook::hear_all();
		Evaluation::forget_error();
		let world = crate::WorldWatch::start();
		let done = work();
		world.stop_if_ended();
		done
	}

	fn lend<R>(&mut self, work: impl FnOnce() -> R) -> R {
		crate::lend(self, work)
	}
}

const MAX_CALLEE_ERRORS: usize = 5;

pub(crate) fn is_expression_frame(byond: Byond, ctx: *mut raw_types::procs::ExecutionContext) -> bool {
	let id = unsafe { (**(*ctx).proc_instance()).proc };
	["/proc/auxtools_expr_stub", "/proc/auxtools_spawn_stub"]
		.into_iter()
		.any(|path| byond.proc(path).is_some_and(|stub| stub.id() == id))
}

pub(super) fn expr_stub_in_chain(byond: Byond, mut ctx: *mut raw_types::procs::ExecutionContext) -> Option<*mut raw_types::procs::ExecutionContext> {
	let stub = byond.proc("/proc/auxtools_expr_stub")?;
	while !ctx.is_null() {
		if unsafe { (**(*ctx).proc_instance()).proc } == stub.id() {
			return Some(ctx);
		}
		ctx = unsafe { *(*ctx).next_context() };
	}
	None
}

struct InteractiveEvalGuard<'a>(&'a mut Server);

impl<'a> InteractiveEvalGuard<'a> {
	const fn new(server: &'a mut Server) -> Self {
		Self(server)
	}

	const fn server(&mut self) -> &mut Server {
		self.0
	}

	const fn take_state(self) -> EvalInspection {
		let state = std::mem::replace(&mut self.0.eval_inspection, EvalInspection::Idle);
		std::mem::forget(self);
		state
	}
}

impl Drop for InteractiveEvalGuard<'_> {
	fn drop(&mut self) {
		self.0.eval_inspection = EvalInspection::Idle;
	}
}

fn texts(diagnostics: &[dmasm::diagnostic::Diagnostic]) -> Vec<String> {
	diagnostics.iter().map(ToString::to_string).collect()
}

#[cfg(test)]
mod tests {
	use std::panic::{catch_unwind, AssertUnwindSafe};

	use super::InteractiveEvalGuard;
	use crate::server::{pause::EvalInspection, sessions::Asking, Server, TEST_SERVER_LOCK};

	fn running_state() -> EvalInspection {
		EvalInspection::Running {
			owner: 1,
			asking: Asking { client: 1, id: Some(1) },
			token: 1,
			arg_names: vec![]
		}
	}

	#[test]
	fn interactive_eval_guard_extracts_and_clears_state_on_unwind() {
		let _lock = TEST_SERVER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
		let mut server = Server::listen().unwrap();

		let extracted = {
			let mut guard = InteractiveEvalGuard::new(&mut server);
			guard.server().eval_inspection = running_state();
			guard.take_state()
		};
		assert!(matches!(extracted, EvalInspection::Running { token: 1, .. }));
		assert!(matches!(server.eval_inspection, EvalInspection::Idle));

		let panicked = catch_unwind(AssertUnwindSafe(|| {
			let mut guard = InteractiveEvalGuard::new(&mut server);
			guard.server().eval_inspection = running_state();
			panic!("direct interactive unwind");
		}));
		assert!(panicked.is_err());
		assert!(matches!(server.eval_inspection, EvalInspection::Idle));

		let extracted_abandoned = {
			let mut guard = InteractiveEvalGuard::new(&mut server);
			guard.server().eval_inspection = EvalInspection::Abandoned;
			assert!(guard.server().eval_inspection.is_abandoned());
			guard.take_state()
		};
		assert!(matches!(extracted_abandoned, EvalInspection::Abandoned));
		assert!(matches!(server.eval_inspection, EvalInspection::Idle));

		let panicked_abandoned = catch_unwind(AssertUnwindSafe(|| {
			let mut guard = InteractiveEvalGuard::new(&mut server);
			guard.server().eval_inspection = EvalInspection::Abandoned;
			assert!(guard.server().eval_inspection.is_abandoned());
			panic!("unwind after abandonment");
		}));
		assert!(panicked_abandoned.is_err());
		assert!(matches!(server.eval_inspection, EvalInspection::Idle));
	}
}

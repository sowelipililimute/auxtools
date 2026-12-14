use std::{
	collections::{BTreeMap, HashMap, HashSet},
	io::BufReader,
	path::{Path, PathBuf},
	sync::{
		atomic::{AtomicBool, Ordering},
		mpsc, Arc, Mutex
	},
	time::{Duration, Instant}
};

use auxtools_cli::{
	byond::{self, Server},
	client::{
		ops::{Asks, Ending, Operations, Trigger, Unplaced},
		when_listening
	},
	game::{Game, Launch},
	local::{self, Stream}
};
use auxtools_protocol::{
	self as aux, ContinueKind, InstructionRef, ProcRef, Request as AuxRequest, Response as AuxResponse, GLOBAL_INIT, HELPER_FILE
};
use dap_types::*;
use dmasm::diagnostic::{Diagnostic, Id};
use serde::Deserialize;
use serde_json::Value;

use crate::{
	code,
	dap::{self, Output},
	debuggee::{Debuggee, LastError, SetBreakpoint, SetBreakpoints, INSTRUCTION_BREAKPOINTS},
	stddef::Stddef
};

mod data;
pub(crate) mod files;
mod join;
mod journal;
mod lifecycle;
mod profile;
mod script;
mod skin;
mod status;

pub use journal::reload_by_another;
pub use lifecycle::{default_args, Ask, CommandLine};

const RUNTIMES: &str = "runtimes";
const CAUGHT: &str = "caught";
const EVAL_RUNTIMES: &str = "evalRuntimes";
const STDDEF_REFERENCE: i64 = 1;

pub const NO_LINES: &str = "the world has no line numbers because it was compiled without debug information. Add #define DEBUG to the .dme and \
                            rebuild, or set a breakpoint on a proc";
const NO_CODE: &str = "no executable code at or after this line";
const REMOVED_BY_RELOAD: &str = "a hot reload removed the code at this address";
const FUNCTION_BREAKPOINTS: &str = "<functions>";
const STARTING: &str = "starting";
const READING: &str = "reading";
const RESTARTING: &str = "restarting";
const RELOADING: &str = "reloading";
const UNAVAILABLE: &str = "debugger initialization failed";

pub enum Input {
	Message(String),
	Asked(Ask),
	StdinClosed,
	Connected {
		generation: u64,
		stream: Stream
	},
	ConnectionClosed {
		generation: u64,
		reason: String
	},
	ShuttingDown {
		generation: u64
	},
	Unavailable {
		generation: u64,
		reason: String
	},
	Code {
		worker: u64,
		event: code::Event
	},
	RebootOverdue {
		generation: u64
	},
	RebootDeclined {
		generation: u64
	},
	CodeChanged {
		generation: u64
	},
	WatchEnded {
		generation: u64,
		id: u32,
		reason: String
	},
	Stopped {
		generation: u64,
		stop: aux::Stop,
		number: u64
	},
	Resumed {
		generation: u64,
		number: u64
	},
	EvalFinished {
		generation: u64,
		result: Result<aux::EvalResponse, aux::EvalError>,
		outer: Option<aux::Stop>,
		number: u64
	},
	Logged {
		message: String,
		file: Option<String>,
		line: Option<u32>
	},
	WorldOutput(Vec<String>),
	GameExited(Option<i32>),
	ProcessGone,
	ExitOverdue {
		process: u32
	},
	TerminateOverdue {
		process: u32
	},
	Quit
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct LaunchArguments {
	#[serde(default)]
	no_debug: bool,
	dme: Option<PathBuf>,
	dmb: Option<PathBuf>,
	server: Option<Server>,
	byond_path: Option<PathBuf>,
	#[serde(default)]
	defines: Vec<String>,
	#[serde(default)]
	build_flags: Vec<String>,
	#[serde(default = "yes")]
	hot_reload: bool,
	port: Option<u16>,
	args: Option<Vec<String>>,
	#[serde(default)]
	env: HashMap<String, String>,
	debug_library: Option<PathBuf>,
	sleeping_threads: Option<u32>,
	#[serde(skip)]
	coverage: bool
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachArguments {
	process_id: Value,
	dme: Option<PathBuf>,
	#[serde(default)]
	defines: Vec<String>,
	#[serde(default)]
	hot_reload: bool,
	sleeping_threads: Option<u32>
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ClientAbilities {
	#[serde(default)]
	supports_progress_reporting: bool,
	#[serde(default)]
	supports_invalidated_event: bool
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompletionsArguments {
	frame_id: Option<i64>,
	text: String,
	line: Option<i64>,
	column: i64
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BreakpointLocationsArguments {
	source: Source,
	line: i64,
	end_line: Option<i64>
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetVariableArguments {
	variables_reference: i64,
	name: String,
	value: String,
	format: Option<ValueFormat>
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetExpressionArguments {
	expression: String,
	value: String,
	frame_id: Option<i64>,
	format: Option<ValueFormat>
}

#[derive(Deserialize)]
struct UnsavedArguments {
	path: String,
	unsaved: bool
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExceptionBreakpointsArguments {
	#[serde(default)]
	filters: Vec<String>,
	#[serde(default)]
	filter_options: Vec<ExceptionFilterOption>
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExceptionFilterOption {
	filter_id: String,
	condition: Option<String>
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CancelArguments {
	request_id: Option<i64>,
	#[allow(dead_code)]
	progress_id: Option<String>
}

struct PendingEvaluation {
	generation: u64,
	seq: i64,
	token: u64,
	hex: bool
}

enum KeepResult {
	Kept(SetBreakpoint),
	Gone,
	Refused(String),
	Busy(SetBreakpoint, String)
}

enum ClaimResult {
	Claimed(SetBreakpoint),
	Nowhere,
	Refused(String),
	Busy(String)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StepArguments {
	thread_id: i64,
	granularity: Option<String>
}

impl StepArguments {
	fn by_instruction(&self) -> bool {
		self.granularity.as_deref() == Some("instruction")
	}
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq, Eq)]
#[serde(transparent)]
struct WordOffset(i64);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisassembleRequestArguments {
	memory_reference: String,
	offset: Option<WordOffset>,
	instruction_offset: Option<i64>,
	instruction_count: i64
}

#[derive(Deserialize)]
struct InstructionBreakpointsArguments {
	breakpoints: Vec<InstructionBreakpoint>
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct InstructionBreakpoint {
	instruction_reference: String,
	offset: Option<WordOffset>,
	condition: Option<String>,
	hit_condition: Option<String>
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct InstructionShown {
	id: i64,
	verified: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	message: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	line: Option<u32>,
	instruction_reference: String
}

impl InstructionShown {
	const fn unverified(id: i64, instruction_reference: String, message: String) -> Self {
		Self {
			id,
			verified: false,
			message: Some(message),
			line: None,
			instruction_reference
		}
	}
}

#[derive(serde::Serialize)]
struct InstructionBreakpointEvent {
	reason: &'static str,
	breakpoint: InstructionShown
}

impl Event for InstructionBreakpointEvent {
	const EVENT: &'static str = "breakpoint";
}

const WAITING_FOR_SOURCE: &str = "waiting for project source to load";

const fn yes() -> bool {
	true
}

type Handled = Result<Value, String>;

struct CodeSettings {
	dme: Option<PathBuf>,
	defines: Vec<String>,
	hot_reload: bool
}

struct PassiveProject {
	dme: PathBuf,
	dmb: PathBuf,
	defines: Vec<String>,
	byond: (u32, u32),
	dmb_modified: Option<std::time::SystemTime>
}

pub struct Adapter {
	out: Arc<Output>,
	inputs: mpsc::Sender<Input>,
	leaving: Arc<AtomicBool>,

	debugging: bool,
	wanted_defines: Option<Vec<String>>,
	joined: join::Joined,
	reload_status: status::ReloadStatus,

	code_settings: Option<CodeSettings>,
	code: Option<mpsc::Sender<code::Command>>,
	code_worker: u64,
	passive_project: Option<PassiveProject>,
	passive_globals: Option<aux::SourceGlobals>,
	macros_pending: bool,
	pending_configuration_done: Option<i64>,
	hot_reload: bool,
	code_read: bool,
	watching: bool,
	stddef: Option<Stddef>,
	macros: Option<Vec<aux::Macro>>,

	debuggee: Option<Debuggee>,
	world: lifecycle::Lifecycle,
	last_error: Arc<Mutex<LastError>>,
	reload_started: Option<Instant>,

	breakpoints: BTreeMap<String, Vec<(i64, SourceBreakpoint)>>,
	client: ClientAbilities,
	progress: Vec<&'static str>,
	files: Arc<Mutex<files::WorldFiles>>,
	waiting_output: Vec<String>,
	breakpoint_texts: HashMap<String, Option<Vec<String>>>,
	unsaved: HashSet<String>,
	world_texts: HashMap<String, Option<Vec<String>>>,
	texts_read_while_rebooting: Option<code::Texts>,
	built_code_files: code::Texts,
	world_as_of: Option<std::time::SystemTime>,
	deferred: HashSet<String>,
	waiting: HashSet<String>,
	reload_seen: Option<std::time::SystemTime>,
	reloaded_resources: Vec<aux::ReloadedResource>,
	said_changed: HashSet<String>,
	next_breakpoint_id: i64,
	function_breakpoints: Vec<FunctionBreakpoint>,
	instruction_breakpoints: Vec<(i64, InstructionBreakpoint)>,
	removed_by_reload: HashSet<i64>,
	refused_breakpoint_places: HashMap<i64, InstructionRef>,
	relocated: HashSet<String>,
	claims: u32,
	function_breakpoint_ids: Vec<i64>,
	told: HashMap<i64, (bool, Option<i64>, Option<String>)>,
	uncaught: Option<aux::RuntimeFilter>,
	caught: Option<aux::RuntimeFilter>,
	eval_runtimes: Option<aux::RuntimeFilter>,
	pending_evaluation: Option<PendingEvaluation>,
	deferred_code_events: Vec<code::Event>,
	set: SetBreakpoints,
	sleeping_threads: u32,
	said_more_sleep: bool,
	data: data::DataBreakpoints,
	profiling: profile::Profiling
}

pub fn run() {
	let (inputs, receiver) = mpsc::channel();
	let leaving = Arc::new(AtomicBool::new(false));

	let stdin_inputs = inputs.clone();
	let stdin_leaving = leaving.clone();
	std::thread::spawn(move || {
		let mut stdin = BufReader::new(std::io::stdin());
		while let Ok(Some(message)) = dap::read_message(&mut stdin) {
			if asks_to_leave(&message) {
				stdin_leaving.store(true, Ordering::Relaxed);
			}
			if stdin_inputs.send(Input::Message(message)).is_err() {
				return;
			}
		}
		stdin_leaving.store(true, Ordering::Relaxed);
		let _ = stdin_inputs.send(Input::StdinClosed);
	});

	serve(Output::new(), inputs, &receiver, leaving);
}

fn asks_to_leave(message: &str) -> bool {
	#[derive(Deserialize)]
	struct Asked {
		command: Option<String>
	}
	(message.contains("disconnect") || message.contains("terminate"))
		&& serde_json::from_str::<Asked>(message).is_ok_and(|asked| matches!(asked.command.as_deref(), Some("disconnect" | "terminate")))
}

pub fn serve(out: Output, inputs: mpsc::Sender<Input>, receiver: &mpsc::Receiver<Input>, leaving: Arc<AtomicBool>) {
	let mut adapter = Adapter {
		out: Arc::new(out),
		inputs,
		leaving,
		debugging: true,
		wanted_defines: None,
		joined: join::Joined::default(),
		reload_status: status::ReloadStatus::default(),
		code_settings: None,
		code: None,
		code_worker: 0,
		passive_project: None,
		passive_globals: None,
		macros_pending: false,
		pending_configuration_done: None,
		hot_reload: false,
		code_read: false,
		watching: false,
		stddef: None,
		macros: None,
		debuggee: None,
		world: lifecycle::Lifecycle::default(),
		last_error: Arc::new(Mutex::new(LastError::default())),
		reload_started: None,
		client: ClientAbilities::default(),
		progress: vec![],
		files: Arc::new(Mutex::new(files::WorldFiles::default())),
		waiting_output: vec![],
		breakpoints: BTreeMap::new(),
		breakpoint_texts: HashMap::new(),
		unsaved: HashSet::new(),
		deferred: HashSet::new(),
		waiting: HashSet::new(),
		reload_seen: None,
		reloaded_resources: vec![],
		world_texts: HashMap::new(),
		texts_read_while_rebooting: None,
		built_code_files: code::Texts::new(),
		world_as_of: None,
		said_changed: HashSet::new(),
		next_breakpoint_id: 1,
		function_breakpoints: vec![],
		instruction_breakpoints: vec![],
		removed_by_reload: HashSet::new(),
		refused_breakpoint_places: HashMap::new(),
		relocated: HashSet::new(),
		claims: 0,
		function_breakpoint_ids: vec![],
		told: HashMap::new(),
		uncaught: Some(aux::RuntimeFilter::default()),
		caught: None,
		eval_runtimes: None,
		pending_evaluation: None,
		deferred_code_events: vec![],
		set: SetBreakpoints::default(),
		sleeping_threads: aux::DEFAULT_SLEEPING_STACKS,
		said_more_sleep: false,
		data: data::DataBreakpoints::default(),
		profiling: profile::Profiling::default()
	};

	while let Ok(input) = receiver.recv() {
		if !adapter.handle(input) {
			break;
		}
	}

	if let Some(debuggee) = &mut adapter.debuggee {
		let _ = debuggee.send(&AuxRequest::Disconnect);
	}
	if let Some(game) = adapter.world.game.take() {
		game.kill();
	}
	adapter.joined.world_ended();
}

#[derive(Deserialize)]
struct BuildFlagsArguments {
	flags: Vec<String>
}

fn all_defines(args: &LaunchArguments) -> Vec<String> {
	let mut all = args.defines.clone();
	for flag in &args.build_flags {
		if !all.contains(flag) {
			all.push(flag.clone());
		}
	}
	all
}

fn arguments<T: for<'de> Deserialize<'de>>(arguments: Option<Value>) -> Result<T, String> {
	let arguments = arguments
		.filter(|arguments| !arguments.is_null())
		.unwrap_or_else(|| Value::Object(Default::default()));
	serde_json::from_value(arguments).map_err(|e| format!("invalid arguments: {}", e))
}

fn json(value: impl serde::Serialize) -> Handled {
	serde_json::to_value(value).map_err(|e| e.to_string())
}

impl Adapter {
	fn handle(&mut self, input: Input) -> bool {
		match input {
			Input::Message(message) => return self.message(&message),
			Input::Asked(ask) => return self.asked(ask),
			Input::StdinClosed | Input::Quit => return false,
			Input::Connected { generation, stream } => {
				if generation == self.world.generation && self.debuggee.is_none() {
					self.connected(stream);
				}
			}
			Input::ConnectionClosed { generation, reason } => self.connection_closed(generation, &reason),
			Input::ShuttingDown { generation } => {
				if self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
					self.world_shutting_down();
				}
			}
			Input::Unavailable { generation, reason } => self.debugger_unavailable(generation, &reason),
			Input::Code { worker, event } => {
				if worker == self.code_worker {
					self.code_event(event);
				}
			}
			Input::RebootOverdue { generation } => self.reboot_overdue(generation),
			Input::RebootDeclined { generation } => self.reboot_declined(generation),
			Input::WorldOutput(lines) => self.journal_output(lines),
			Input::Logged { message, file, line } => {
				let source = file.map(|file| self.file_source(&file));
				self.out.output_event(OutputEvent {
					output: message + "\n",
					category: Some("console".to_owned()),
					line: source.as_ref().and(line).map(i64::from),
					source,
					..Default::default()
				});
			}
			Input::Stopped { generation, stop, number } => {
				if let Some(debuggee) = self.debuggee.as_mut().filter(|d| d.generation == generation) {
					debuggee.stopped_at(stop, number);
				}
			}
			Input::Resumed { generation, number } => {
				if let Some(debuggee) = self.debuggee.as_mut().filter(|d| d.generation == generation) {
					debuggee.resumed(number);
				}
			}
			Input::EvalFinished {
				generation,
				result,
				outer,
				number
			} => self.unsolicited_eval_finished(generation, result, outer, number),
			Input::CodeChanged { generation } => {
				if self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
					self.follow_reloaded_breakpoints();
					self.reapply_breakpoints(None);
				}
			}
			Input::WatchEnded { generation, id, reason } => {
				if self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
					self.watch_ended(id, &reason);
				}
			}
			Input::GameExited(code) => self.game_exited(code),
			Input::ExitOverdue { process } => self.exit_overdue(process),
			Input::TerminateOverdue { process } => self.terminate_overdue(process),
			Input::ProcessGone => self.process_gone()
		}
		true
	}

	fn message(&mut self, message: &str) -> bool {
		let request: RequestMessage = match serde_json::from_str(message) {
			Ok(request) => request,
			Err(e) => {
				self.out.console(format!("Invalid DAP request: {}", e));
				return true;
			}
		};

		let command = request.command.as_str();
		let args = request.arguments;
		let result = match command {
			"initialize" => {
				self.client = arguments(args).unwrap_or_default();
				self.initialize()
			}
			"launch" => arguments(args).and_then(|args| self.launch(args)),
			"attach" => arguments(args).and_then(|args| self.attach(args)),
			"configurationDone" => {
				if self.macros_pending && (self.debugging || !self.hot_reload || self.has_pending_macro_breakpoints()) {
					self.pending_configuration_done = Some(request.protocol_message.seq);
					return true;
				}
				self.configuration_done()
			}
			"setBreakpoints" => arguments(args).and_then(|args| self.set_breakpoints(args)),
			"auxtoolsUnsaved" => arguments(args).and_then(|args| self.unsaved_changed(args)),
			"auxtoolsReconnect" => self.reconnect_clients(),
			"auxtoolsJoin" => arguments(args).and_then(|args| self.join(args)),
			"auxtoolsReboot" => self.reboot(),
			"auxtoolsProfile" => arguments(args).and_then(|args| self.profile(args)),
			"auxtoolsBuildFlags" => arguments(args).and_then(|args| self.build_flags_changed(args)),
			"restart" => arguments(args).and_then(|args| self.restart(args)),
			"setFunctionBreakpoints" => arguments(args).and_then(|args| self.set_function_breakpoints(args)),
			"setInstructionBreakpoints" => arguments(args).and_then(|args| self.set_instruction_breakpoints(args)),
			"setExceptionBreakpoints" => arguments(args).and_then(|args| self.set_exception_breakpoints(args)),
			"dataBreakpointInfo" => arguments(args).and_then(|args| self.data_breakpoint_info(args)),
			"setDataBreakpoints" => arguments(args).and_then(|args| self.set_data_breakpoints(args)),
			"threads" => self.threads(),
			"stackTrace" => arguments(args).and_then(|args| self.stack_trace(args)),
			"scopes" => arguments(args).and_then(|args| self.scopes(args)),
			"variables" => arguments(args).and_then(|args| self.variables(args)),
			"continue" => {
				if self.pending_evaluation.is_some() {
					self.continue_evaluation(request.protocol_message.seq);
					return true;
				}
				self.resume(ContinueKind::Continue).and_then(|()| {
					json(ContinueResponse {
						allThreadsContinued: Some(true)
					})
				})
			}
			"cancel" => match arguments::<CancelArguments>(args) {
				Ok(args) => {
					self.cancel_request(request.protocol_message.seq, args);
					return true;
				}
				Err(error) => Err(error)
			},
			"next" => arguments::<StepArguments>(args).and_then(|args| {
				let by_instruction = args.by_instruction();
				self.step(
					|stack_id| {
						if by_instruction {
							ContinueKind::StepOverInstruction { stack_id }
						} else {
							ContinueKind::StepOver { stack_id }
						}
					},
					args.thread_id
				)
			}),
			"stepIn" => arguments::<StepArguments>(args).and_then(|args| {
				let by_instruction = args.by_instruction();
				self.step(
					|stack_id| {
						if by_instruction {
							ContinueKind::StepIntoInstruction { stack_id }
						} else {
							ContinueKind::StepInto { stack_id }
						}
					},
					args.thread_id
				)
			}),
			"stepOut" => arguments::<StepOutArguments>(args).and_then(|args| self.step(|stack_id| ContinueKind::StepOut { stack_id }, args.threadId)),
			"pause" => self.pause(),
			"evaluate" => match arguments(args).and_then(|args| self.evaluate(request.protocol_message.seq, args)) {
				Ok(Some(body)) => Ok(body),
				Ok(None) => return true,
				Err(error) => Err(error)
			},
			"completions" => arguments(args).and_then(|args| self.completions(args)),
			"setVariable" => arguments(args).and_then(|args| self.set_variable(args)),
			"setExpression" => arguments(args).and_then(|args| self.set_expression(args)),
			"exceptionInfo" => self.exception_info(),
			"source" => arguments(args).and_then(|args| self.source(args)),
			"breakpointLocations" => arguments(args).and_then(|args| self.breakpoint_locations(args)),
			"loadedSources" => self.loaded_sources(),
			"terminate" => {
				self.cancel_pending_configuration();
				self.cancel_pending_evaluation("evaluation canceled: the world is stopping");
				self.terminate()
			}
			"disassemble" => arguments(args).and_then(|args| self.disassemble(args)),
			"disconnect" => {
				self.cancel_pending_configuration();
				self.cancel_pending_evaluation("evaluation canceled: debugger disconnected");
				let args: Option<DisconnectArguments> = arguments(args).ok();
				self.disconnect(args.and_then(|args| args.terminateDebuggee));
				self.out.response(request.protocol_message.seq, command, Ok(Value::Null));
				return false;
			}
			_ => Err(format!("unsupported request: {}", command))
		};

		self.out.response(request.protocol_message.seq, command, result);
		true
	}

	fn initialize(&mut self) -> Handled {
		let mut capabilities = json(Capabilities {
			supportsConfigurationDoneRequest: Some(true),
			supportsFunctionBreakpoints: Some(true),
			supportsConditionalBreakpoints: Some(true),
			supportsHitConditionalBreakpoints: Some(true),
			supportsLogPoints: Some(true),
			supportsValueFormattingOptions: Some(true),
			supportsEvaluateForHovers: Some(true),
			supportsSetVariable: Some(true),
			supportsSetExpression: Some(true),
			supportsExceptionInfoRequest: Some(true),
			supportTerminateDebuggee: Some(true),
			supportsTerminateRequest: Some(true),
			supportsRestartRequest: Some(true),
			supportsBreakpointLocationsRequest: Some(true),
			supportsDataBreakpoints: Some(true),
			supportsLoadedSourcesRequest: Some(true),
			supportsDisassembleRequest: Some(true),
			..Default::default()
		})?;
		capabilities["supportsInstructionBreakpoints"] = true.into();
		capabilities["supportsSteppingGranularity"] = true.into();
		capabilities["supportsCancelRequest"] = true.into();
		let condition = "Comma-separated message filters, e.g. \"bounds, null\". Prefix exclusions with !, e.g. \"!libdreamluau\".";
		capabilities["supportsExceptionFilterOptions"] = true.into();
		capabilities["supportsCompletionsRequest"] = true.into();
		capabilities["completionTriggerCharacters"] = serde_json::json!([".", ":"]);
		capabilities["exceptionBreakpointFilters"] = serde_json::json!([
			{
				"filter": RUNTIMES,
				"label": "Runtime errors",
				"description": "Pause on uncaught runtime errors and throws",
				"default": true,
				"supportsCondition": true,
				"conditionDescription": condition
			},
			{
				"filter": CAUGHT,
				"label": "Caught runtime errors",
				"description": "Also pause on runtime errors and throws inside try blocks",
				"default": false,
				"supportsCondition": true,
				"conditionDescription": condition
			},
			{
				"filter": EVAL_RUNTIMES,
				"label": "Evaluation runtime errors",
				"description": "Pause on uncaught runtime errors in Debug Console evaluations",
				"default": false,
				"supportsCondition": true,
				"conditionDescription": condition
			}
		]);
		Ok(capabilities)
	}

	fn progress_start(&mut self, id: &'static str, title: String) {
		if self.client.supports_progress_reporting && !self.progress.contains(&id) {
			self.progress.push(id);
			self.out.event(dap::ProgressStart {
				progressId: id.to_owned(),
				title
			});
		}
	}

	fn progress_end(&mut self, id: &'static str) {
		if let Some(at) = self.progress.iter().position(|shown| *shown == id) {
			self.progress.remove(at);
			self.out.event(dap::ProgressEnd { progressId: id.to_owned() });
		}
	}

	fn drop_code(&mut self) {
		self.code = None;
		self.passive_project = None;
		self.passive_globals = None;
		self.macros_pending = false;
		self.deferred_code_events.clear();
		self.code_worker += 1;
		self.progress_end(READING);
		self.progress_end(RELOADING);
		self.forget_refusals();
	}

	pub(super) fn start_passive_macros(&mut self, dme: PathBuf, dmb: PathBuf, defines: Vec<String>, byond: (u32, u32)) {
		let dmb_modified = std::fs::metadata(&dmb).and_then(|m| m.modified()).ok();
		let options = code::Options {
			dmb: dmb.clone(),
			dme: dme.clone(),
			defines: defines.iter().map(|define| code::parse_define(define)).collect(),
			hot_reload: false
		};
		self.passive_project = Some(PassiveProject {
			dme,
			dmb,
			defines,
			byond,
			dmb_modified
		});
		self.macros_pending = true;
		self.code_worker += 1;
		code::look_for_later_edits(options, byond, self.debugging, self.inputs.clone(), self.code_worker);
	}

	pub(super) fn refresh_passive_macros(&mut self, byond: (u32, u32)) -> bool {
		if self.code_settings.is_some() || self.code.is_some() {
			return false;
		}
		let Some(project) = &self.passive_project else {
			return false;
		};
		let dmb_modified = std::fs::metadata(&project.dmb).and_then(|m| m.modified()).ok();
		if dmb_modified == project.dmb_modified && byond == project.byond {
			return false;
		}
		let (dme, dmb) = (project.dme.clone(), project.dmb.clone());
		let defines = self.wanted_defines.clone().unwrap_or_else(|| project.defines.clone());
		self.macros = None;
		self.passive_globals = None;
		self.start_passive_macros(dme, dmb, defines, byond);
		true
	}

	fn has_expression(condition: Option<&str>, log: Option<&str>) -> bool {
		condition.is_some_and(|c| !c.trim().is_empty())
			|| log.is_some_and(|m| aux::LogPart::parse(m).iter().any(|part| matches!(part, aux::LogPart::Expr(_))))
	}

	fn expression_pending(&self, condition: Option<&str>, log: Option<&str>) -> bool {
		self.macros_pending && Self::has_expression(condition, log)
	}

	fn has_pending_macro_breakpoints(&self) -> bool {
		self.breakpoints
			.values()
			.flatten()
			.any(|(_, b)| Self::has_expression(b.condition.as_deref(), b.logMessage.as_deref()))
			|| self
				.function_breakpoints
				.iter()
				.any(|b| Self::has_expression(b.condition.as_deref(), None))
			|| self
				.instruction_breakpoints
				.iter()
				.any(|(_, b)| Self::has_expression(b.condition.as_deref(), None))
	}

	fn retry_macro_breakpoints(&mut self) {
		if !self.debugging || self.debuggee.is_none() {
			return;
		}
		let files: Vec<String> = self
			.breakpoints
			.iter()
			.filter(|(file, list)| {
				!self.deferred.contains(*file)
					&& list
						.iter()
						.any(|(_, b)| Self::has_expression(b.condition.as_deref(), b.logMessage.as_deref()))
			})
			.map(|(file, _)| file.clone())
			.collect();
		for file in files {
			let (breakpoints, _) = self.apply_breakpoints(&file);
			self.tell(breakpoints, false);
		}
		if self
			.function_breakpoints
			.iter()
			.any(|b| Self::has_expression(b.condition.as_deref(), None))
		{
			let (breakpoints, _) = self.apply_function_breakpoints();
			self.tell(breakpoints, false);
		}
		if self
			.instruction_breakpoints
			.iter()
			.any(|(_, b)| Self::has_expression(b.condition.as_deref(), None))
		{
			let (breakpoints, _) = self.apply_instruction_breakpoints();
			for breakpoint in breakpoints {
				self.out.event(InstructionBreakpointEvent {
					reason: "changed",
					breakpoint
				});
			}
		}
	}

	fn finish_macros_pending(&mut self) {
		if self.world.waiting_for_code {
			if self.code.is_none() {
				self.world.waiting_for_code = false;
				self.ready();
			}
		} else {
			self.retry_macro_breakpoints();
		}
		if let Some(seq) = self.pending_configuration_done.take() {
			let result = self.configuration_done();
			self.out.response(seq, "configurationDone", result);
		}
		self.say_ready();
	}

	fn cancel_pending_configuration(&mut self) {
		if let Some(seq) = self.pending_configuration_done.take() {
			self.out.response(seq, "configurationDone", Ok(Value::Null));
		}
	}

	fn start_code(&mut self, settings: CodeSettings, byond: (u32, u32)) {
		let dmb = match self.request(&AuxRequest::WorldInfo) {
			Ok(AuxResponse::WorldInfo { args, cwd, .. }) => local::world_dmb(&args, &cwd),
			_ => None
		};
		let dme = settings.dme.or_else(|| Some(dmb.as_ref()?.with_extension("dme")));
		*self.files.lock().unwrap() = files::WorldFiles::new(dme.as_ref().and_then(|dme| std::path::absolute(dme).ok()));
		self.hot_reload = settings.hot_reload;
		if !settings.hot_reload {
			self.code_read = true;
			self.passive_project = None;
			self.macros_pending = false;
			if let Some(dme) = dme.filter(|dme| dme.is_file()) {
				let dmb = dmb.filter(|dmb| dmb.exists()).unwrap_or_else(|| dme.with_extension("dmb"));
				let defines = self.wanted_defines.clone().unwrap_or(settings.defines);
				self.start_passive_macros(dme, dmb, defines, byond);
			}
			return;
		}
		let options = |dme: PathBuf| code::Options {
			dmb: dmb.filter(|dmb| dmb.exists()).unwrap_or_else(|| dme.with_extension("dmb")),
			dme,
			defines: settings.defines.iter().map(|define| code::parse_define(define)).collect(),
			hot_reload: settings.hot_reload
		};
		let Some(dme) = dme.filter(|dme| dme.is_file()) else {
			self.out.console("Hot reload disabled: project .dme not found");
			self.reload_state("off", Some("project .dme not found".to_owned()));
			self.code_read = true;
			self.macros_pending = false;
			return;
		};

		let options = options(dme);
		self.progress_start(READING, "Reading source for hot reload".to_owned());
		self.reload_state("reading", None);
		self.macros_pending = true;
		self.code_worker += 1;
		self.code = Some(code::start(options, self.out.clone(), self.inputs.clone(), self.code_worker));
		if let Some(defines) = self.wanted_defines.clone() {
			self.give_defines(defines);
		}
	}

	fn build_flags_changed(&mut self, args: BuildFlagsArguments) -> Handled {
		let Some(launched) = self.world.launched.as_mut() else {
			return Ok(Value::Null);
		};
		launched.build_flags = args.flags;
		let defines = all_defines(launched);
		self.wanted_defines = Some(defines.clone());
		self.give_defines(defines);
		Ok(Value::Null)
	}

	fn give_defines(&self, defines: Vec<String>) {
		if let Some(code) = &self.code {
			let _ = code.send(code::Command::Defines(defines.iter().map(|define| code::parse_define(define)).collect()));
		}
	}

	fn code_event(&mut self, event: code::Event) {
		if self.pending_evaluation.is_some() && matches!(event, code::Event::Reload { .. } | code::Event::Skin { .. } | code::Event::Script { .. }) {
			self.deferred_code_events.push(event);
			return;
		}
		if !matches!(event, code::Event::Reload { .. }) {
			self.progress_end(READING);
		}
		match event {
			code::Event::Changed(texts) => self.code_changed(texts.as_ref()),
			code::Event::Failed(e) => {
				self.out.console(format!("Hot reload disabled: could not parse source: {}", e));
				self.reload_state("off", Some(format!("could not parse source: {}", e)));
				self.code_read = true;
				self.code = None;
				self.macros_pending = false;
				self.finish_macros_pending();
				if self.world.waiting_for_code {
					self.world.waiting_for_code = false;
					self.ready();
				}
			}
			code::Event::Ready => {
				if self.world.waiting_for_code {
					self.world.waiting_for_code = false;
					if let Some(texts) = self.texts_read_while_rebooting.take() {
						self.reapply_breakpoints(Some(&texts));
					}
					self.ready();
				}
			}
			code::Event::Watching => {
				self.watching = true;
				self.reload_state("active", None);
				self.say_ready();
			}
			code::Event::Reloading => self.reloading(),
			code::Event::Looked => self.looked(),
			code::Event::Refusals(refusals) => self.outstanding(refusals),
			code::Event::Outdated(files) => self.outdated(files),
			code::Event::Reload {
				request,
				summary,
				notes,
				world,
				texts,
				macros
			} => {
				let applied = if self.debuggee.as_ref().is_some_and(|d| d.generation != world) {
					self.out
						.console(format!("Hot reload skipped because the world restarted: {}", summary.text(&[])));
					false
				} else {
					self.reload_seen = Some(std::time::SystemTime::now());
					self.reload(*request, &summary, notes, macros)
				};
				if let Some(texts) = texts.filter(|_| applied) {
					self.code_changed(Some(&texts));
				}
				if let Some(code) = &self.code {
					let _ = code.send(code::Command::Resources(std::mem::take(&mut self.reloaded_resources)));
					let _ = code.send(code::Command::Reloaded(applied));
				}
			}
			code::Event::NotReloaded {
				refused, warnings, built, ..
			} if !refused.is_empty() => {
				self.built_code_files.extend(built.into_iter().map(|file| (file, None)));
				self.refused(refused, texts(&warnings));
			}
			code::Event::NotReloaded {
				summary,
				errors,
				warnings,
				built,
				..
			} => {
				self.built_code_files.extend(built.into_iter().map(|file| (file, None)));
				self.reload_state("failed", Some(summary.clone()));
				self.journal_reload(false, summary, errors, texts(&warnings));
			}
			code::Event::NothingChanged {
				warnings,
				texts: read,
				macros
			} => {
				if let Some(read) = read {
					self.code_changed(Some(&read));
				}
				self.take_macros(macros);
				self.reload_state("reloaded", Some("no changes to the running code".to_owned()));
				self.journal_reload(true, "no runtime changes".to_owned(), vec![], texts(&warnings));
			}
			code::Event::Macros(macros) => {
				let was_pending = std::mem::replace(&mut self.macros_pending, false);
				self.take_macros(Some(macros));
				if was_pending {
					self.finish_macros_pending();
				}
			}
			code::Event::MacrosFailed => {
				if std::mem::replace(&mut self.macros_pending, false) {
					self.finish_macros_pending();
				}
			}
			code::Event::BuiltStatics(statics) => {
				if let Some(debuggee) = &mut self.debuggee {
					let _ = debuggee.send(&AuxRequest::BuiltStatics(statics));
				}
			}
			code::Event::SourceGlobals(globals) => {
				if self.code.is_none() {
					self.passive_globals = Some(globals.clone());
				}
				if let Some(debuggee) = &mut self.debuggee {
					let _ = debuggee.send(&AuxRequest::SourceGlobals(globals));
				}
			}
			code::Event::Skin {
				request,
				file,
				images,
				restored,
				world
			} => {
				let applied = self.debuggee.as_ref().is_some_and(|d| d.generation == world) && self.reload_skin(request, &file, &images, restored);
				match applied {
					true => self.reload_state("reloaded", Some(format!("skin {}", file.display()))),
					false => self.reload_state("failed", Some(format!("skin {}", file.display())))
				}
				if let Some(code) = &self.code {
					let _ = code.send(code::Command::Reloaded(applied));
				}
			}
			code::Event::Script { request, restored, world } => {
				let applied = self.debuggee.as_ref().is_some_and(|d| d.generation == world) && self.reload_script(request, restored);
				match applied {
					true => self.reload_state("reloaded", Some("client script".to_owned())),
					false => self.reload_state("failed", Some("client script".to_owned()))
				}
				if let Some(code) = &self.code {
					let _ = code.send(code::Command::Reloaded(applied));
				}
			}
		}
	}

	fn code_changed(&mut self, texts: Option<&code::Texts>) {
		match texts {
			Some(texts) => self.built_code_files.retain(|file, _| !texts.contains_key(file)),
			None => self.built_code_files.clear()
		}
		self.world_as_of = self.reload_seen.take().or_else(|| Some(std::time::SystemTime::now()));
		if self.code_read && self.debuggee.is_some() && self.debugging {
			match (self.world.waiting_for_code, texts) {
				(false, _) => self.reapply_breakpoints(texts),
				(true, Some(texts)) => self.texts_read_while_rebooting.get_or_insert_default().extend(texts.clone()),
				(true, None) => {}
			}
		}
		self.code_read = true;
	}

	fn take_macros(&mut self, macros: Option<Vec<aux::Macro>>) {
		if macros.is_some() {
			self.macros = macros;
			self.give_macros();
		}
	}

	fn give_macros(&mut self) {
		if let (Some(macros), Some(debuggee)) = (&self.macros, &mut self.debuggee) {
			let _ = debuggee.send(&AuxRequest::Defines(macros.clone()));
		}
	}

	pub(super) fn give_passive_globals(&mut self) {
		if self.code.is_none() {
			if let (Some(globals), Some(debuggee)) = (&self.passive_globals, &mut self.debuggee) {
				let _ = debuggee.send(&AuxRequest::SourceGlobals(globals.clone()));
			}
		}
	}

	fn reload(&mut self, request: aux::HotReloadRequest, summary: &code::Summary, notes: Vec<Diagnostic>, macros: Option<Vec<aux::Macro>>) -> bool {
		self.reload_started = Some(Instant::now());
		let unlinked: Vec<String> = request
			.plan
			.removed_procs
			.iter()
			.filter(|removed| removed.type_path.is_empty())
			.map(|removed| removed.proc.path.clone())
			.collect();
		let result = match self.request(&AuxRequest::HotReload(Box::new(request))) {
			Ok(AuxResponse::HotReload(result)) => result,
			Ok(other) => {
				let why = unexpected(other);
				let notes = texts(&notes);
				self.notes(&notes);
				self.out.console(format!("Hot reload failed: {}", why));
				self.reload_state("failed", Some(why.clone()));
				self.journal_reload(false, "reload failed".to_owned(), vec![why], notes);
				return false;
			}
			Err(e) => {
				let notes = texts(&notes);
				self.notes(&notes);
				self.out.console(format!("Hot reload failed: {}", e));
				self.reload_state("failed", Some(e.clone()));
				self.journal_reload(false, "reload failed".to_owned(), vec![e], notes);
				return false;
			}
		};
		if result.applied {
			self.follow_reloaded_breakpoints();
			self.take_macros(macros);
		}
		self.reloaded_resources = result.resources.clone();
		let summary = summary.text(&result.skipped);
		let notes: Vec<String> = notes
			.into_iter()
			.filter_map(|note| {
				let unlinked = note
					.subject
					.as_ref()
					.filter(|path| note.id == Id::RemovedProcRetained && unlinked.contains(path));
				let Some(path) = unlinked.filter(|_| result.applied) else {
					return Some(note.to_string());
				};
				if result.skipped.iter().any(|skipped| skipped == path) {
					return None;
				}
				Some(format!(
					"{}: removed from source. Calls by name no longer find it, but direct references still run the old definition until the world \
					 restarts.",
					path
				))
			})
			.collect();
		self.notes(&notes);
		let summary_of_outcome = if result.applied {
			summary.clone()
		} else {
			format!("reload failed: {}", summary)
		};
		self.journal_reload_failures(
			result.applied,
			summary_of_outcome,
			result.errors.clone(),
			notes.into_iter().chain(result.warnings.iter().cloned()).collect(),
			result.failures.clone()
		);

		let took = self.reload_started.take().map_or(0, |started| started.elapsed().as_millis());
		if !result.applied {
			self.out.console("Hot reload failed:");
			self.reload_state("failed", Some(result.errors.first().cloned().unwrap_or_default()));
		} else if let Some(failed) = result.failures.first() {
			self.out.console(format!(
				"Hot reload partially applied: {} in {} ms. {}",
				summary,
				took,
				auxtools_cli::reload::RESTART
			));
			self.reload_state("failed", Some(format!("partially applied: {}", failed)));
		} else {
			self.out.console(format!("Hot reload: {} in {} ms", summary, took));
			self.reload_state("reloaded", Some(summary.clone()));
		}
		for f in &result.failures {
			self.out.console(format!("    failed: {}", f));
		}
		for e in &result.errors {
			self.out.console(format!("    {}", e));
		}
		for w in &result.warnings {
			self.out.console(format!("    warning: {}", w));
		}
		result.applied
	}

	fn follow_reloaded_breakpoints(&mut self) {
		self.refused_breakpoint_places.clear();
		if !self.debugging || self.debuggee.is_none() {
			return;
		}
		let Ok(placed) = self.placed_breakpoints() else {
			return;
		};
		let mut changed = HashSet::new();
		let mut instructions = vec![];
		let mut find_again = vec![];
		for (key, breakpoints) in self.set.lock().unwrap().iter_mut() {
			let exact = key == INSTRUCTION_BREAKPOINTS;
			let by_name = key == FUNCTION_BREAKPOINTS;
			breakpoints.retain_mut(|breakpoint| {
				if breakpoint.at.is_none() {
					return true;
				}
				let now = placed.iter().find(|placed| placed.id == breakpoint.world_id);
				let renumbered = |now: &aux::PlacedBreakpoint| breakpoint.at.as_ref().is_some_and(|at| at.proc != now.at.proc);
				if by_name && now.is_some_and(|now| now.unlinked || renumbered(now)) {
					find_again.push(breakpoint.world_id);
					return false;
				}
				if now.is_some_and(|now| breakpoint.at.as_ref() == Some(&now.at) && breakpoint.file == now.file && breakpoint.line == now.line) {
					return true;
				}
				changed.insert(key.clone());
				if exact {
					instructions.push((breakpoint.client_id, now.is_none()));
				}
				let Some(now) = now else {
					return false;
				};
				breakpoint.at = Some(now.at.clone());
				breakpoint.file = now.file.clone();
				breakpoint.line = now.line;
				true
			});
		}
		changed.remove(INSTRUCTION_BREAKPOINTS);
		self.relocated.extend(changed);
		for claim in find_again {
			let _ = self.remove_breakpoint(claim);
		}
		self.retry_function_breakpoints();
		for (id, removed) in instructions {
			if removed {
				self.removed_by_reload.insert(id);
			}
			let Some((_, breakpoint)) = self.instruction_breakpoints.iter().find(|(wanted, _)| *wanted == id) else {
				continue;
			};
			let shown = self.instruction_shown(id, breakpoint);
			self.out.event(dap::BreakpointEvent {
				reason: "changed".to_owned(),
				breakpoint: shown
			});
		}
	}

	fn notes(&self, notes: &[String]) {
		for why in notes {
			self.out.console(format!("    note: {}", why));
		}
	}

	fn reapply_breakpoints(&mut self, texts: Option<&code::Texts>) {
		let files: Vec<String> = self.breakpoints.keys().cloned().collect();
		for file in files {
			let reloaded = texts.map(|texts| reloaded_text(texts, &file));
			let now = match reloaded {
				Some(Some(text)) => text.clone(),
				Some(None) if self.world_texts.contains_key(&file) => self.world_texts[&file].clone(),
				_ => crate::lines::read(&file)
			};
			let had = self.world_texts.insert(file.clone(), now.clone());
			if self.deferred.contains(&file) {
				continue;
			}
			if self.waiting.contains(&file) && (matches!(reloaded, Some(None)) || self.runs_built(&file)) {
				continue;
			}
			if matches!(reloaded, Some(Some(None))) {
				let breakpoints = Self::waiting_for_the_world(&self.breakpoints[&file]);
				self.tell(breakpoints, true);
				self.waiting.insert(file);
				continue;
			}
			let then = self.breakpoint_texts.get(&file).cloned().flatten();
			if let (Some(then), Some(now)) = (&then, &now) {
				if then != now {
					let map = crate::lines::LineMap::new(then, now);
					for (_, breakpoint) in self.breakpoints.get_mut(&file).into_iter().flatten() {
						breakpoint.line = map.line(breakpoint.line as u32).into();
					}
				}
			}
			let wants_code = self.breakpoints[&file].iter().any(|(id, _)| match self.told.get(id) {
				Some((verified, _, message)) => !*verified && matches!(message.as_deref(), Some(NO_CODE | NO_LINES)),
				None => true
			});
			let changed = then != now || had.as_ref() != Some(&now) || self.waiting.contains(&file) || self.relocated.contains(&file);
			if !changed && !wants_code {
				continue;
			}
			self.waiting.remove(&file);
			self.breakpoint_texts.insert(file.clone(), now);

			let (breakpoints, _) = self.apply_breakpoints(&file);
			self.tell(breakpoints, changed);
		}
		self.retry_function_breakpoints();

		if self.client.supports_invalidated_event && self.debuggee.as_ref().is_some_and(Debuggee::stopped) {
			self.out.event(dap::InvalidatedEvent {
				areas: vec!["stacks".to_owned()]
			});
		}
	}

	fn debuggee(&mut self) -> Result<&mut Debuggee, String> {
		match self.world.unavailable {
			true => Err(UNAVAILABLE.to_owned()),
			false => self.debuggee.as_mut().ok_or_else(|| "debug server disconnected".to_owned())
		}
	}

	const fn not_connected(&self) -> &'static str {
		match self.world.unavailable {
			true => UNAVAILABLE,
			false => "not connected to the debug server"
		}
	}

	fn request(&mut self, request: &AuxRequest) -> Result<AuxResponse, String> {
		if self.leaving.load(Ordering::Relaxed) {
			return Err("stopped waiting for the debug server: the client asked to disconnect".to_owned());
		}
		let leaving = self.leaving.clone();
		self.debuggee()?.request(request, Some(&leaving))
	}

	fn interactive_request(&mut self, request: &AuxRequest) -> Result<(AuxResponse, u64), String> {
		if self.leaving.load(Ordering::Relaxed) {
			return Err("stopped waiting for the debug server: the client asked to disconnect".to_owned());
		}
		let leaving = self.leaving.clone();
		self.debuggee()?.request_interactive(request, Some(&leaving))
	}

	fn reboot_declined(&mut self, generation: u64) {
		if self.world.rebooting && self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
			self.world.rebooting = false;
			self.progress_end(RESTARTING);
		}
	}

	fn unsolicited_eval_finished(
		&mut self,
		generation: u64,
		result: Result<aux::EvalResponse, aux::EvalError>,
		outer: Option<aux::Stop>,
		number: u64
	) {
		if !self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
			return;
		}
		if self.pending_evaluation.as_ref().is_some_and(|p| p.generation == generation) {
			if let Some(pending) = self.pending_evaluation.take() {
				self.out.response(pending.seq, "evaluate", Self::eval_result(result, pending.hex));
			}
		}
		if self.debuggee.as_ref().is_some_and(Debuggee::in_eval_stop) {
			let had_outer = outer.is_some();
			if let Some(debuggee) = self.debuggee.as_mut() {
				debuggee.leave_eval_stop(outer, true, number);
			}
			if had_outer && self.client.supports_invalidated_event {
				self.out.event(dap::InvalidatedEvent {
					areas: vec!["stacks".to_owned(), "variables".to_owned()]
				});
			}
			self.replay_deferred_code_events();
		}
	}

	pub(super) fn cancel_pending_evaluation(&mut self, reason: &str) {
		if let Some(pending) = self.pending_evaluation.take() {
			self.out.response(pending.seq, "evaluate", Err(reason.to_owned()));
			self.replay_deferred_code_events();
		}
	}

	pub(super) fn cancel_stale_evaluation(&mut self, reason: &str) {
		if self
			.pending_evaluation
			.as_ref()
			.is_some_and(|pending| pending.generation != self.world.generation)
		{
			self.cancel_pending_evaluation(reason);
		}
	}

	fn replay_deferred_code_events(&mut self) {
		let events = std::mem::take(&mut self.deferred_code_events);
		for event in events {
			self.code_event(event);
		}
	}

	fn ack(&mut self, request: &AuxRequest) -> Result<(), String> {
		match self.request(request)? {
			AuxResponse::Ack => Ok(()),
			other => Err(unexpected(other))
		}
	}

	fn set_breakpoints(&mut self, args: SetBreakpointsArguments) -> Handled {
		let path = args.source.path.ok_or("breakpoint source is missing a path")?;
		let saved_since = args.sourceModified.unwrap_or(false);
		let reloading = self.code.is_some();
		let unsaved = !saved_since && reloading && self.unsaved.contains(&path);
		let text = crate::lines::read(&path);
		let same_lines = !unsaved && text.is_some() && self.breakpoint_texts.get(&path) == Some(&text);
		let previous_text = self.breakpoint_texts.get(&path).cloned();
		let previous_waiting = self.waiting.contains(&path);
		let previous_deferred = self.deferred.contains(&path);
		let mut had: Vec<(i64, i64)> = (self.breakpoints.get(&path).into_iter().flatten())
			.map(|(id, breakpoint)| (*id, breakpoint.line))
			.collect();
		let previous_told: Vec<(i64, (bool, Option<i64>, Option<String>))> =
			had.iter().filter_map(|(id, _)| self.told.remove(id).map(|entry| (*id, entry))).collect();
		let mut wanted = vec![];
		for breakpoint in args.breakpoints.unwrap_or_default() {
			let id = match had.iter().position(|(_, line)| same_lines && *line == breakpoint.line) {
				Some(at) => had.remove(at).0,
				None => self.new_breakpoint_id()
			};
			wanted.push((id, breakpoint));
		}

		if unsaved {
			if wanted.is_empty() {
				if let Some(message) = self.unset(&path) {
					self.told.extend(previous_told);
					return Err(message);
				}
			}
			let breakpoints = wanted
				.iter()
				.map(|(number, breakpoint)| Breakpoint {
					id: Some(*number),
					verified: false,
					message: Some("pending save and hot reload".to_owned()),
					line: Some(breakpoint.line),
					..Default::default()
				})
				.collect::<Vec<_>>();
			self.told(&breakpoints);
			self.world_texts.entry(path.clone()).or_insert_with(|| crate::lines::read(&path));
			self.breakpoints.insert(path.clone(), wanted);
			self.breakpoint_texts.insert(path.clone(), None);
			self.deferred.insert(path);
			return json(SetBreakpointsResponse { breakpoints });
		}

		if saved_since && !reloading && self.said_changed.insert(path.clone()) {
			self.out.console(format!(
				"{} has changed since the world was built, and hot reload is off. Breakpoints in this file use the compiled line numbers.",
				Path::new(&path).file_name().unwrap_or_default().to_string_lossy()
			));
		}
		self.deferred.remove(&path);
		if self.world_is_behind(&path, &text) {
			if wanted.is_empty() {
				if let Some(message) = self.unset(&path) {
					if previous_deferred {
						self.deferred.insert(path);
					}
					self.told.extend(previous_told);
					return Err(message);
				}
			}
			let breakpoints = Self::waiting_for_the_world(&wanted);
			self.told(&breakpoints);
			self.breakpoints.insert(path.clone(), wanted);
			self.breakpoint_texts.insert(path.clone(), text);
			self.waiting.insert(path);
			return json(SetBreakpointsResponse { breakpoints });
		}
		self.waiting.remove(&path);
		self.world_texts.entry(path.clone()).or_insert_with(|| text.clone());
		let previous_breakpoints = self.breakpoints.insert(path.clone(), wanted);
		self.breakpoint_texts.insert(path.clone(), text);
		let (breakpoints, busy) = self.apply_breakpoints(&path);
		if let Some(message) = busy {
			match previous_breakpoints {
				Some(previous) => {
					self.breakpoints.insert(path.clone(), previous);
				}
				None => {
					self.breakpoints.remove(&path);
				}
			}
			match previous_text {
				Some(previous) => {
					self.breakpoint_texts.insert(path.clone(), previous);
				}
				None => {
					self.breakpoint_texts.remove(&path);
				}
			}
			if previous_waiting {
				self.waiting.insert(path.clone());
			} else {
				self.waiting.remove(&path);
			}
			if previous_deferred {
				self.deferred.insert(path);
			} else {
				self.deferred.remove(&path);
			}
			self.told.extend(previous_told);
			return Err(message);
		}
		self.told(&breakpoints);
		json(SetBreakpointsResponse { breakpoints })
	}

	fn world_is_behind(&self, path: &str, text: &Option<Vec<String>>) -> bool {
		if self.code.is_none() || !self.code_read {
			return false;
		}
		if self.runs_built(path) {
			return true;
		}
		match self.world_texts.get(path) {
			Some(world) => world != text,
			None => {
				let modified = std::fs::metadata(path).and_then(|file| file.modified()).ok();
				matches!((modified, self.world_as_of), (Some(modified), Some(as_of)) if modified > as_of)
			}
		}
	}

	fn runs_built(&self, path: &str) -> bool {
		!self.built_code_files.is_empty() && reloaded_text(&self.built_code_files, path).is_some()
	}

	fn waiting_for_the_world(wanted: &[(i64, SourceBreakpoint)]) -> Vec<Breakpoint> {
		wanted
			.iter()
			.map(|(number, breakpoint)| Breakpoint {
				id: Some(*number),
				verified: false,
				message: Some("pending hot reload".to_owned()),
				line: Some(breakpoint.line),
				..Default::default()
			})
			.collect()
	}

	fn told(&mut self, breakpoints: &[Breakpoint]) {
		for breakpoint in breakpoints {
			if let Some(id) = breakpoint.id {
				self.told.insert(id, (breakpoint.verified, breakpoint.line, breakpoint.message.clone()));
			}
		}
	}

	fn tell(&mut self, breakpoints: Vec<Breakpoint>, all: bool) {
		for breakpoint in breakpoints {
			if let Some(id) = breakpoint.id {
				let now = (breakpoint.verified, breakpoint.line, breakpoint.message.clone());
				if !all && self.told.get(&id) == Some(&now) {
					continue;
				}
				self.told.insert(id, now);
			}
			self.out.event(dap::BreakpointEvent {
				reason: "changed".to_owned(),
				breakpoint
			});
		}
	}

	fn unsaved_changed(&mut self, args: UnsavedArguments) -> Handled {
		let path = args.path;
		if args.unsaved {
			self.unsaved.insert(path);
			return Ok(Value::Null);
		}
		self.unsaved.remove(&path);
		if self.deferred.remove(&path) && self.breakpoints.contains_key(&path) {
			let text = crate::lines::read(&path);
			let behind = self.world_is_behind(&path, &text);
			self.breakpoint_texts.insert(path.clone(), text);
			if behind {
				self.waiting.insert(path.clone());
				let breakpoints = Self::waiting_for_the_world(self.breakpoints.get(&path).map_or(&[], Vec::as_slice));
				self.tell(breakpoints, false);
				return Ok(Value::Null);
			}
			let (breakpoints, _) = self.apply_breakpoints(&path);
			self.tell(breakpoints, true);
		}
		Ok(Value::Null)
	}

	fn world_files<T>(&self, use_them: impl FnOnce(&mut files::WorldFiles) -> T) -> T {
		with_files(&self.files, &self.out, use_them)
	}

	fn world_file_name(&self, path: &str) -> Result<String, files::Shared> {
		self.world_files(|files| files.name(path))
	}

	const fn new_breakpoint_id(&mut self) -> i64 {
		self.next_breakpoint_id += 1;
		self.next_breakpoint_id - 1
	}

	fn apply_breakpoints(&mut self, path: &str) -> (Vec<Breakpoint>, Option<String>) {
		self.relocated.remove(path);
		let mut live = self.set.lock().unwrap().remove(path).unwrap_or_default();
		let wanted: Vec<(i64, i64, Option<String>, Option<String>, Option<String>)> = self.breakpoints[path]
			.iter()
			.map(|(number, b)| (*number, b.line, b.condition.clone(), b.hitCondition.clone(), b.logMessage.clone()))
			.collect();
		let world_name = match self.world_file_name(path) {
			Ok(name) => name,
			Err(shared) => {
				let (kept, busy) = self.release(live);
				if !kept.is_empty() {
					self.set.lock().unwrap().insert(path.to_owned(), kept);
				}
				let message = shared.to_string();
				return (
					wanted
						.iter()
						.map(|(number, line, ..)| Breakpoint {
							id: Some(*number),
							verified: false,
							message: Some(message.clone()),
							line: Some(*line),
							..Default::default()
						})
						.collect(),
					busy
				);
			}
		};

		let mut breakpoints = vec![];
		let mut set = vec![];
		let mut busy = None;
		for (number, line, condition, hit, log) in wanted {
			let log = log.filter(|message| !message.is_empty());
			let unverified = |message: &str| Breakpoint {
				id: Some(number),
				verified: false,
				message: Some(message.to_owned()),
				line: Some(line),
				..Default::default()
			};

			if !self.debugging {
				breakpoints.push(unverified("debugging is disabled"));
				continue;
			}
			if self.debuggee.is_none() {
				breakpoints.push(unverified(self.not_connected()));
				continue;
			}
			if self.expression_pending(condition.as_deref(), log.as_deref()) {
				breakpoints.push(unverified(WAITING_FOR_SOURCE));
				continue;
			}
			let hit = match hit_condition(hit.as_deref()) {
				Ok(hit) => hit,
				Err(e) => {
					breakpoints.push(unverified(&e));
					continue;
				}
			};
			let trigger = Trigger { condition, hit };
			let mut result = None;
			let mut claims = vec![];

			let moved: Vec<SetBreakpoint> = live
				.extract_if(.., |b| {
					b.client_id == number && b.file.as_ref().is_some_and(|file| !same_file(file, &world_name))
				})
				.collect();
			for kept in moved {
				match self.keep(kept, &trigger, log.clone()) {
					Ok(KeepResult::Kept(claimed)) => {
						result.get_or_insert(Ok((claimed.line, claimed.file.clone())));
						claims.push(claimed);
					}
					Ok(KeepResult::Gone) => {}
					Ok(KeepResult::Refused(e)) => {
						result.get_or_insert(Err(e));
					}
					Ok(KeepResult::Busy(kept, e)) => {
						busy.get_or_insert(e.clone());
						claims.push(kept);
						result.get_or_insert(Err(e));
					}
					Err(e) => {
						result.get_or_insert(Err(e));
					}
				}
			}

			if result.is_none() {
				let instructions = match self.locate(&world_name, line as u32) {
					Ok(instructions) if instructions.is_empty() => {
						breakpoints.push(unverified(&match self.unplaced(&world_name) {
							Unplaced::NoLines => NO_LINES.to_owned(),
							Unplaced::NoCode => NO_CODE.to_owned(),
							Unplaced::Ambiguous(files) => ambiguous_text(&world_name, &files)
						}));
						continue;
					}
					Ok(instructions) => instructions,
					Err(e) => {
						breakpoints.push(unverified(&e));
						continue;
					}
				};
				for instruction in instructions {
					let kept = (live.iter())
						.position(|b| b.client_id == number && b.at.as_ref() == Some(&instruction))
						.map(|at| live.remove(at));
					let claimed = match kept {
						Some(kept) => match self.keep(kept, &trigger, log.clone()) {
							Ok(KeepResult::Kept(claimed)) => Ok(ClaimResult::Claimed(claimed)),
							Ok(KeepResult::Gone) => self.claim(number, &instruction, &trigger, log.clone(), false),
							Ok(KeepResult::Refused(e)) => Ok(ClaimResult::Refused(e)),
							Ok(KeepResult::Busy(kept, e)) => {
								claims.push(kept);
								Ok(ClaimResult::Busy(e))
							}
							Err(e) => Err(e)
						},
						None => self.claim(number, &instruction, &trigger, log.clone(), false)
					};
					match claimed {
						Ok(ClaimResult::Claimed(claimed)) => {
							result.get_or_insert(Ok((claimed.line, claimed.file.clone())));
							claims.push(claimed);
						}
						Ok(ClaimResult::Nowhere) => {}
						Ok(ClaimResult::Refused(e)) => {
							result.get_or_insert(Err(e));
						}
						Ok(ClaimResult::Busy(e)) => {
							busy.get_or_insert(e.clone());
							result.get_or_insert(Err(e));
						}
						Err(e) => {
							result.get_or_insert(Err(e));
						}
					}
				}
			}

			let at_start = claims
				.iter()
				.any(|claimed| claimed.at.as_ref().is_some_and(|at| at.proc.path == GLOBAL_INIT));
			set.extend(claims);
			breakpoints.push(match result {
				Some(Ok((set_line, file))) => Breakpoint {
					id: Some(number),
					verified: true,
					line: Some(set_line.unwrap_or(line as u32).into()),
					source: file.filter(|file| !same_file(file, &world_name)).map(|file| self.file_source(&file)),
					message: at_start.then(|| "This line runs only at world startup to initialize global or static variables.".to_owned()),
					..Default::default()
				},
				Some(Err(e)) => unverified(&e),
				None => unverified("could not set breakpoint")
			});
		}
		let (kept, release_busy) = self.release(live);
		if let Some(message) = release_busy {
			busy.get_or_insert(message);
		}
		set.extend(kept);
		self.set.lock().unwrap().insert(path.to_owned(), set);
		(breakpoints, busy)
	}

	fn claim(&mut self, id: i64, instruction: &InstructionRef, trigger: &Trigger, log: Option<String>, exact: bool) -> Result<ClaimResult, String> {
		self.claims += 1;
		let claim = self.claims;
		let request = AuxRequest::BreakpointSet {
			instruction: instruction.clone(),
			condition: trigger.condition.clone(),
			hit: trigger.hit,
			log: log.as_deref().map(aux::LogPart::parse),
			exact,
			id: claim
		};
		let (at, file, line) = match self.request(&request)? {
			AuxResponse::BreakpointSet { result } => match result {
				aux::BreakpointSetResult::Success { at, file, line } => (at, file, line),
				aux::BreakpointSetResult::Failed => return Ok(ClaimResult::Nowhere),
				aux::BreakpointSetResult::Refused { reason } => return Ok(ClaimResult::Refused(reason))
			},
			AuxResponse::EvalBusy { message } => return Ok(ClaimResult::Busy(message)),
			other => return Err(unexpected(other))
		};
		Ok(ClaimResult::Claimed(SetBreakpoint {
			client_id: id,
			world_id: claim,
			at: Some(at),
			file,
			line,
			trigger: trigger.clone(),
			log,
			watch: None
		}))
	}

	fn keep(&mut self, mut kept: SetBreakpoint, trigger: &Trigger, log: Option<String>) -> Result<KeepResult, String> {
		if kept.trigger == *trigger && kept.log == log {
			return Ok(KeepResult::Kept(kept));
		}
		let request = AuxRequest::BreakpointTrigger {
			id: kept.world_id,
			condition: trigger.condition.clone(),
			hit: trigger.hit,
			log: log.as_deref().map(aux::LogPart::parse)
		};
		match self.request(&request)? {
			AuxResponse::BreakpointSet { result } => match result {
				aux::BreakpointSetResult::Success { at, file, line } => {
					kept.at = Some(at);
					kept.file = file;
					kept.line = line;
					kept.trigger = trigger.clone();
					kept.log = log;
					Ok(KeepResult::Kept(kept))
				}
				aux::BreakpointSetResult::Failed => Ok(KeepResult::Gone),
				aux::BreakpointSetResult::Refused { reason } => match self.request(&AuxRequest::BreakpointUnset { id: kept.world_id }) {
					Ok(AuxResponse::EvalBusy { message }) => Ok(KeepResult::Busy(kept, message)),
					_ => Ok(KeepResult::Refused(reason))
				}
			},
			AuxResponse::EvalBusy { message } => Ok(KeepResult::Busy(kept, message)),
			other => Err(unexpected(other))
		}
	}

	fn release(&mut self, breakpoints: Vec<SetBreakpoint>) -> (Vec<SetBreakpoint>, Option<String>) {
		let mut kept = vec![];
		let mut busy = None;
		for breakpoint in breakpoints {
			if let Ok(AuxResponse::EvalBusy { message }) = self.request(&AuxRequest::BreakpointUnset { id: breakpoint.world_id }) {
				busy.get_or_insert(message);
				kept.push(breakpoint);
			}
		}
		(kept, busy)
	}

	fn unset(&mut self, key: &str) -> Option<String> {
		let set = self.set.lock().unwrap().remove(key).unwrap_or_default();
		let (kept, busy) = self.release(set);
		if !kept.is_empty() {
			self.set.lock().unwrap().insert(key.to_owned(), kept);
		}
		busy
	}

	fn set_function_breakpoints(&mut self, args: SetFunctionBreakpointsArguments) -> Handled {
		let previous_ids = self.function_breakpoint_ids.clone();
		let mut had: Vec<(i64, String)> = (self.function_breakpoint_ids.iter())
			.zip(&self.function_breakpoints)
			.map(|(id, b)| (*id, b.name.clone()))
			.collect();
		let previous_told: Vec<(i64, (bool, Option<i64>, Option<String>))> =
			had.iter().filter_map(|(id, _)| self.told.remove(id).map(|entry| (*id, entry))).collect();
		self.function_breakpoint_ids = (args.breakpoints.iter())
			.map(|wanted| match had.iter().position(|(_, name)| *name == wanted.name) {
				Some(at) => had.remove(at).0,
				None => self.new_breakpoint_id()
			})
			.collect();
		let previous_breakpoints = std::mem::replace(&mut self.function_breakpoints, args.breakpoints);
		let (breakpoints, busy) = self.apply_function_breakpoints();
		if let Some(message) = busy {
			self.function_breakpoints = previous_breakpoints;
			self.function_breakpoint_ids = previous_ids;
			self.told.extend(previous_told);
			return Err(message);
		}
		self.told(&breakpoints);
		json(SetFunctionBreakpointsResponse { breakpoints })
	}

	fn apply_function_breakpoints(&mut self) -> (Vec<Breakpoint>, Option<String>) {
		let mut live = self.set.lock().unwrap().remove(FUNCTION_BREAKPOINTS).unwrap_or_default();
		let wanted: Vec<(i64, String, Option<String>, Option<String>)> = self
			.function_breakpoints
			.iter()
			.zip(&self.function_breakpoint_ids)
			.map(|(b, id)| (*id, b.name.clone(), b.condition.clone(), b.hitCondition.clone()))
			.collect();

		let mut breakpoints = vec![];
		let mut set = vec![];
		let mut busy = None;
		for (id, name, condition, hit) in wanted {
			if !self.debugging || self.debuggee.is_none() {
				breakpoints.push(Breakpoint {
					id: Some(id),
					verified: false,
					message: Some("no active debugging connection".to_owned()),
					..Default::default()
				});
				continue;
			}
			if self.expression_pending(condition.as_deref(), None) {
				breakpoints.push(Breakpoint {
					id: Some(id),
					verified: false,
					message: Some(WAITING_FOR_SOURCE.to_owned()),
					..Default::default()
				});
				continue;
			}
			let (breakpoint, in_world, edit_busy) = self.function_breakpoint(id, &name, condition, hit.as_deref(), &mut live);
			if let Some(message) = edit_busy {
				busy.get_or_insert(message);
			}
			breakpoints.push(breakpoint);
			set.extend(in_world);
		}
		let (kept, release_busy) = self.release(live);
		if let Some(message) = release_busy {
			busy.get_or_insert(message);
		}
		set.extend(kept);
		self.set.lock().unwrap().insert(FUNCTION_BREAKPOINTS.to_owned(), set);
		(breakpoints, busy)
	}

	fn function_breakpoint(
		&mut self,
		id: i64,
		name: &str,
		condition: Option<String>,
		hit: Option<&str>,
		live: &mut Vec<SetBreakpoint>
	) -> (Breakpoint, Option<SetBreakpoint>, Option<String>) {
		let instruction = InstructionRef {
			proc: named_proc(name),
			offset_words: 0
		};
		let mut kept_busy = None;
		let claimed = hit_condition(hit).and_then(|hit| {
			let trigger = Trigger { condition, hit };
			let kept = live.iter().position(|b| b.client_id == id).map(|at| live.remove(at));
			match kept {
				Some(kept) => match self.keep(kept, &trigger, None) {
					Ok(KeepResult::Kept(claimed)) => Ok(ClaimResult::Claimed(claimed)),
					Ok(KeepResult::Gone) => self.claim(id, &instruction, &trigger, None, false),
					Ok(KeepResult::Refused(e)) => Ok(ClaimResult::Refused(e)),
					Ok(KeepResult::Busy(kept, e)) => {
						kept_busy = Some(kept);
						Ok(ClaimResult::Busy(e))
					}
					Err(e) => Err(e)
				},
				None => self.claim(id, &instruction, &trigger, None, false)
			}
		});
		let unverified = |message: String| Breakpoint {
			id: Some(id),
			verified: false,
			message: Some(message),
			..Default::default()
		};
		match claimed {
			Ok(ClaimResult::Claimed(claimed)) => {
				let breakpoint = Breakpoint {
					id: Some(id),
					verified: true,
					line: claimed.line.map(i64::from),
					..Default::default()
				};
				(breakpoint, Some(claimed), None)
			}
			Ok(ClaimResult::Nowhere) => (unverified(format!("proc not found: {}", name)), None, None),
			Ok(ClaimResult::Refused(e)) => (unverified(e), None, None),
			Ok(ClaimResult::Busy(message)) => (unverified(message.clone()), kept_busy, Some(message)),
			Err(e) => (unverified(e), None, None)
		}
	}

	fn retry_function_breakpoints(&mut self) {
		if !self.debugging || self.debuggee.is_none() {
			return;
		}
		let unset: Vec<(i64, String, Option<String>, Option<String>)> = {
			let set = self.set.lock().unwrap();
			let in_world = set.get(FUNCTION_BREAKPOINTS).map_or(&[][..], Vec::as_slice);
			self.function_breakpoints
				.iter()
				.zip(&self.function_breakpoint_ids)
				.filter(|(_, id)| !in_world.iter().any(|b| b.client_id == **id))
				.map(|(b, id)| (*id, b.name.clone(), b.condition.clone(), b.hitCondition.clone()))
				.collect()
		};
		let mut told = vec![];
		for (id, name, condition, hit) in unset {
			let (breakpoint, in_world, _) = self.function_breakpoint(id, &name, condition, hit.as_deref(), &mut vec![]);
			if self.debuggee.as_ref().is_some_and(Debuggee::lost) {
				break;
			}
			if let Some(in_world) = in_world {
				let mut set = self.set.lock().unwrap();
				set.entry(FUNCTION_BREAKPOINTS.to_owned()).or_default().push(in_world);
			}
			told.push(breakpoint);
		}
		self.tell(told, false);
	}

	fn requested_address(breakpoint: &InstructionBreakpoint) -> Option<aux::InstructionAddress> {
		parse_address(&breakpoint.instruction_reference)
			.map(|address| aux::shift_address(address, i128::from(breakpoint.offset.unwrap_or_default().0)))
	}

	fn live_address(&self, id: i64, breakpoint: &InstructionBreakpoint) -> Option<aux::InstructionAddress> {
		let set = self.set.lock().unwrap();
		let claimed = set.get(INSTRUCTION_BREAKPOINTS).and_then(|set| set.iter().find(|b| b.client_id == id));
		let at = claimed.and_then(|b| b.at.as_ref()).or_else(|| self.refused_breakpoint_places.get(&id))?;
		let offset = u16::try_from(at.offset_words).ok()?;
		Some(aux::address_with_offset(Self::requested_address(breakpoint)?, offset))
	}

	fn set_instruction_breakpoints(&mut self, args: InstructionBreakpointsArguments) -> Handled {
		type Had = (i64, InstructionBreakpoint, Option<aux::InstructionAddress>);
		let had: Vec<Had> = (self.instruction_breakpoints.iter())
			.map(|(id, breakpoint)| (*id, breakpoint.clone(), self.live_address(*id, breakpoint)))
			.collect();
		let asked = |breakpoint: &InstructionBreakpoint, (_, old, _): &Had| match Self::requested_address(breakpoint) {
			Some(address) => Self::requested_address(old) == Some(address),
			None => old.instruction_reference == breakpoint.instruction_reference && old.offset == breakpoint.offset
		};
		let moved = |breakpoint: &InstructionBreakpoint, (_, _, live): &Had| live.is_some() && *live == Self::requested_address(breakpoint);
		let pair = |order: [&dyn Fn(&InstructionBreakpoint, &Had) -> bool; 2]| {
			let mut taken = vec![false; had.len()];
			let mut pairs: Vec<Option<usize>> = vec![None; args.breakpoints.len()];
			for same in order {
				for (breakpoint, pair) in args.breakpoints.iter().zip(&mut pairs) {
					if pair.is_none() {
						*pair = (0..had.len()).find(|&i| !taken[i] && same(breakpoint, &had[i]));
						if let Some(i) = *pair {
							taken[i] = true;
						}
					}
				}
			}
			pairs
		};
		let (by_asked, by_moved) = (pair([&asked, &moved]), pair([&moved, &asked]));
		let count = |pairs: &[Option<usize>]| pairs.iter().flatten().count();
		let pairs = if count(&by_moved) > count(&by_asked) { by_moved } else { by_asked };
		let mut wanted = vec![];
		for (breakpoint, pair) in args.breakpoints.into_iter().zip(pairs) {
			let id = match pair {
				Some(i) => had[i].0,
				None => self.new_breakpoint_id()
			};
			wanted.push((id, breakpoint));
		}
		let previous_instruction_breakpoints = self.instruction_breakpoints.clone();
		let previous_removed = self.removed_by_reload.clone();
		let previous_refused = self.refused_breakpoint_places.clone();
		self.instruction_breakpoints = wanted;
		let (breakpoints, busy) = self.apply_instruction_breakpoints();
		if let Some(message) = busy {
			self.instruction_breakpoints = previous_instruction_breakpoints;
			self.removed_by_reload = previous_removed;
			self.refused_breakpoint_places = previous_refused;
			return Err(message);
		}
		Ok(serde_json::json!({ "breakpoints": breakpoints }))
	}

	fn instruction_shown(&self, id: i64, breakpoint: &InstructionBreakpoint) -> InstructionShown {
		let reference = breakpoint.instruction_reference.clone();
		if self.removed_by_reload.contains(&id) {
			return InstructionShown::unverified(id, reference, REMOVED_BY_RELOAD.to_owned());
		}
		let line = (self.set.lock().unwrap().get(INSTRUCTION_BREAKPOINTS))
			.and_then(|set| set.iter().find(|b| b.client_id == id))
			.map(|b| b.line);
		match (line, self.live_address(id, breakpoint)) {
			(Some(line), Some(address)) => InstructionShown {
				id,
				verified: true,
				message: None,
				line,
				instruction_reference: address_text(address)
			},
			_ => InstructionShown::unverified(id, reference, "could not set breakpoint".to_owned())
		}
	}

	fn apply_instruction_breakpoints(&mut self) -> (Vec<InstructionShown>, Option<String>) {
		let wanted = self.instruction_breakpoints.clone();
		self.removed_by_reload.retain(|id| wanted.iter().any(|(wanted, _)| wanted == id));
		self.refused_breakpoint_places
			.retain(|id, _| wanted.iter().any(|(wanted, _)| wanted == id));
		let mut live = self.set.lock().unwrap().remove(INSTRUCTION_BREAKPOINTS).unwrap_or_default();
		let mut breakpoints = vec![];
		let mut set = vec![];
		let mut busy = None;
		let mut code: HashMap<aux::CodeRef, Option<aux::Disassembly>> = HashMap::new();
		for (id, breakpoint) in wanted {
			let reference = breakpoint.instruction_reference.clone();
			let unverified = |message: String| InstructionShown::unverified(id, reference.clone(), message);
			if !self.debugging || self.debuggee.is_none() {
				breakpoints.push(unverified("no active debugging connection".to_owned()));
				continue;
			}
			if self.removed_by_reload.contains(&id) {
				breakpoints.push(unverified(REMOVED_BY_RELOAD.to_owned()));
				continue;
			}
			if self.expression_pending(breakpoint.condition.as_deref(), None) {
				breakpoints.push(unverified(WAITING_FOR_SOURCE.to_owned()));
				continue;
			}
			let Some(address) = Self::requested_address(&breakpoint) else {
				breakpoints.push(unverified(format!("invalid instruction address: {:?}", reference)));
				continue;
			};
			let kept = live.iter().position(|b| b.client_id == id).map(|at| live.remove(at));
			let hit = match hit_condition(breakpoint.hit_condition.as_deref()) {
				Ok(hit) => hit,
				Err(e) => {
					if let Some(kept) = kept {
						if let Ok(AuxResponse::EvalBusy { message }) = self.request(&AuxRequest::BreakpointUnset { id: kept.world_id }) {
							busy.get_or_insert(message);
							set.push(kept);
						} else {
							self.refused_breakpoint_places.extend(kept.at.map(|at| (id, at)));
						}
					}
					breakpoints.push(unverified(e));
					continue;
				}
			};
			let trigger = Trigger {
				condition: breakpoint.condition.clone(),
				hit
			};
			let shown = |claimed: &SetBreakpoint| {
				let offset = claimed.at.as_ref().and_then(|at| u16::try_from(at.offset_words).ok()).unwrap_or(0);
				InstructionShown {
					id,
					verified: true,
					message: None,
					line: claimed.line,
					instruction_reference: address_text(aux::address_with_offset(address, offset))
				}
			};

			if let Some(kept) = kept {
				let at = kept.at.clone();
				breakpoints.push(match self.keep(kept, &trigger, None) {
					Ok(KeepResult::Kept(claimed)) => {
						let reply = shown(&claimed);
						set.push(claimed);
						reply
					}
					Ok(KeepResult::Gone) => {
						self.removed_by_reload.insert(id);
						unverified(REMOVED_BY_RELOAD.to_owned())
					}
					Ok(KeepResult::Refused(e)) => {
						self.refused_breakpoint_places.extend(at.map(|at| (id, at)));
						unverified(e)
					}
					Ok(KeepResult::Busy(kept, e)) => {
						busy.get_or_insert(e.clone());
						set.push(kept);
						unverified(e)
					}
					Err(e) => {
						self.refused_breakpoint_places.extend(at.map(|at| (id, at)));
						unverified(e)
					}
				});
				continue;
			}
			if let Some(at) = self.refused_breakpoint_places.get(&id).cloned() {
				breakpoints.push(match self.claim(id, &at, &trigger, None, true) {
					Ok(ClaimResult::Claimed(claimed)) => {
						self.refused_breakpoint_places.remove(&id);
						let reply = shown(&claimed);
						set.push(claimed);
						reply
					}
					Ok(ClaimResult::Nowhere) => unverified("could not set breakpoint".to_owned()),
					Ok(ClaimResult::Refused(e)) => unverified(e),
					Ok(ClaimResult::Busy(e)) => {
						busy.get_or_insert(e.clone());
						unverified(e)
					}
					Err(e) => unverified(e)
				});
				continue;
			}

			let (place, offset) = aux::from_address(address);
			if place.old != aux::CURRENT_CODE {
				breakpoints.push(unverified("cannot set a breakpoint in pre-reload bytecode".to_owned()));
				continue;
			}
			code.entry(place)
				.or_insert_with(|| match self.request(&AuxRequest::Disassemble { code: place }) {
					Ok(AuxResponse::Disassemble(Ok(disassembly))) => Some(disassembly),
					_ => None
				});
			let Some(disassembly) = &code[&place] else {
				breakpoints.push(unverified(format!("no proc at address {}", address_text(address))));
				continue;
			};
			let proc = disassembly.proc.clone();
			let starts = disassembly
				.instructions
				.iter()
				.rev()
				.find(|instruction| instruction.offset_words <= offset)
				.map(|instruction| instruction.offset_words);
			let past_end = disassembly
				.instructions
				.last()
				.is_none_or(|last| usize::from(offset) >= usize::from(last.offset_words) + last.words.len());
			match starts {
				_ if past_end => {
					breakpoints.push(unverified(format!("{} is past the end of {}", address_text(address), proc.path)));
					continue;
				}
				Some(start) if start != offset => {
					breakpoints.push(unverified(format!(
						"{} is inside an instruction in {} (the instruction starts at {})",
						address_text(address),
						proc.path,
						address_text(aux::address(place, start))
					)));
					continue;
				}
				_ => {}
			}

			let instruction = InstructionRef {
				proc,
				offset_words: offset.into()
			};
			breakpoints.push(match self.claim(id, &instruction, &trigger, None, true) {
				Ok(ClaimResult::Claimed(claimed)) => {
					let reply = shown(&claimed);
					set.push(claimed);
					reply
				}
				Ok(ClaimResult::Nowhere) => unverified("could not set breakpoint".to_owned()),
				Ok(ClaimResult::Refused(e)) => unverified(e),
				Ok(ClaimResult::Busy(e)) => {
					busy.get_or_insert(e.clone());
					unverified(e)
				}
				Err(e) => unverified(e)
			});
		}
		let (kept, release_busy) = self.release(live);
		if let Some(message) = release_busy {
			busy.get_or_insert(message);
		}
		set.extend(kept);
		self.set.lock().unwrap().insert(INSTRUCTION_BREAKPOINTS.to_owned(), set);
		(breakpoints, busy)
	}

	fn set_exception_breakpoints(&mut self, args: ExceptionBreakpointsArguments) -> Handled {
		let filter = |id: &str| -> Option<aux::RuntimeFilter> {
			if let Some(option) = args.filter_options.iter().find(|option| option.filter_id == id) {
				return Some(aux::RuntimeFilter::parse(option.condition.as_deref().unwrap_or_default()));
			}
			args.filters.iter().any(|filter| filter == id).then(aux::RuntimeFilter::default)
		};
		self.uncaught = filter(RUNTIMES);
		self.caught = filter(CAUGHT);
		self.eval_runtimes = filter(EVAL_RUNTIMES);
		if self.debugging && self.debuggee.is_some() {
			self.catch_runtimes()?;
		}
		Ok(Value::Null)
	}

	fn catch_runtimes(&mut self) -> Result<(), String> {
		let (uncaught, caught) = (self.uncaught.clone(), self.caught.clone());
		self.debuggee()?.send(&AuxRequest::CatchRuntimes { uncaught, caught })
	}

	fn exception_info(&mut self) -> Handled {
		let error = self.last_error.lock().unwrap().clone();
		let frames = match self.request(&AuxRequest::StackFrames {
			stack_id: 0,
			start_frame: None,
			count: None
		}) {
			Ok(AuxResponse::StackFrames { frames, .. }) => frames,
			_ => vec![]
		};
		let trace: Vec<String> = frames
			.iter()
			.map(|frame| match (&frame.file, frame.line) {
				(Some(file), Some(line)) => format!("{} ({}:{})", frame.instruction.proc.path, file, line),
				_ => frame.instruction.proc.path.clone()
			})
			.collect();
		json(ExceptionInfoResponse {
			exceptionId: crate::debuggee::error_kind(error.caught).to_owned(),
			description: Some(error.message.clone()),
			breakMode: if error.caught {
				ExceptionBreakMode::Always
			} else {
				ExceptionBreakMode::Unhandled
			},
			details: Some(ExceptionDetails {
				message: Some(error.message),
				stackTrace: (!trace.is_empty()).then(|| trace.join("\n")),
				..Default::default()
			})
		})
	}

	fn threads(&mut self) -> Handled {
		let mut threads = vec![];
		if self.debuggee.is_some() {
			let limit = self.sleeping_threads as usize;
			match self.request(&AuxRequest::Stacks {
				sleeping: Some(self.sleeping_threads)
			})? {
				AuxResponse::Stacks { stacks, sleeping } => {
					let asleep = sleeping as usize;
					let mut listed = 0;
					for stack in stacks {
						if stack.sleeping {
							if listed == limit {
								continue;
							}
							listed += 1;
						}
						threads.push(Thread {
							id: stack.id.into(),
							name: thread_name(&stack)
						});
					}
					if asleep > listed && !self.said_more_sleep {
						self.said_more_sleep = true;
						self.out.console(format!(
							"Sleeping procs: {} (showing {} in the Call Stack view). Set \"sleepingThreads\" in the launch configuration to change \
							 this limit.",
							asleep, listed
						));
					}
				}
				other => return Err(unexpected(other))
			}
		}

		if threads.is_empty() {
			threads.push(Thread {
				id: 0,
				name: "Main".to_owned()
			});
		}
		json(ThreadsResponse { threads })
	}

	fn stack_trace(&mut self, args: StackTraceArguments) -> Handled {
		let (frames, total) = match self.request(&AuxRequest::StackFrames {
			stack_id: args.threadId as u32,
			start_frame: args.startFrame.map(|x| x as u32),
			count: args.levels.filter(|&levels| levels > 0).map(|x| x as u32)
		})? {
			AuxResponse::StackFrames { frames, total_count } => (frames, total_count),
			other => return Err(unexpected(other))
		};

		let mut stack_frames = vec![];
		for (i, frame) in frames.into_iter().enumerate() {
			let proc = &frame.instruction.proc;
			let mut dap_frame = StackFrame {
				id: frame.id.into(),
				name: if frame.old_code {
					format!("{} (old code)", proc.path)
				} else {
					proc.path.clone()
				},
				instructionPointerReference: u16::try_from(frame.instruction.offset_words)
					.ok()
					.map(|offset| address_text(aux::address(frame.code, offset))),
				column: if i == 0 { 1 } else { 0 },
				..Default::default()
			};

			match &frame.file {
				Some(file) if file == HELPER_FILE => dap_frame.presentationHint = Some(StackFramePresentationHint::Subtle),
				Some(file) => dap_frame.source = Some(self.file_source(file)),
				None => match self.stddef.as_ref().and_then(|stddef| stddef.line(&proc.path, proc.override_id)) {
					Some(line) => {
						dap_frame.source = Some(Source {
							name: Some("stddef.dm".to_owned()),
							sourceReference: Some(STDDEF_REFERENCE),
							..Default::default()
						});
						dap_frame.line = line.into();
					}
					None => dap_frame.presentationHint = Some(StackFramePresentationHint::Subtle)
				}
			}
			if let Some(line) = frame.line {
				dap_frame.line = line.into();
			}
			stack_frames.push(dap_frame);
		}

		json(StackTraceResponse {
			stackFrames: stack_frames,
			totalFrames: Some(total.into())
		})
	}

	fn scopes(&mut self, args: ScopesArguments) -> Handled {
		let (arguments, locals, globals) = match self.request(&AuxRequest::Scopes {
			frame_id: args.frameId as u32
		})? {
			AuxResponse::Scopes { arguments, locals, globals } => (arguments, locals, globals),
			other => return Err(unexpected(other))
		};
		let scopes = [
			("Locals", locals, Some("locals")),
			("Arguments", arguments, Some("arguments")),
			("Globals", globals, None)
		]
		.into_iter()
		.filter_map(|(name, vars, hint)| {
			vars.map(|vars| Scope {
				name: name.to_owned(),
				presentationHint: hint.map(str::to_owned),
				variablesReference: vars.0.into(),
				expensive: hint.is_none(),
				..Default::default()
			})
		})
		.collect();
		json(ScopesResponse { scopes })
	}

	fn variables(&mut self, args: VariablesArguments) -> Handled {
		let piece = |n: Option<i64>| n.and_then(|n| u32::try_from(n).ok());
		let vars = match self.request(&AuxRequest::Variables {
			vars: aux::VariablesRef(args.variablesReference as i32),
			start: piece(args.start),
			count: piece(args.count).filter(|&count| count > 0)
		})? {
			AuxResponse::Variables { vars } => vars,
			other => return Err(unexpected(other))
		};
		let hex = args.format.is_some_and(|format| format.hex == Some(true));

		let mut seen: HashMap<String, u32> = HashMap::new();
		let variables = vars
			.into_iter()
			.map(|var| {
				let count = seen.entry(var.name.clone()).or_default();
				let name = if *count == 0 { var.name } else { format!("{} #{}", var.name, count) };
				*count += 1;
				Variable {
					name,
					value: shown(var.value, hex),
					type_: var.kind,
					evaluateName: var.expr,
					variablesReference: var.variables.map_or(0, |vars| vars.0.into()),
					indexedVariables: var.entries.map(i64::from),
					..Default::default()
				}
			})
			.collect();
		json(VariablesResponse { variables })
	}

	fn pause(&mut self) -> Handled {
		if !self.debugging {
			return Err("debugging is disabled".to_owned());
		}
		self.ack(&AuxRequest::Pause).map(|()| Value::Null)
	}

	fn resume(&mut self, kind: ContinueKind) -> Result<(), String> {
		self.ack(&AuxRequest::Continue { kind })
	}

	fn step(&mut self, kind: impl Fn(u32) -> ContinueKind, thread: i64) -> Handled {
		if self.pending_evaluation.is_some() {
			return Err(
				"stepping is not supported while inspecting an evaluation runtime error. Continue or abandon the evaluation instead".to_owned()
			);
		}
		self.resume(kind(thread as u32)).map(|()| Value::Null)
	}

	fn eval_result(result: Result<aux::EvalResponse, aux::EvalError>, hex: bool) -> Handled {
		match result {
			Ok(result) => json(EvaluateResponse {
				result: shown(result.value, hex),
				type_: result.kind,
				variablesReference: result.variables.map_or(0, |vars| vars.0.into()),
				indexedVariables: result.entries.map(|entries| entries as usize),
				..Default::default()
			}),
			Err(why) => Err(why.message)
		}
	}

	fn finish_evaluation(&mut self, trigger_seq: i64, trigger_command: &str, trigger_body: Handled, abandon: bool, emit_continued: bool) {
		let Some(pending) = self.pending_evaluation.take() else {
			self.out.response(trigger_seq, trigger_command, trigger_body);
			return;
		};
		let reply = self.interactive_request(&AuxRequest::FinishEval {
			token: pending.token,
			abandon
		});
		match reply {
			Ok((AuxResponse::EvalFinished { result, outer }, after)) => {
				self.out.response(trigger_seq, trigger_command, trigger_body);
				self.out.response(pending.seq, "evaluate", Self::eval_result(result, pending.hex));
				let had_outer = outer.is_some();
				if let Some(debuggee) = self.debuggee.as_mut() {
					debuggee.leave_eval_stop(outer, emit_continued, after);
				}
				if had_outer && self.client.supports_invalidated_event {
					self.out.event(dap::InvalidatedEvent {
						areas: vec!["stacks".to_owned(), "variables".to_owned()]
					});
				}
				self.replay_deferred_code_events();
			}
			Ok((other, _)) => {
				let why = unexpected(other);
				self.out.response(trigger_seq, trigger_command, Err(why.clone()));
				self.out.response(pending.seq, "evaluate", Err(format!("evaluation canceled: {}", why)));
				self.replay_deferred_code_events();
			}
			Err(why) => {
				self.out.response(trigger_seq, trigger_command, Err(why.clone()));
				self.out.response(pending.seq, "evaluate", Err(format!("evaluation canceled: {}", why)));
				self.replay_deferred_code_events();
			}
		}
	}

	fn continue_evaluation(&mut self, seq: i64) {
		let body = json(ContinueResponse {
			allThreadsContinued: Some(true)
		});
		self.finish_evaluation(seq, "continue", body, false, false);
	}

	fn cancel_request(&mut self, seq: i64, args: CancelArguments) {
		if self
			.pending_evaluation
			.as_ref()
			.is_some_and(|pending| args.request_id == Some(pending.seq))
		{
			self.finish_evaluation(seq, "cancel", Ok(Value::Null), true, true);
			return;
		}
		self.out.response(seq, "cancel", Ok(Value::Null));
	}

	fn evaluate(&mut self, seq: i64, args: EvaluateArguments) -> Result<Option<Value>, String> {
		if args.context.as_deref() == Some("repl") && args.expression.trim() == "#abandon" {
			if self.pending_evaluation.is_none() {
				return Err("no evaluation runtime stop is active".to_owned());
			}
			let body = json(EvaluateResponse {
				result: "Evaluation abandoned".to_owned(),
				..Default::default()
			});
			self.finish_evaluation(seq, "evaluate", body, true, true);
			return Ok(None);
		}
		if args.context.as_deref() == Some("hover") {
			if let Some(why) = hover_refuses(&args.expression) {
				return Err(why.to_owned());
			}
		}
		let hex = args.format.is_some_and(|format| format.hex == Some(true));
		let frame_id = args.frameId.map(|id| id as u32);
		if args.context.as_deref() == Some("hover") {
			let request = AuxRequest::Read {
				frame_id,
				expression: args.expression
			};
			return match self.request(&request)? {
				AuxResponse::Eval(result) => Self::eval_result(result, hex).map(Some),
				other => Err(unexpected(other))
			};
		}
		if self.world.rebooting && self.debuggee.as_ref().is_some_and(Debuggee::take_reboot_declined) {
			self.world.rebooting = false;
			self.progress_end(RESTARTING);
		}
		let interactive = args.context.as_deref() == Some("repl")
			&& self.debugging
			&& self.world.configured
			&& !self.world.ending
			&& !self.world.rebooting
			&& !self.world.shutting_down
			&& self.pending_evaluation.is_none()
			&& !args.expression.trim_start().starts_with('#');
		if let Some(filter) = interactive.then(|| self.eval_runtimes.clone()).flatten() {
			let generation = self.debuggee()?.generation;
			let request = AuxRequest::EvalInteractive {
				frame_id,
				command: args.expression,
				filter
			};
			return match self.interactive_request(&request)? {
				(AuxResponse::Eval(result), _) => Self::eval_result(result, hex).map(Some),
				(AuxResponse::EvalPaused { token, stop }, after) => {
					self.pending_evaluation = Some(PendingEvaluation { generation, seq, token, hex });
					if let Some(debuggee) = self.debuggee.as_mut() {
						debuggee.enter_eval_stop(stop, after);
					}
					Ok(None)
				}
				(other, _) => Err(unexpected(other))
			};
		}
		let request = AuxRequest::Eval {
			frame_id,
			command: args.expression,
			ending: false
		};
		match self.request(&request)? {
			AuxResponse::Eval(result) => Self::eval_result(result, hex).map(Some),
			other => Err(unexpected(other))
		}
	}

	fn completions(&mut self, args: CompletionsArguments) -> Handled {
		let line = args
			.text
			.split('\n')
			.nth(args.line.map_or(0, |line| line.max(1) as usize - 1))
			.unwrap_or_default();
		let text = line.strip_suffix('\r').unwrap_or(line);
		let before = args.column.max(1) as usize - 1;
		let cursor = text
			.char_indices()
			.scan(0, |units, (at, c)| {
				let here = *units;
				*units += c.len_utf16();
				Some((at, here))
			})
			.find(|(_, units)| *units >= before)
			.map_or(text.len(), |(at, _)| at);
		let Some(place) = completion_place(&text[..cursor]) else {
			return Ok(serde_json::json!({ "targets": [] }));
		};
		let prefix = &text[place.start..cursor];
		let (start, length) = (text[..place.start].encode_utf16().count() + 1, prefix.encode_utf16().count());
		let target = |label: &str, kind: &str| serde_json::json!({ "label": label, "type": kind, "start": start, "length": length });

		if place.command {
			let commands: &[&str] = if self.pending_evaluation.is_some() {
				&["abandon", "dis", "disassemble", "help"]
			} else {
				&["dis", "disassemble", "help"]
			};
			let targets: Vec<Value> = commands
				.iter()
				.filter(|command| command.starts_with(prefix))
				.map(|command| target(command, "keyword"))
				.collect();
			return Ok(serde_json::json!({ "targets": targets }));
		}

		match self.request(&AuxRequest::Complete {
			frame_id: args.frame_id.map(|id| id as u32),
			base: place.base.map(str::to_owned),
			prefix: prefix.to_owned()
		})? {
			AuxResponse::Complete(names) => {
				let member = place.base.is_some_and(|base| base != "global");
				let targets: Vec<Value> = names
					.iter()
					.map(|name| {
						let kind = match (name.proc, member) {
							(true, true) => "method",
							(true, false) => "function",
							(false, true) => "property",
							(false, false) => "variable"
						};
						target(&name.name, kind)
					})
					.collect();
				Ok(serde_json::json!({ "targets": targets }))
			}
			other => Err(unexpected(other))
		}
	}

	fn set_variable(&mut self, args: SetVariableArguments) -> Handled {
		let hex = args.format.is_some_and(|format| format.hex == Some(true));
		match self.request(&AuxRequest::SetVariable {
			vars: aux::VariablesRef(args.variables_reference as i32),
			name: args.name,
			value: args.value
		})? {
			AuxResponse::SetVariable(Ok(variable)) => Ok(serde_json::json!({
				"value": shown(variable.value, hex),
				"type": variable.kind,
				"variablesReference": variable.variables.map_or(0, |vars| vars.0),
				"indexedVariables": variable.entries
			})),
			AuxResponse::SetVariable(Err(why)) => Err(why),
			other => Err(unexpected(other))
		}
	}

	fn set_expression(&mut self, args: SetExpressionArguments) -> Handled {
		let hex = args.format.is_some_and(|format| format.hex == Some(true));
		match self.request(&AuxRequest::Eval {
			frame_id: args.frame_id.map(|id| id as u32),
			command: format!("{} = ({})", args.expression, args.value),
			ending: false
		})? {
			AuxResponse::Eval(Ok(result)) => Ok(serde_json::json!({
				"value": shown(result.value, hex),
				"type": result.kind,
				"variablesReference": result.variables.map_or(0, |vars| vars.0),
				"indexedVariables": result.entries
			})),
			AuxResponse::Eval(Err(why)) => Err(why.message),
			other => Err(unexpected(other))
		}
	}

	fn disassemble(&mut self, args: DisassembleRequestArguments) -> Handled {
		let count = usize::try_from(args.instruction_count).map_err(|_| "instruction count cannot be negative".to_owned())?;
		let reference = parse_address(&args.memory_reference).ok_or_else(|| format!("invalid instruction address: {:?}", args.memory_reference))?;
		let reference = aux::shift_address(reference, i128::from(args.offset.unwrap_or_default().0));
		let (code, offset) = aux::from_address(reference);
		let disassembly = match self.request(&AuxRequest::Disassemble { code })? {
			AuxResponse::Disassemble(Ok(disassembly)) => Some(disassembly),
			AuxResponse::Disassemble(Err(_)) => None,
			other => return Err(unexpected(other))
		};

		let empty = vec![];
		let listed = disassembly.as_ref().map_or(&empty, |disassembly| &disassembly.instructions);
		let file = disassembly
			.as_ref()
			.filter(|_| code.old == aux::CURRENT_CODE)
			.and_then(|disassembly| disassembly.file.clone());
		let symbol = disassembly.as_ref().map(|disassembly| {
			let path = &disassembly.proc.path;
			if code.old != aux::CURRENT_CODE {
				format!("{} (old code)", path)
			} else {
				path.clone()
			}
		});
		let error = disassembly.as_ref().and_then(|disassembly| disassembly.error.clone());

		let instructions: Vec<DisassembledInstruction> =
			instruction_window(reference, code, offset, listed, args.instruction_offset.unwrap_or(0), count)
				.into_iter()
				.map(|place| match place {
					Ok(index) => {
						let instruction = &listed[index];
						let text = match (&instruction.text, &error) {
							(text, _) if !text.is_empty() => text.clone(),
							(_, Some(error)) => format!("(not read: {})", error),
							(_, None) => "(not read)".to_owned()
						};
						DisassembledInstruction {
							address: address_text(aux::address(code, instruction.offset_words)),
							instructionBytes: Some(instruction.words.iter().map(|word| format!("{:08X}", word)).collect::<Vec<_>>().join(" ")),
							instruction: text,
							symbol: symbol.clone(),
							location: file.as_deref().filter(|_| instruction.line.is_some()).map(|file| self.file_source(file)),
							line: instruction.line.map(i64::from),
							..Default::default()
						}
					}
					Err(address) => DisassembledInstruction {
						address: address_text(address),
						instruction: String::new(),
						..Default::default()
					}
				})
				.collect();

		let mut instructions = json(instructions)?;
		for instruction in instructions.as_array_mut().into_iter().flatten() {
			if instruction["instructionBytes"].is_null() {
				instruction["presentationHint"] = "invalid".into();
			}
		}
		Ok(serde_json::json!({ "instructions": instructions }))
	}

	fn file_source(&self, file: &str) -> Source {
		self.world_files(|files| source_named(files, file))
	}

	fn source(&mut self, args: SourceArguments) -> Handled {
		let reference = args.source.and_then(|source| source.sourceReference).unwrap_or(args.sourceReference);
		match (reference, &self.stddef) {
			(STDDEF_REFERENCE, Some(stddef)) => json(SourceResponse {
				content: stddef.text.clone(),
				mimeType: None
			}),
			_ => Err("source not found".to_owned())
		}
	}

	fn breakpoint_locations(&mut self, args: BreakpointLocationsArguments) -> Handled {
		let path = match args.source.path {
			Some(path) if self.debugging && self.debuggee.is_some() => path,
			_ => return Ok(serde_json::json!({ "breakpoints": [] }))
		};
		let start = args.line.clamp(1, u32::MAX.into()) as u32;
		let end = args.end_line.unwrap_or(args.line).clamp(start.into(), u32::MAX.into()) as u32;
		let Ok(file) = self.world_file_name(&path) else {
			return Ok(serde_json::json!({ "breakpoints": [] }));
		};
		match self.request(&AuxRequest::LinesWithCode { file, start, end })? {
			AuxResponse::LinesWithCode { lines } => {
				let breakpoints: Vec<Value> = lines.into_iter().map(|line| serde_json::json!({ "line": line })).collect();
				Ok(serde_json::json!({ "breakpoints": breakpoints }))
			}
			other => Err(unexpected(other))
		}
	}

	fn loaded_sources(&mut self) -> Handled {
		if !self.debugging || self.debuggee.is_none() {
			return Ok(serde_json::json!({ "sources": [] }));
		}
		let files = match self.request(&AuxRequest::Files)? {
			AuxResponse::Files { files } => files,
			other => return Err(unexpected(other))
		};
		let mut paths: Vec<PathBuf> = self.world_files(|world| {
			files
				.into_iter()
				.filter(|file| file != HELPER_FILE)
				.flat_map(|file| match world.path(&file) {
					Ok(path) => vec![path],
					Err(shared) => shared.paths
				})
				.collect()
		});
		paths.sort();
		paths.dedup();
		let mut sources: Vec<Source> = paths.iter().map(|path| source_at(path)).collect();
		if self.stddef.is_some() {
			sources.push(Source {
				name: Some("stddef.dm".to_owned()),
				sourceReference: Some(STDDEF_REFERENCE),
				..Default::default()
			});
		}
		json(serde_json::json!({ "sources": sources }))
	}
}

fn runtime_place(line: &str) -> Option<(&str, i64)> {
	let (file, number) = line.trim().strip_prefix("source file: ")?.rsplit_once(',')?;
	Some((file, number.trim().parse().ok()?))
}

#[derive(Debug, PartialEq, Eq)]
struct CompletionPlace<'a> {
	start: usize,
	base: Option<&'a str>,
	command: bool
}

fn completion_place(text: &str) -> Option<CompletionPlace<'_>> {
	let name_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
	let mut opened = vec![];
	let mut opens = HashMap::new();
	let mut quoted = false;
	let mut chars = text.char_indices();
	while let Some((at, c)) = chars.next() {
		match c {
			'\\' if quoted => {
				chars.next();
			}
			'"' => quoted = !quoted,
			_ if quoted => {}
			'[' | '(' => opened.push(at),
			']' | ')' => {
				if let Some(open) = opened.pop() {
					opens.insert(at, open);
				}
			}
			_ => {}
		}
	}
	if quoted {
		return None;
	}
	let start = text.trim_end_matches(name_char).len();
	if text[start..].starts_with(|c: char| c.is_ascii_digit()) {
		return None;
	}
	if text[..start].trim_start() == "#" {
		return Some(CompletionPlace {
			start,
			base: None,
			command: true
		});
	}

	let mut at = start;
	let mut base_end = None;
	loop {
		let before = &text[..at];
		if before
			.strip_suffix("::")
			.is_some_and(|head| !head.ends_with(|c: char| name_char(c) || matches!(c, ']' | ')' | '"')))
		{
			if base_end.is_none() {
				return Some(CompletionPlace {
					start,
					base: Some("global"),
					command: false
				});
			}
			at -= 2;
			break;
		}
		let Some(joined) = ["?.", "?:", ".", ":"].into_iter().find(|by| before.ends_with(by)) else {
			break;
		};
		let member_end = at - joined.len();
		base_end.get_or_insert(member_end);
		let mut member = member_end;
		while text[..member].ends_with(']') {
			member = opens.get(&(member - 1)).copied().filter(|&open| text[open..].starts_with('['))?;
			if text[..member].ends_with('?') {
				member -= 1;
			}
		}
		let name = text[..member].trim_end_matches(name_char).len();
		if name == member {
			return None;
		}
		at = name;
	}
	Some(CompletionPlace {
		start,
		base: base_end.map(|end| &text[at..end]),
		command: false
	})
}

fn hover_refuses(code: &str) -> Option<&'static str> {
	dmasm::compiler::is_body(code).then_some("hover requires a single expression")
}

fn shown(value: String, hex: bool) -> String {
	if !hex {
		return value;
	}
	match value.parse::<i64>() {
		Ok(n) if n < 0 => format!("-0x{:X}", -n),
		Ok(n) => format!("0x{:X}", n),
		Err(_) => value
	}
}

fn hit_condition(text: Option<&str>) -> Result<Option<aux::HitCondition>, String> {
	match text.map(str::trim).filter(|text| !text.is_empty()) {
		Some(text) => aux::HitCondition::parse(text).map(Some),
		None => Ok(None)
	}
}

fn same_file(one: &str, other: &str) -> bool {
	aux::file_names::normalized(one) == aux::file_names::normalized(other)
}

fn address_text(address: aux::InstructionAddress) -> String {
	format!("0x{:020X}", address)
}

fn parse_address(text: &str) -> Option<aux::InstructionAddress> {
	let text = text.trim();
	let value = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
		Some(hex) => aux::InstructionAddress::from_str_radix(hex, 16).ok(),
		None => text.parse().ok()
	}?;
	(value <= aux::MAX_INSTRUCTION_ADDRESS).then_some(value)
}

fn instruction_window(
	reference: aux::InstructionAddress,
	code: aux::CodeRef,
	offset: u16,
	instructions: &[aux::BytecodeInstruction],
	shift: i64,
	count: usize
) -> Vec<Result<usize, aux::InstructionAddress>> {
	let shift = i128::from(shift);
	let Some(last) = instructions.last() else {
		return (0..count as i128).map(|k| Err(aux::shift_address(reference, shift + k))).collect();
	};
	let start = aux::address(code, 0);
	let length = i128::from(last.offset_words) + last.words.len() as i128;
	let listed = instructions.len() as i128;
	let at = if i128::from(offset) >= length {
		listed + i128::from(offset) - length
	} else {
		instructions.partition_point(|instruction| instruction.offset_words <= offset) as i128 - 1
	};
	(0..count as i128)
		.map(|k| {
			let index = at + shift + k;
			if index < 0 {
				Err(aux::shift_address(start, index))
			} else if index >= listed {
				Err(aux::shift_address(start, length + index - listed))
			} else {
				Ok(index as usize)
			}
		})
		.collect()
}

fn named_proc(name: &str) -> ProcRef {
	let (path, override_id) = match name.split_once('#') {
		Some((path, id)) => (path.trim().to_owned(), id.trim().parse().unwrap_or(0)),
		None => (name.trim().to_owned(), 0)
	};
	ProcRef { path, override_id }
}

fn source_at(path: &Path) -> Source {
	Source {
		name: path.file_name().map(|name| name.to_string_lossy().into_owned()),
		path: Some(path.to_string_lossy().into_owned()),
		..Default::default()
	}
}

fn source_named(files: &mut files::WorldFiles, file: &str) -> Source {
	match files.path(file) {
		Ok(path) => source_at(&path),
		Err(shared) => Source {
			name: Some(shared.name),
			..Default::default()
		}
	}
}

fn with_files<T>(files: &Mutex<files::WorldFiles>, out: &Output, use_them: impl FnOnce(&mut files::WorldFiles) -> T) -> T {
	let (used, unreported) = {
		let mut files = files.lock().unwrap();
		let used = use_them(&mut files);
		(used, files.unreported())
	};
	for shared in unreported {
		out.console(shared_text(&shared));
	}
	used
}

pub const SHARED_REMEDY: &str = "Rename one of the files or change how it is included to resolve this.";

fn shared_text(shared: &files::Shared) -> String {
	format!(
		"{}. Breakpoints and source locations are unavailable for these files. {}",
		shared, SHARED_REMEDY
	)
}

pub fn ambiguous_text(name: &str, files: &[String]) -> String {
	format!("{} matches multiple files in the world: {}", name, files.join(", "))
}

fn thread_name(stack: &aux::Stack) -> String {
	let mut name = stack.name.clone();
	if let (Some(file), Some(line)) = (&stack.file, stack.line) {
		let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
		name += &format!("  {}:{}", file, line);
	}
	if stack.sleeping {
		name += ", sleeping";
	}
	name
}

fn unexpected(response: AuxResponse) -> String {
	Adapter::unexpected(&response)
}

fn texts(diagnostics: &[Diagnostic]) -> Vec<String> {
	diagnostics.iter().map(ToString::to_string).collect()
}

impl Asks for Adapter {
	type Error = String;

	fn ask(&mut self, request: &AuxRequest) -> Result<AuxResponse, String> {
		self.request(request)
	}

	fn unexpected(response: &AuxResponse) -> String {
		match response {
			AuxResponse::EvalBusy { message } => message.clone(),
			_ => format!("unexpected debug server response: {:?}", response)
		}
	}
}

fn reloaded_text<'a>(texts: &'a code::Texts, file: &str) -> Option<&'a Option<Vec<String>>> {
	if let Some(text) = texts.get(Path::new(file)) {
		return Some(text);
	}
	let file = std::fs::canonicalize(file).ok()?;
	texts
		.iter()
		.find(|(path, _)| std::fs::canonicalize(path).is_ok_and(|path| path == file))
		.map(|(_, text)| text)
}

#[cfg(test)]
mod tests {
	use std::path::Path;

	use auxtools_protocol::{HitCondition, LogPart, RuntimeFilter};

	use super::{completion_place, hover_refuses, instruction_window, named_proc, parse_address, reloaded_text, runtime_place, shown};

	#[test]
	fn a_reloaded_file_is_found_by_another_spelling_of_its_path() {
		let dir = std::env::temp_dir().join(format!("auxtools-reloaded-{}", std::process::id()));
		std::fs::create_dir_all(dir.join("code")).unwrap();
		std::fs::write(dir.join("code/a.dm"), "").unwrap();
		std::fs::write(dir.join("code/b.dm"), "").unwrap();
		let text = Some(vec!["/proc/a()".to_owned()]);
		let texts = crate::code::Texts::from([(dir.join("code/a.dm"), text.clone())]);
		let spelled = |path: &Path| path.to_string_lossy().into_owned();
		assert_eq!(reloaded_text(&texts, &spelled(&dir.join("code/a.dm"))), Some(&text));
		assert_eq!(reloaded_text(&texts, &spelled(&dir.join("code/../code/a.dm"))), Some(&text));
		assert_eq!(reloaded_text(&texts, &spelled(&dir.join("code/b.dm"))), None);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn a_disconnect_or_terminate_is_known_as_it_is_read() {
		let asks = super::asks_to_leave;
		assert!(asks(
			r#"{"seq":9,"type":"request","command":"disconnect","arguments":{"terminateDebuggee":true}}"#
		));
		assert!(asks(r#"{"command":"disconnect"}"#));
		assert!(asks(r#"{"seq":5,"type":"request","command":"terminate"}"#));
		assert!(!asks(
			r#"{"seq":4,"type":"request","command":"evaluate","arguments":{"expression":"\"disconnect\""}}"#
		));
		assert!(!asks(
			r#"{"seq":6,"type":"request","command":"evaluate","arguments":{"expression":"\"terminate\""}}"#
		));
		assert!(!asks(r#"{"seq":7,"type":"request","command":"continue"}"#));
		assert!(!asks("disconnect"));
		assert!(!asks("terminate"));
	}

	#[test]
	fn missing_arguments_are_empty() {
		assert!(super::arguments::<super::join::JoinArguments>(None).is_ok());
		assert!(super::arguments::<super::join::JoinArguments>(Some(serde_json::Value::Null)).is_ok());
	}

	#[test]
	fn byond_says_where_a_runtime_error_was() {
		assert_eq!(runtime_place("  source file: code/game/mob.dm,42"), Some(("code/game/mob.dm", 42)));
		assert_eq!(runtime_place("  source file: a, b.dm,7\r\n"), Some(("a, b.dm", 7)));
		for other in [
			"runtime error: bad",
			"proc name: fail (/proc/fail)",
			"  source file: mob.dm",
			"source file: mob.dm,x",
			"  usr: null"
		] {
			assert_eq!(runtime_place(other), None, "{}", other);
		}
	}

	#[test]
	fn a_name_is_completed_where_it_starts() {
		fn place(text: &str) -> Option<(&str, Option<&str>, bool)> {
			completion_place(text).map(|place| (&text[place.start..], place.base, place.command))
		}
		assert_eq!(place("hea"), Some(("hea", None, false)));
		assert_eq!(place(""), Some(("", None, false)));
		assert_eq!(place("x + hea"), Some(("hea", None, false)));
		assert_eq!(place("leaf(by, n"), Some(("n", None, false)));
		assert_eq!(place("src."), Some(("", Some("src"), false)));
		assert_eq!(place("src.na"), Some(("na", Some("src"), false)));
		assert_eq!(place("x + src.loc.na"), Some(("na", Some("src.loc"), false)));
		assert_eq!(place("a?.b:c?:d"), Some(("d", Some("a?.b:c"), false)));
		assert_eq!(place("items[2].na"), Some(("na", Some("items[2]"), false)));
		assert_eq!(place("f(x) + items[\"k\"][i + 1].na"), Some(("na", Some("items[\"k\"][i + 1]"), false)));
		assert_eq!(place("items?[1].na"), Some(("na", Some("items?[1]"), false)));
		assert_eq!(place("::registry[k].na"), Some(("na", Some("::registry[k]"), false)));
		assert_eq!(place("::reg"), Some(("reg", Some("global"), false)));
		assert_eq!(place("x + ::count."), Some(("", Some("::count"), false)));
		assert_eq!(place("items[\"slot (left)\"].na"), Some(("na", Some("items[\"slot (left)\"]"), false)));
		assert_eq!(place("items[\"\\\"]\"].na"), Some(("na", Some("items[\"\\\"]\"]"), false)));
		assert_eq!(place("items[f()].na"), Some(("na", Some("items[f()]"), false)));
		assert_eq!(place("#"), Some(("", None, true)));
		assert_eq!(place("#di"), Some(("di", None, true)));
		assert_eq!(place(" #mem"), Some(("mem", None, true)));
	}

	#[test]
	fn nothing_is_completed_where_it_cant_be_known() {
		for text in [
			"get_mob().na",
			"(a).b",
			"items(1].na",
			"\"a \\\" b.",
			"\"text",
			"\"a\" + \"b.",
			"12",
			"x + 3",
			".na",
			"a..b",
			"]."
		] {
			assert_eq!(completion_place(text), None, "{}", text);
		}
	}

	#[test]
	fn a_hover_runs_no_body() {
		for body in ["again:\ngoto again", "var/x\nx", "return n", "n; n", "x\ny"] {
			assert_eq!(hover_refuses(body), Some("hover requires a single expression"), "{:?}", body);
		}
		for code in ["x", "src.n;", "x = 1"] {
			assert_eq!(hover_refuses(code), None, "{:?}", code);
		}
	}

	#[test]
	fn whole_numbers_are_shown_in_hex_when_asked() {
		assert_eq!(shown("42".to_owned(), true), "0x2A");
		assert_eq!(shown("0".to_owned(), true), "0x0");
		assert_eq!(shown("-255".to_owned(), true), "-0xFF");
		assert_eq!(shown("16777216".to_owned(), true), "0x1000000");
		assert_eq!(shown("42".to_owned(), false), "42");
		for other in ["1.5", "\"42\"", "null", "/list {len = 3}", "inf"] {
			assert_eq!(shown(other.to_owned(), true), other);
		}
	}

	#[test]
	fn a_log_message_is_text_with_expressions_in_braces() {
		let text = |text: &str| LogPart::Text(text.to_owned());
		let expr = |text: &str| LogPart::Expr(text.to_owned());
		assert_eq!(LogPart::parse("plain"), [text("plain")]);
		assert_eq!(LogPart::parse(""), []);
		assert_eq!(LogPart::parse("{x}"), [expr("x")]);
		assert_eq!(LogPart::parse("x is {x}, y is { y + 1 }!"), [
			text("x is "),
			expr("x"),
			text(", y is "),
			expr("y + 1"),
			text("!")
		]);
		assert_eq!(LogPart::parse("{a}{b}"), [expr("a"), expr("b")]);
	}

	#[test]
	fn braces_in_an_expression_are_its_own() {
		let text = |text: &str| LogPart::Text(text.to_owned());
		let expr = |text: &str| LogPart::Expr(text.to_owned());
		assert_eq!(LogPart::parse("{alist(\"a\" = 1)}"), [expr("alist(\"a\" = 1)")]);
		assert_eq!(LogPart::parse("{\"}\"} after"), [expr("\"}\""), text(" after")]);
		assert_eq!(LogPart::parse("{\"a \\\" } b\"}"), [expr("\"a \\\" } b\"")]);
		assert_eq!(LogPart::parse("{a {b} c}"), [expr("a {b} c")]);
	}

	#[test]
	fn doubled_braces_are_literal() {
		let text = |text: &str| LogPart::Text(text.to_owned());
		let expr = |text: &str| LogPart::Expr(text.to_owned());
		assert_eq!(LogPart::parse("{{x}}"), [text("{x}")]);
		assert_eq!(LogPart::parse("{{\"a\": {a}}}"), [text("{\"a\": "), expr("a"), text("}")]);
		assert_eq!(LogPart::parse("{list(1) ~= list(1)}}}"), [expr("list(1) ~= list(1)"), text("}")]);
		assert_eq!(LogPart::parse("{a {{b}} c}"), [expr("a {{b}} c")]);
	}

	#[test]
	fn a_brace_that_is_never_closed_is_text() {
		let text = |text: &str| LogPart::Text(text.to_owned());
		let expr = |text: &str| LogPart::Expr(text.to_owned());
		assert_eq!(LogPart::parse("{x"), [text("{x")]);
		assert_eq!(LogPart::parse("{x} and {y"), [expr("x"), text(" and {y")]);
		assert_eq!(LogPart::parse("} {"), [text("} {")]);
	}

	#[test]
	fn a_hit_count_is_a_number_or_one_after_a_sign() {
		for (text, expected) in [
			("5", HitCondition::AtLeast(5)),
			(" 5 ", HitCondition::AtLeast(5)),
			(">= 5", HitCondition::AtLeast(5)),
			(">=5", HitCondition::AtLeast(5)),
			("> 5", HitCondition::More(5)),
			("== 5", HitCondition::Equal(5)),
			("=5", HitCondition::Equal(5)),
			("< 5", HitCondition::Less(5)),
			("<= 5", HitCondition::AtMost(5)),
			("% 5", HitCondition::Every(5)),
			("%5", HitCondition::Every(5))
		] {
			assert_eq!(HitCondition::parse(text), Ok(expected), "{:?}", text);
		}
		for text in ["", "five", "5 times", "-1", "% 0", "=> 5", "5 5", "> ", "1.5"] {
			assert!(HitCondition::parse(text).is_err(), "{:?}", text);
		}
	}

	#[test]
	fn a_hit_count_takes_the_hits_it_says() {
		let taken = |hit: HitCondition| -> Vec<u32> { (1..=8).filter(|&n| hit.takes(n)).collect() };
		assert_eq!(taken(HitCondition::AtLeast(6)), [6, 7, 8]);
		assert_eq!(taken(HitCondition::More(6)), [7, 8]);
		assert_eq!(taken(HitCondition::Equal(3)), [3]);
		assert_eq!(taken(HitCondition::Less(3)), [1, 2]);
		assert_eq!(taken(HitCondition::AtMost(3)), [1, 2, 3]);
		assert_eq!(taken(HitCondition::Every(3)), [3, 6]);
		assert_eq!(taken(HitCondition::Every(1)), [1, 2, 3, 4, 5, 6, 7, 8]);
	}

	#[test]
	fn a_runtime_filter_with_nothing_in_it_takes_every_error() {
		for condition in ["", "  ", ",", "!", " , ! , "] {
			let filter = RuntimeFilter::parse(condition);
			assert_eq!(filter, RuntimeFilter::default(), "{:?}", condition);
			assert!(filter.takes("Division by zero"));
		}
	}

	#[test]
	fn a_runtime_filter_takes_errors_with_one_of_its_texts() {
		let filter = RuntimeFilter::parse("bounds, Division");
		assert!(filter.takes("list index out of bounds"));
		assert!(filter.takes("division by zero"));
		assert!(!filter.takes("cannot read from list"));
	}

	#[test]
	fn a_runtime_filter_leaves_out_errors_with_text_after_a_bang() {
		let filter = RuntimeFilter::parse("!libdreamluau, ! rust_g ");
		assert!(filter.takes("list index out of bounds"));
		assert!(!filter.takes("Could not find LibDreamLuau.so"));
		assert!(!filter.takes("rust_g: bad call"));
		let filter = RuntimeFilter::parse("list, !bounds");
		assert!(filter.takes("cannot read from list"));
		assert!(!filter.takes("list index out of bounds"));
		assert!(!filter.takes("Division by zero"));
	}

	#[test]
	fn a_function_breakpoint_names_a_proc() {
		let proc = named_proc("/mob/proc/Login");
		assert_eq!((proc.path.as_str(), proc.override_id), ("/mob/proc/Login", 0));
		let proc = named_proc("  /proc/leaf ");
		assert_eq!((proc.path.as_str(), proc.override_id), ("/proc/leaf", 0));
	}

	#[test]
	fn a_function_breakpoint_names_a_definition() {
		let proc = named_proc("/mob/Login#2");
		assert_eq!((proc.path.as_str(), proc.override_id), ("/mob/Login", 2));
		let proc = named_proc("/mob/Login # 1 ");
		assert_eq!((proc.path.as_str(), proc.override_id), ("/mob/Login", 1));
	}

	#[test]
	fn a_definition_that_isnt_a_number_is_the_first() {
		let proc = named_proc("/mob/Login#last");
		assert_eq!((proc.path.as_str(), proc.override_id), ("/mob/Login", 0));
	}

	fn three() -> Vec<auxtools_protocol::BytecodeInstruction> {
		[(0, 2), (2, 1), (3, 3)]
			.into_iter()
			.map(|(offset_words, length)| auxtools_protocol::BytecodeInstruction {
				offset_words,
				words: vec![0; length],
				text: "x".to_owned(),
				line: None
			})
			.collect()
	}

	#[test]
	fn an_address_is_the_proc_its_code_and_the_offset() {
		use super::address_text;
		use auxtools_protocol::{address, address_with_offset, from_address, shift_address, CodeRef, MAX_INSTRUCTION_ADDRESS, MAX_OLD_CODE};
		let code = CodeRef { proc: 0x2a, old: 3 };
		let packed = 0x0000_002a_0000_0003_0010u128;
		assert_eq!(address(code, 0x10), packed);
		assert_eq!(from_address(packed), (code, 0x10));
		assert_eq!(address_text(packed), "0x0000002A000000030010");
		assert_eq!(parse_address("0x0000002A000000030010"), Some(packed));
		assert_eq!(parse_address(" 0X0000002a000000030010 "), Some(packed));
		assert_eq!(parse_address("16"), Some(16));
		assert_eq!(parse_address("nowhere"), None);
		assert_eq!(parse_address("0x100000000000000000000"), None);

		for proc in [0, 0x2a, u32::MAX] {
			for old in [0, 1, 65_534, 65_535, 65_536, MAX_OLD_CODE] {
				for offset in [0, 1, u16::MAX] {
					let code = CodeRef { proc, old };
					let encoded = address(code, offset);
					assert!(encoded <= MAX_INSTRUCTION_ADDRESS);
					let text = address_text(encoded);
					assert_eq!(text.len(), 22);
					assert_eq!(parse_address(&text), Some(encoded));
					assert_eq!(from_address(encoded), (code, offset));
				}
			}
		}

		assert_eq!(address_with_offset(packed, 0x22), address(code, 0x22));
		assert_eq!(shift_address(0, -1), MAX_INSTRUCTION_ADDRESS);
		assert_eq!(shift_address(MAX_INSTRUCTION_ADDRESS, 1), 0);
		assert_eq!(shift_address(packed, -0x10), address(code, 0));
		assert_eq!(shift_address(packed, 0x05), address(code, 0x15));
	}

	#[test]
	fn a_window_has_as_many_places_as_asked_for_in_order() {
		use auxtools_protocol::{address, shift_address, CodeRef};
		let code = CodeRef { proc: 7, old: 0 };
		let start = address(code, 0);
		let listed = three();
		let window = instruction_window(start + 2, code, 2, &listed, -3, 6);
		assert_eq!(window, [Err(start - 2), Err(start - 1), Ok(0), Ok(1), Ok(2), Err(start + 6)]);
		assert_eq!(instruction_window(start + 1, code, 1, &listed, 0, 2), [Ok(0), Ok(1)]);
		assert_eq!(instruction_window(start + 7, code, 7, &listed, -2, 3), [
			Ok(2),
			Err(start + 6),
			Err(start + 7)
		]);
		assert_eq!(instruction_window(100, code, 100, &[], -1, 3), [Err(99), Err(100), Err(101)]);

		let high_empty = instruction_window(100, code, 100, &[], i64::MAX, 2);
		assert_eq!(high_empty, [
			Err(shift_address(100, i128::from(i64::MAX))),
			Err(shift_address(100, i128::from(i64::MAX) + 1))
		]);
		let high_listed = instruction_window(start + 2, code, 2, &listed, i64::MAX, 2);
		assert_eq!(high_listed, [
			Err(shift_address(start, 6 + (1 + i128::from(i64::MAX)) - 3)),
			Err(shift_address(start, 6 + (1 + i128::from(i64::MAX) + 1) - 3))
		]);
		let low_listed = instruction_window(start, code, 0, &listed, i64::MIN, 2);
		assert_eq!(low_listed, [
			Err(shift_address(start, i128::from(i64::MIN))),
			Err(shift_address(start, i128::from(i64::MIN) + 1))
		]);
	}
}

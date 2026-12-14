use super::*;

const EXIT_GRACE: Duration = Duration::from_secs(5);
const TERMINATE_GRACE: Duration = Duration::from_secs(5);
const EXIT_INTERVAL: Duration = Duration::from_millis(100);
const REBOOT_PATIENCE: Duration = Duration::from_secs(60);

#[derive(serde::Serialize)]
struct UnavailableEvent<'a> {
	reason: &'a str,
	detached: bool
}

impl Event for UnavailableEvent<'_> {
	const EVENT: &'static str = "auxtoolsUnavailable";
}

#[derive(Deserialize)]
pub(super) struct RestartArguments {
	arguments: Option<Value>
}

pub(super) struct Prepared {
	program: PathBuf,
	server: Server,
	dmb: PathBuf,
	dme: Option<PathBuf>,
	library: PathBuf,
	args: Vec<String>
}

impl Prepared {
	fn of(args: &LaunchArguments) -> Result<Self, String> {
		let dme = args.dme.clone().or_else(|| args.dmb.as_ref().map(|dmb| dmb.with_extension("dme")));
		let dmb = args
			.dmb
			.clone()
			.or_else(|| args.dme.as_ref().map(|dme| dme.with_extension("dmb")))
			.ok_or("specify dme or dmb to select a world")?;

		let bin = byond::bin_dir(args.byond_path.as_deref())?;
		let server = args.server.unwrap_or_else(Server::default_for_platform);
		let program = bin.join(server.program());
		if !program.is_file() {
			return Err(format!("{} was not found in {}", server.program(), bin.display()));
		}
		if !dmb.is_file() {
			return Err(format!("file not found: {}", dmb.display()));
		}
		let library = match &args.debug_library {
			Some(library) => library.clone(),
			None => default_library()?
		};
		if args.port.is_some() && server == Server::DreamSeeker && cfg!(windows) {
			return Err("port cannot be used with DreamSeeker. Set server to dreamdaemon.".to_owned());
		}
		let mut game_args: Vec<String> = args.port.iter().map(u16::to_string).collect();
		game_args.extend(args.args.clone().unwrap_or_else(|| default_args(server)));
		Ok(Self {
			program,
			server,
			dmb,
			dme,
			library,
			args: game_args
		})
	}
}

pub enum Ask {
	Launch(CommandLine),
	Stop,
	Kill
}

pub struct CommandLine {
	pub dmb: PathBuf,
	pub dme: Option<PathBuf>,
	pub server: Option<Server>,
	pub port: Option<u16>,
	pub hot_reload: bool,
	pub defines: Vec<String>,
	pub byond: Option<PathBuf>,
	pub args: Vec<String>,
	pub coverage: bool
}

impl From<CommandLine> for LaunchArguments {
	fn from(line: CommandLine) -> Self {
		Self {
			no_debug: true,
			dme: line.dme,
			dmb: Some(line.dmb),
			server: line.server,
			byond_path: line.byond,
			defines: line.defines,
			build_flags: vec![],
			hot_reload: line.hot_reload,
			port: line.port,
			args: Some(line.args),
			env: HashMap::new(),
			debug_library: None,
			sleeping_threads: None,
			coverage: line.coverage
		}
	}
}

#[derive(Default)]
pub(super) struct Lifecycle {
	pub(super) pid: Option<u32>,
	pub(super) game: Option<Game>,
	pub(super) launched: Option<LaunchArguments>,
	pub(super) configured_flags: Vec<String>,
	pub(super) relaunching: Option<(LaunchArguments, Prepared)>,
	pub(super) generation: u64,
	pub(super) rebooting: bool,
	pub(super) shutting_down: bool,
	pub(super) ending: bool,
	pub(super) unavailable: bool,
	pub(super) waiting_for_code: bool,
	pub(super) configured: bool,
	pub(super) startup: Startup
}

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Startup {
	#[default]
	Starting,
	Initialized,
	Configured,
	Ready
}

impl Adapter {
	pub(super) fn launch(&mut self, args: LaunchArguments) -> Handled {
		if self.world.pid.is_some() {
			return Err("a world is already running".to_owned());
		}
		let prepared = Prepared::of(&args)?;
		self.world.configured_flags = args.build_flags.clone();
		self.start(args, prepared)?;
		Ok(Value::Null)
	}

	pub(super) fn start(&mut self, args: LaunchArguments, prepared: Prepared) -> Result<(), String> {
		self.debugging = !args.no_debug;
		self.sleeping_threads = args.sleeping_threads.unwrap_or(aux::DEFAULT_SLEEPING_STACKS);
		let same_code = self.world.launched.as_ref().is_some_and(|old| {
			(
				&old.dme,
				&old.dmb,
				&old.defines,
				&old.build_flags,
				old.hot_reload,
				&old.byond_path,
				old.no_debug
			) == (
				&args.dme,
				&args.dmb,
				&args.defines,
				&args.build_flags,
				args.hot_reload,
				&args.byond_path,
				args.no_debug
			)
		});
		if !same_code {
			self.drop_code();
			self.macros = None;
			self.code_read = false;
			self.watching = false;
			self.code_settings = Some(CodeSettings {
				dme: prepared.dme.clone().filter(|dme| dme.is_file()),
				defines: all_defines(&args),
				hot_reload: args.hot_reload
			});
			self.wanted_defines = None;
		}

		let warned = self.world.launched.as_ref().is_some_and(|old| old.server == args.server);
		if !prepared.server.passes_on_output() && !warned {
			let note = format!(
				"World output appears in the {} window and is not captured. Use the dreamdaemon server (dd.exe) to capture it.",
				prepared.program.file_name().unwrap_or(prepared.program.as_os_str()).to_string_lossy()
			);
			self.out.console(&note);
			self.journal_output(vec![note]);
		}
		let launch = Launch {
			program: prepared.program,
			dmb: &prepared.dmb,
			args: &prepared.args,
			env: &args.env,
			debug: Some((prepared.library, self.debugging || args.hot_reload || args.coverage))
		};
		let (out, inputs, files) = (self.out.clone(), self.inputs.clone(), self.files.clone());
		let batch = journal::batch_output(self.inputs.clone());
		let game = Game::start(
			launch,
			move |category, line| {
				if category != "console" {
					let _ = batch.send(line.trim_end_matches(['\r', '\n']).to_owned());
				}
				match runtime_place(&line) {
					Some((file, number)) => {
						let source = with_files(&files, &out, |files| source_named(files, file));
						out.output_event(OutputEvent {
							category: Some(category.to_owned()),
							source: Some(source),
							line: Some(number),
							output: line,
							..Default::default()
						});
					}
					None => out.output(category, line)
				}
			},
			move |code| {
				let _ = inputs.send(Input::GameExited(code));
			}
		)?;
		self.world.pid = Some(game.pid());
		self.world.game = Some(game);
		self.world.launched = Some(args);
		self.out.process(dap::ProcessEvent {
			name: prepared.dmb.to_string_lossy().into_owned(),
			systemProcessId: self.world.pid.unwrap_or_default(),
			isLocalProcess: true,
			startMethod: "launch".to_owned()
		});
		self.progress_start(STARTING, "Starting the world".to_owned());
		self.started(None);
		Ok(())
	}

	pub(super) fn attach(&mut self, args: AttachArguments) -> Handled {
		if self.world.pid.is_some() {
			return Err("a world is already running".to_owned());
		}
		let pid = match &args.process_id {
			Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
			Value::String(s) => s.trim().parse().ok(),
			_ => None
		}
		.ok_or("specify processId to attach")?;
		if !local::alive(pid) {
			return Err(format!("process not found: {}", pid));
		}
		let stream = local::connect(pid).map_err(|e| format!("cannot connect to process {}: {}", pid, e))?;

		self.sleeping_threads = args.sleeping_threads.unwrap_or(aux::DEFAULT_SLEEPING_STACKS);
		self.code_settings = Some(CodeSettings {
			dme: args.dme,
			defines: args.defines,
			hot_reload: args.hot_reload
		});
		self.world.pid = Some(pid);
		self.out.console(format!("Attaching to process {}", pid));
		self.out.process(dap::ProcessEvent {
			name: format!("process {}", pid),
			systemProcessId: pid,
			isLocalProcess: true,
			startMethod: "attach".to_owned()
		});
		self.started(Some(stream));
		Ok(Value::Null)
	}

	pub(super) fn started(&mut self, stream: Option<Stream>) {
		if !self.debugging && self.world.startup == Startup::Starting {
			self.world.startup = Startup::Initialized;
			self.out.event(InitializedEvent);
		}
		match stream {
			Some(stream) => {
				self.world.generation += 1;
				self.cancel_stale_evaluation("evaluation canceled: the world restarted");
				let _ = self.inputs.send(Input::Connected {
					generation: self.world.generation,
					stream
				});
			}
			None => self.connect()
		}
	}

	pub(super) fn connect(&mut self) {
		let Some(pid) = self.world.pid.filter(|_| !self.world.unavailable) else {
			return;
		};
		self.world.generation += 1;
		self.cancel_stale_evaluation("evaluation canceled: the world restarted");
		let generation = self.world.generation;
		let inputs = self.inputs.clone();
		let launched = self.world.game.is_some();
		std::thread::Builder::new()
			.name("connect".to_owned())
			.spawn(move || match when_listening(pid, None, local::connect) {
				Ok(stream) => {
					let _ = inputs.send(Input::Connected { generation, stream });
				}
				Err(_) if launched => {}
				Err(_) => {
					let _ = inputs.send(Input::ProcessGone);
				}
			})
			.expect("could not start a thread");
	}

	pub(super) fn connected(&mut self, stream: Stream) {
		self.cancel_stale_evaluation("evaluation canceled: the world restarted");
		self.world.configured = false;
		self.progress_end(STARTING);
		self.progress_end(RESTARTING);
		let debuggee = Debuggee::new(
			stream,
			self.world.generation,
			self.debugging,
			self.out.clone(),
			self.inputs.clone(),
			self.last_error.clone(),
			self.set.clone()
		);
		match debuggee {
			Ok(debuggee) => self.debuggee = Some(debuggee),
			Err(e) => {
				self.out.console(format!("Debug server connection failed: {}", e));
				return;
			}
		}
		self.set.lock().unwrap().clear();
		self.removed_by_reload.clear();
		self.refused_breakpoint_places.clear();
		self.relocated.clear();
		self.watches_lost();

		if self.leaving.load(Ordering::Relaxed) {
			return;
		}
		let byond = match self.request(&AuxRequest::ByondVersion) {
			Ok(AuxResponse::ByondVersion { version, build }) => (version, build),
			_ => return
		};
		if self.leaving.load(Ordering::Relaxed) {
			return;
		}
		self.world.shutting_down = false;
		self.world.rebooting = false;
		self.record_coverage();
		self.send_output();
		let passive_refreshed = self.refresh_passive_macros(byond);
		self.give_macros();
		self.give_passive_globals();
		self.follow_reloads();
		if !self.debugging {
			let _ = self.ack(&AuxRequest::Watcher);
		}
		if self.stddef.is_none() {
			if let Ok(AuxResponse::StdDef(Some(text))) = self.request(&AuxRequest::StdDef) {
				self.stddef = Some(Stddef::new(text));
			}
		}

		let reloads = match &self.code_settings {
			Some(settings) => settings.hot_reload,
			None => self.hot_reload && self.code.is_some()
		};
		if reloads && !self.claim_reloads() {
			match &mut self.code_settings {
				Some(settings) => settings.hot_reload = false,
				None => {
					self.hot_reload = false;
					self.drop_code();
				}
			}
		}

		match self.code_settings.take() {
			Some(settings) => self.start_code(settings, byond),
			None => {
				self.world_files(files::WorldFiles::forget);
				self.out.console("Reconnected to the world");
			}
		}
		let wait_for_macros = self.world.startup != Startup::Starting
			&& self.macros_pending
			&& (self.debugging || !self.hot_reload || self.has_pending_macro_breakpoints());
		self.world.waiting_for_code = match &self.code {
			Some(code) => {
				let world = self.world.generation;
				code.send(code::Command::Connected { byond, world }).is_ok() && (self.code_read || wait_for_macros)
			}
			None => passive_refreshed || wait_for_macros
		};
		if !self.world.waiting_for_code {
			self.ready();
		}
	}

	fn record_coverage(&mut self) {
		if !self.world.launched.as_ref().is_some_and(|launched| launched.coverage) {
			return;
		}
		if let Ok(AuxResponse::Coverage(Err(why))) = self.request(&AuxRequest::Coverage) {
			self.out.console(format!("Coverage disabled: {}", why));
		}
	}

	pub(super) fn claim_reloads(&mut self) -> bool {
		let who = match self.world.game {
			Some(_) => format!("the launcher (PID {})", std::process::id()),
			None => format!("another debugger session (PID {})", std::process::id())
		};
		match self.request(&AuxRequest::Reloader { who }) {
			Ok(AuxResponse::Reloader(Err(why))) => {
				self.out.console(format!("Hot reload disabled: {}", why));
				self.reload_state("off", Some(why));
				false
			}
			_ => true
		}
	}

	pub(super) fn configuration_done(&mut self) -> Handled {
		if self.debugging && self.debuggee.is_some() {
			self.catch_runtimes()?;
			self.ack(&AuxRequest::Configured)?;
			self.world.configured = true;
			self.catch_up_on_pause();
			self.announce_world();
			return Ok(Value::Null);
		}
		self.catch_up_on_pause();
		Ok(Value::Null)
	}

	pub(super) fn ready(&mut self) {
		if self.world.startup == Startup::Starting {
			self.world.startup = Startup::Initialized;
			self.out.event(InitializedEvent);
			return;
		}
		self.configure();
	}

	pub(super) fn configure(&mut self) {
		if self.leaving.load(Ordering::Relaxed) {
			return;
		}
		if self.debugging {
			let _ = self.catch_runtimes();
			let files: Vec<String> = self.breakpoints.keys().filter(|file| !self.deferred.contains(*file)).cloned().collect();
			for file in files {
				if self.runs_built(&file) {
					let breakpoints = Self::waiting_for_the_world(&self.breakpoints[&file]);
					self.tell(breakpoints, false);
					self.waiting.insert(file);
					continue;
				}
				let (breakpoints, _) = self.apply_breakpoints(&file);
				self.tell(breakpoints, false);
			}
			let (breakpoints, _) = self.apply_function_breakpoints();
			self.tell(breakpoints, false);
			self.rewatch();
			let _ = self.apply_instruction_breakpoints();
		}
		let _ = self.ack(&AuxRequest::Configured);
		self.world.configured = self.debugging && self.debuggee.is_some();
		self.catch_up_on_pause();
		self.world.startup = self.world.startup.max(Startup::Configured);
		self.announce_world();
		self.say_ready();
	}

	pub(super) fn say_ready(&mut self) {
		if self.world.startup == Startup::Configured && ((self.code.is_none() && !self.macros_pending) || self.watching) {
			self.world.startup = Startup::Ready;
			self.out.ready();
		}
	}

	pub(super) fn catch_up_on_pause(&mut self) {
		if self.debugging && !self.leaving.load(Ordering::Relaxed) {
			let leaving = self.leaving.clone();
			if let Some(debuggee) = &mut self.debuggee {
				let _ = debuggee.catch_up_on_pause(Some(&leaving));
			}
		}
	}

	pub(super) fn connection_closed(&mut self, generation: u64, reason: &str) {
		if self.debuggee.as_ref().is_none_or(|d| d.generation != generation) {
			return;
		}
		self.world.configured = false;
		self.cancel_pending_evaluation("evaluation canceled: the connection closed");
		if let Some(mut debuggee) = self.debuggee.take() {
			debuggee.gone();
		}
		self.world.waiting_for_code = false;
		self.set.lock().unwrap().clear();
		if self.world.relaunching.is_some() {
			self.profile_ended(profile::ProfileEnd::Restarted);
		} else if self.world.ending {
			self.profile_stopped_with_the_world();
		} else if self.world.shutting_down {
			self.profile_ended(profile::ProfileEnd::ShutDown);
		} else if self.world.rebooting {
			self.profile_ended(profile::ProfileEnd::Rebooted);
		} else {
			self.profile_ended(profile::ProfileEnd::Disconnected);
		}

		if self.world.pid.is_some() && !self.world.ending && !self.outliving_its_world() {
			if !self.world.shutting_down && !self.world.rebooting {
				self.out.console(format!("Waiting to reconnect: {}", reason));
				self.progress_start(RESTARTING, "Waiting to reconnect".to_owned());
			}
			self.connect();
		}
	}

	pub(super) fn debugger_unavailable(&mut self, generation: u64, reason: &str) {
		if self.debuggee.as_ref().is_none_or(|d| d.generation != generation) {
			return;
		}
		self.world.configured = false;
		self.cancel_pending_evaluation("evaluation canceled: debugger initialization failed");
		if let Some(mut debuggee) = self.debuggee.take() {
			debuggee.gone();
		}
		self.world.unavailable = true;
		self.world.waiting_for_code = false;
		self.set.lock().unwrap().clear();
		self.progress_end(STARTING);
		self.progress_end(RESTARTING);
		let process = self.world_process().unwrap_or_default();
		self.out
			.console(format!("Debugger initialization failed for process {}: {}", process, reason));
		let detached = self.world.game.is_none();
		self.out.event(UnavailableEvent { reason, detached });
		if detached {
			self.out.console("The world is running without debugging. Detaching from this session.");
			self.world.pid = None;
			self.out.event(TerminatedEvent::default());
			return;
		}
		self.out
			.console("The world is running without debugging or hot reload. Stop the session (or press Ctrl+C) to terminate it.");
		if self.world.startup == Startup::Starting {
			self.world.startup = Startup::Initialized;
			self.out.event(InitializedEvent);
		}
		self.out.unavailable(reason);
	}

	pub(super) fn disconnect(&mut self, terminate: Option<bool>) {
		self.world.configured = false;
		self.cancel_pending_evaluation("evaluation canceled: debugger disconnected");
		if let Some(debuggee) = &mut self.debuggee {
			debuggee.leave();
		}
		self.debuggee = None;
		if terminate == Some(false) && self.world.game.is_some() {
			self.out
				.console("Terminating the world launched by this session. Attach to an existing world to leave it running on disconnect.");
		}
		if terminate.unwrap_or(false) || self.world.game.is_some() {
			if let Some(process) = self.world_process() {
				self.out.console(format!("Terminating world process {}", process));
				self.kill_world();
			}
		}
		self.world.pid = None;
		self.world.generation += 1;
	}

	pub(super) fn world_process(&self) -> Option<u32> {
		self.world.game.as_ref().map(Game::pid).or(self.world.pid)
	}

	pub(super) fn kill_world(&mut self) {
		if let Some(game) = &self.world.game {
			game.kill();
		} else if let Some(pid) = self.world.pid {
			local::kill(pid);
		}
	}

	pub(super) fn terminate(&mut self) -> Handled {
		self.cancel_pending_evaluation("evaluation canceled: the world is stopping");
		let Some(process) = self.world_process() else {
			return Ok(Value::Null);
		};
		if self.world.ending {
			if self.world.relaunching.take().is_some() {
				self.progress_end(RESTARTING);
				self.out.console("Restart canceled: the world is stopping");
			}
			return Ok(Value::Null);
		}
		self.world.ending = true;
		let asked = self.debuggee.as_mut().is_some_and(|debuggee| debuggee.end(Ending::Stop).is_ok());
		if asked {
			self.out.console("Stopping the world");
			let inputs = self.inputs.clone();
			let launched = self.world.game.is_some();
			std::thread::spawn(move || {
				let deadline = std::time::Instant::now() + local::test_patience(TERMINATE_GRACE);
				let mut overdue = false;
				while launched || local::alive(process) {
					if !overdue && std::time::Instant::now() >= deadline {
						overdue = true;
						if inputs.send(Input::TerminateOverdue { process }).is_err() || launched {
							return;
						}
					}
					std::thread::sleep(EXIT_INTERVAL);
				}
				let _ = inputs.send(Input::ProcessGone);
			});
		} else if self.world.unavailable {
			self.out.console(format!(
				"Cannot call world.Del() without the debug server. Terminating process {}.",
				process
			));
			self.kill_world();
		} else {
			self.out.console(format!("Debug server disconnected. Terminating process {}.", process));
			self.kill_world();
		}
		Ok(Value::Null)
	}

	pub(super) fn restart(&mut self, args: RestartArguments) -> Handled {
		if self.world.ending {
			return Err("the world is already stopping".to_owned());
		}
		let Some(launched) = self.world.launched.clone() else {
			return self.reboot();
		};
		let mut wanted = match args.arguments {
			Some(config) => arguments::<LaunchArguments>(Some(config))?,
			None => launched.clone()
		};
		if wanted.build_flags == self.world.configured_flags {
			wanted.build_flags = launched.build_flags.clone();
		} else {
			self.world.configured_flags = wanted.build_flags.clone();
		}
		if wanted == launched && self.debuggee.is_some() && !self.world.unavailable {
			return self.reboot();
		}
		let prepared = Prepared::of(&wanted)?;
		self.world.relaunching = Some((wanted, prepared));
		self.progress_start(RESTARTING, "Restarting the world".to_owned());
		self.terminate()
	}

	pub(super) fn reboot(&mut self) -> Handled {
		if self.world.ending {
			return Err("the world is already stopping".to_owned());
		}
		self.cancel_pending_evaluation("evaluation canceled: the world is rebooting");
		self.debuggee()?.end(Ending::Reboot)?;
		self.world.rebooting = true;
		self.out.console("Rebooting the world");
		self.progress_start(RESTARTING, "Rebooting the world".to_owned());
		let (inputs, generation) = (self.inputs.clone(), self.debuggee()?.generation);
		std::thread::spawn(move || {
			std::thread::sleep(REBOOT_PATIENCE);
			let _ = inputs.send(Input::RebootOverdue { generation });
		});
		Ok(Value::Null)
	}

	pub(super) fn reboot_overdue(&mut self, generation: u64) {
		if self.world.rebooting && self.debuggee.as_ref().is_some_and(|d| d.generation == generation) {
			self.world.rebooting = false;
			self.progress_end(RESTARTING);
			self.out
				.console(format!("The world has not rebooted after {} seconds.", REBOOT_PATIENCE.as_secs()));
		}
	}

	pub(super) fn relaunched(&mut self, args: LaunchArguments, prepared: Prepared) {
		self.world.configured = false;
		self.cancel_pending_evaluation("evaluation canceled: the world restarted");
		if let Some(mut debuggee) = self.debuggee.take() {
			debuggee.gone();
		}
		self.profile_ended(profile::ProfileEnd::Restarted);
		self.joined.world_ended();
		self.world.pid = None;
		self.world.ending = false;
		self.world.unavailable = false;
		self.world.shutting_down = false;
		self.world.waiting_for_code = false;
		self.set.lock().unwrap().clear();
		self.stddef = None;
		if let Err(e) = self.start(args, prepared) {
			self.out.console(format!("Could not restart the world: {}", e));
			self.ended(-1);
		}
	}

	pub(super) fn asked(&mut self, ask: Ask) -> bool {
		match ask {
			Ask::Launch(line) => {
				if let Err(e) = self.launch(line.into()) {
					self.out.launch_failed(e);
				}
			}
			Ask::Stop => {
				let _ = self.terminate();
			}
			Ask::Kill => {
				self.disconnect(Some(true));
				return false;
			}
		}
		true
	}

	pub(super) fn game_exited(&mut self, code: Option<i32>) {
		self.world.game = None;
		if let Some((args, prepared)) = self.world.relaunching.take() {
			self.relaunched(args, prepared);
			return;
		}
		match code {
			Some(code) => self.out.console(format!("The world exited with code {}", code)),
			None => self.out.console("The world exited without an exit code")
		}
		self.ended(code.unwrap_or(-1));
	}

	const fn outliving_its_world(&self) -> bool {
		self.world.shutting_down && self.world.game.is_some()
	}

	pub(super) fn world_shutting_down(&mut self) {
		self.world.shutting_down = true;
		if self.world.ending || !self.outliving_its_world() {
			return;
		}
		let Some(process) = self.world_process() else {
			return;
		};
		let inputs = self.inputs.clone();
		std::thread::spawn(move || {
			std::thread::sleep(local::test_patience(TERMINATE_GRACE));
			let _ = inputs.send(Input::ExitOverdue { process });
		});
	}

	pub(super) fn exit_overdue(&mut self, process: u32) {
		if self.outliving_its_world() && self.world_process() == Some(process) {
			self.out.console(format!(
				"The world shut down, but its process is still running after {} seconds. Terminating process {}.",
				local::test_patience(TERMINATE_GRACE).as_secs(),
				process
			));
			self.kill_world();
		}
	}

	pub(super) fn terminate_overdue(&mut self, process: u32) {
		if self.world.ending && self.world_process() == Some(process) {
			self.out.console(format!(
				"Shutdown timed out after {} seconds. Terminating process {}.",
				local::test_patience(TERMINATE_GRACE).as_secs(),
				process
			));
			self.kill_world();
		}
	}

	pub(super) fn process_gone(&mut self) {
		if self.world.game.is_none() {
			self.out.console("The world process exited");
			self.ended(0);
		}
	}

	pub(super) fn ended(&mut self, exit_code: i32) {
		self.world.configured = false;
		self.cancel_pending_evaluation("evaluation canceled: the world ended");
		self.world.pid = None;
		self.joined.world_ended();
		if let Some(mut debuggee) = self.debuggee.take() {
			debuggee.gone();
		}
		self.code = None;
		for id in std::mem::take(&mut self.progress) {
			self.out.event(dap::ProgressEnd { progressId: id.to_owned() });
		}
		self.out.event(TerminatedEvent::default());
		self.out.exited(exit_code);

		let inputs = self.inputs.clone();
		std::thread::spawn(move || {
			std::thread::sleep(EXIT_GRACE);
			let _ = inputs.send(Input::Quit);
		});
	}
}

pub fn default_args(server: Server) -> Vec<String> {
	match server {
		Server::DreamDaemonGui if cfg!(windows) => vec!["-trusted".to_owned(), "-close".to_owned()],
		_ => vec!["-trusted".to_owned()]
	}
}

pub(super) fn default_library() -> Result<PathBuf, String> {
	let name = if cfg!(windows) { "debug_server.dll" } else { "libdebug_server.so" };
	let exe = std::env::current_exe().map_err(|e| e.to_string())?;
	let library = exe.parent().map(|dir| dir.join(name)).unwrap_or_else(|| Path::new(name).to_owned());
	if !library.is_file() {
		return Err(format!(
			"debug library not found at {}. Place the library there, or set debugLibrary in VS Code.",
			library.display()
		));
	}
	Ok(library)
}

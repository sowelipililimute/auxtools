use std::{
	io,
	ops::ControlFlow,
	path::{Path, PathBuf},
	time::{Duration, Instant}
};

use auxtools_cli::{
	client::{when_listening, Client, Listener, NotListening},
	local
};
use auxtools_protocol::*;

use super::{input::Input, plural, run::Expect, Repl, Tone};
use crate::cli::{args, launch, Failure, Result, World};

const REBOOT_PATIENCE: Duration = Duration::from_secs(180);

pub struct Attached {
	pub world: World,
	pub pid: u32,
	pub name: String,
	pub dmb: Option<PathBuf>,
	pub root: Option<PathBuf>,
	pub byond: Option<(u32, u32)>,
	pub load: u32,
	pub paused: Option<Stop>,
	pub ours: bool,
	pub resumed_after: u64,
	pub expect: Expect,
	pub thread: u32,
	pub frame: u32,
	pub reconnecting: Option<Instant>,
	pub shutting_down: bool,
	pub leaving: bool,
	pub following: Vec<JournalKind>,
	pub journal_after: u64,
	pub launched: bool,
	pub last_stop_proc: Option<ProcRef>
}

impl Attached {
	pub const fn state_word(&self) -> &'static str {
		if self.reconnecting.is_some() {
			"rebooting"
		} else if self.paused.is_some() {
			"paused"
		} else {
			"running"
		}
	}
}

struct Forward {
	generation: u64,
	inbox: super::input::Inbox,
	ended: Option<String>
}

impl Listener for Forward {
	fn event(&mut self, number: u64, event: Response) -> ControlFlow<()> {
		let last = match &event {
			Response::Disconnect => Some("the debug server disconnected".to_owned()),
			Response::Unavailable { reason } => Some(format!("debugger initialization failed: {}", reason)),
			_ => None
		};
		let sent = self.inbox.send(Input::World {
			generation: self.generation,
			number,
			event
		});
		if let Some(last) = last {
			self.ended = Some(last);
			return ControlFlow::Break(());
		}
		if sent.is_err() {
			return ControlFlow::Break(());
		}
		ControlFlow::Continue(())
	}

	fn closed(self: Box<Self>, error: Option<io::Error>) {
		let reason = match (self.ended, error) {
			(Some(reason), _) => reason,
			(None, Some(error)) => format!("the connection closed: {}", error),
			(None, None) => "the connection closed".to_owned()
		};
		let _ = self.inbox.send(Input::Closed {
			generation: self.generation,
			reason
		});
	}
}

impl Repl {
	fn listened(&mut self, pid: u32, stream: local::Stream) -> Result<World> {
		self.generation += 1;
		let listener = Forward {
			generation: self.generation,
			inbox: self.inbox.clone(),
			ended: None
		};
		let client = Client::listened_to(stream, listener).map_err(|e| format!("cannot connect to process {}: {}", pid, e))?;
		let mut world = World::with_client(pid, client);
		world.patience = self.patience;
		Ok(world)
	}

	pub fn attach_only_world(&mut self) -> Result<()> {
		let worlds = local::worlds();
		let compatible: Vec<&local::World> = worlds.iter().filter(|world| world.compatible).collect();
		match compatible.as_slice() {
			[world] => self.attach(world.pid),
			[] if worlds.is_empty() => {
				if !self.batch {
					self.say("No worlds are running with the debug library. Use 'launch WORLD.dmb' to start one, or 'attach PID'.");
				}
				Ok(())
			}
			[] => {
				self.list_worlds();
				Err(format!(
					"No compatible worlds: every running world uses a different debug protocol (this auxtools uses protocol {}).",
					PROTOCOL_VERSION
				)
				.into())
			}
			_ => {
				self.list_worlds();
				if self.batch {
					return Err("Several worlds are running. Select one with --pid.".into());
				}
				self.say("Several worlds are running. Choose one with 'attach PID'.");
				Ok(())
			}
		}
	}

	pub fn list_worlds(&mut self) {
		let worlds = local::worlds();
		if worlds.is_empty() {
			self.say("No worlds found with the debug library loaded.");
			return;
		}
		let mut rows = vec![["PID", "DMB", "PROTOCOL", "COMPATIBLE", "RESPONSIVE", "ATTACHED"].map(str::to_owned)];
		for world in &worlds {
			let attached = self.attached.as_ref().is_some_and(|attached| attached.pid == world.pid);
			rows.push([
				world.pid.to_string(),
				world.dmb.as_ref().map_or_else(|| "-".to_owned(), |dmb| dmb.display().to_string()),
				world.protocol.to_string(),
				if world.compatible { "yes" } else { "no" }.to_owned(),
				match world.responsive {
					Some(true) => "yes",
					Some(false) => "no",
					None => "-"
				}
				.to_owned(),
				if attached { "*" } else { "" }.to_owned()
			]);
		}
		for row in &rows {
			let mut line = String::new();
			for (column, cell) in row.iter().enumerate() {
				let width = rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0);
				line += &format!("{:width$}  ", cell);
			}
			self.say(line.trim_end());
		}
	}

	pub fn attach(&mut self, pid: u32) -> Result<()> {
		if let Some(attached) = &self.attached {
			if attached.pid == pid && attached.reconnecting.is_none() {
				return Err(format!("Already attached to pid {}.", pid).into());
			}
			self.leave_world(false)?;
		}
		let stream = local::connect(pid).map_err(|e| format!("cannot attach to process {}: {}", pid, e))?;
		let world = self.listened(pid, stream)?;
		self.attached = Some(Attached {
			world,
			pid,
			name: String::new(),
			dmb: None,
			root: None,
			byond: None,
			load: 1,
			paused: None,
			ours: false,
			resumed_after: 0,
			expect: Expect::Nothing,
			thread: 0,
			frame: 0,
			reconnecting: None,
			shutting_down: false,
			leaving: false,
			following: vec![],
			journal_after: 0,
			launched: self.launched.contains(&pid),
			last_stop_proc: None
		});
		if let Err(e) = self.greet(false) {
			self.attached = None;
			return Err(e);
		}
		Ok(())
	}

	fn greet(&mut self, again: bool) -> Result<()> {
		let (args, cwd) = match self.ask(Request::WorldInfo)? {
			Response::WorldInfo { args, cwd, .. } => (args, cwd),
			other => return Err(crate::cli::unexpected(&other))
		};
		let byond = match self.ask(Request::ByondVersion)? {
			Response::ByondVersion { version, build } => Some((version, build)),
			_ => None
		};
		let (load, journal_last) = match self.ask(Request::Uptime)? {
			Response::Uptime { loads, .. } => (loads, None::<u64>),
			_ => (1, None)
		};
		let _ = journal_last;
		let dmb = local::world_dmb(&args, &cwd);
		let dme = self
			.launching
			.dme
			.clone()
			.or_else(|| dmb.as_ref().map(|dmb| dmb.with_extension("dme")))
			.filter(|dme| dme.is_file());
		let root = dme
			.as_ref()
			.and_then(|dme| dme.parent().map(Path::to_owned))
			.or_else(|| dmb.as_ref().and_then(|dmb| dmb.parent().map(Path::to_owned)));
		let name = dmb
			.as_ref()
			.and_then(|dmb| dmb.file_stem())
			.map_or_else(|| "world".to_owned(), |stem| stem.to_string_lossy().into_owned());
		if self.settings.hold_max > 0.0 {
			let seconds = self.settings.hold_max;
			self.world()?.hold_max(Duration::from_secs_f64(seconds))?;
		}
		let paused = match self.ask(Request::Status)? {
			Response::Status { paused } => paused,
			_ => None
		};
		{
			let attached = self.attached.as_mut().unwrap();
			attached.name = name.clone();
			attached.dmb = dmb.clone();
			attached.root = root;
			attached.byond = byond;
			attached.load = load;
			attached.paused = None;
			attached.thread = 0;
			attached.frame = 0;
		}
		self.sources.forget();
		self.symbols.load(dme, byond, &self.launching.defines, load);
		self.follow_journal()?;
		let pid = self.attached.as_ref().unwrap().pid;
		if !again {
			let file = dmb
				.as_ref()
				.and_then(|dmb| dmb.file_name())
				.map_or_else(|| name.clone(), |file| file.to_string_lossy().into_owned());
			let version = byond.map(|(major, build)| format!(", BYOND {}.{}", major, build)).unwrap_or_default();
			let state = if paused.is_some() { "paused" } else { "running" };
			let line = format!("Attached to {} (pid {}{}, protocol {}), {}.", file, pid, version, PROTOCOL_VERSION, state);
			self.say(&line);
		} else {
			self.event(&format!("World rebooted (load {}).", load));
		}
		self.reapply_all(again);
		if self.breaks.catches_reboot() && again {
			self.event("Catchpoint: the world rebooted; pausing it as soon as it accepts the debugger.");
			let _ = self.pause_world(Expect::Reboot);
		}
		if let Some(stop) = paused {
			if again {
				return Ok(());
			}
			self.say(&self.paint(Tone::Note, "The world is already paused (not by this session):"));
			self.stopped(stop, None);
		}
		Ok(())
	}

	pub fn follow_journal(&mut self) -> Result<()> {
		let mut kinds = vec![JournalKind::Reload, JournalKind::World, JournalKind::Spawned];
		if self.settings.runtimes {
			kinds.push(JournalKind::Runtime);
		}
		if self.settings.output {
			kinds.push(JournalKind::Output);
		}
		let Some(attached) = self.attached.as_mut() else {
			return Ok(());
		};
		let after = if attached.journal_after == 0 { u64::MAX } else { attached.journal_after };
		attached.following = kinds.clone();
		let response = attached.world.request(Request::Journal {
			after,
			kinds,
			limit: Some(0),
			follow: true
		})?;
		if let Response::Journal { last, .. } = response {
			let attached = self.attached.as_mut().unwrap();
			attached.journal_after = attached.journal_after.max(last);
		}
		Ok(())
	}

	pub fn launch(&mut self, line: &str, at_start: bool) -> Result<()> {
		let mut words = shell_words(line);
		if words.is_empty() {
			return Err("launch needs a world: launch WORLD.dmb [-D NAME[=VALUE]]... [--port N] [--dme FILE] [--byond PATH] [-- ARGS...]".into());
		}
		let dmb = PathBuf::from(words.remove(0));
		let mut launching = Launch {
			dme: self.launching.dme.clone(),
			defines: self.launching.defines.clone(),
			port: self.launching.port,
			byond: self.launching.byond.clone(),
			args: if at_start { self.launching.args.clone() } else { None }
		};
		let mut rest = words.into_iter();
		while let Some(word) = rest.next() {
			match word.as_str() {
				"--" => {
					launching.args = Some(rest.by_ref().collect());
				}
				"-D" => launching.defines.push(rest.next().ok_or("-D needs NAME[=VALUE]")?),
				define if define.starts_with("-D") => launching.defines.push(define[2..].to_owned()),
				"--port" => launching.port = Some(rest.next().and_then(|port| port.parse().ok()).ok_or("--port needs a port number")?),
				"--dme" => launching.dme = Some(PathBuf::from(rest.next().ok_or("--dme needs a file")?)),
				"--byond" => launching.byond = Some(PathBuf::from(rest.next().ok_or("--byond needs a path")?)),
				other => return Err(format!("launch: unexpected argument '{}'", other).into())
			}
		}
		if self.attached.is_some() {
			self.leave_world(false)?;
		}
		let replaces = launching.args.is_some();
		let options = args::Launch {
			dmb,
			detach: true,
			json: false,
			log: None,
			dme: launching.dme.clone(),
			defines: launching.defines.clone(),
			no_hot_reload: false,
			server: None,
			port: launching.port,
			byond: launching.byond.clone(),
			lcov: None,
			cobertura: None,
			detached: false,
			args: launching.args.clone().unwrap_or_default()
		};
		self.say(&format!("Launching {}...", options.dmb.display()));
		let started = launch::start_detached(&options, replaces)?;
		self.launched.push(started.pid);
		self.launching.dme = launching.dme;
		self.launching.defines = launching.defines;
		if let Some(why) = &started.unavailable {
			return Err(format!(
				"pid {} is running without debugging: {}. Stop it with 'auxtools stop --pid {}'.",
				started.pid, why, started.pid
			)
			.into());
		}
		self.say(&format!(
			"Started pid {} (launcher pid {}, log {}).",
			started.pid,
			started.launcher,
			started.log.display()
		));
		self.attach(started.pid)
	}

	pub fn leave_world(&mut self, quitting: bool) -> Result<()> {
		let Some(attached) = self.attached.as_ref() else {
			return Ok(());
		};
		let pid = attached.pid;
		let launched = attached.launched;
		let name = attached
			.dmb
			.as_ref()
			.and_then(|dmb| dmb.file_name())
			.map(|file| file.to_string_lossy().into_owned());
		let lost = attached.reconnecting.is_some();
		let paused_by_us = attached.paused.is_some() && attached.ours;
		if quitting && paused_by_us && !lost && !self.batch && !self.confirm("The world is paused. Resume it and quit?") {
			return Err(Failure(0, "Not confirmed.".to_owned()));
		}
		if !lost {
			self.unplace_all();
			if paused_by_us {
				let attached = self.attached.as_mut().unwrap();
				attached.leaving = true;
				let _ = attached.world.request(Request::Continue {
					kind: ContinueKind::Continue
				});
			}
		}
		let mut attached = self.attached.take().unwrap();
		attached.leaving = true;
		attached.world.leave();
		self.generation += 1;
		self.history.forget_world();
		if launched && quitting && local::alive(pid) {
			self.say(&format!(
				"World {} (pid {}) is still running; stop it with 'auxtools stop --pid {}'.",
				name.unwrap_or_else(|| "world".to_owned()),
				pid,
				pid
			));
		} else if !quitting {
			self.say(&format!("Detached from pid {}.", pid));
		}
		Ok(())
	}

	pub fn kill(&mut self) -> Result<()> {
		let Some(attached) = self.attached.as_ref() else {
			return Err("No world attached.".into());
		};
		let pid = attached.pid;
		let question = if attached.launched {
			format!("Stop the world (pid {})?", pid)
		} else {
			format!(
				"This session did not launch pid {}; other people or editors may be using it. Stop it anyway?",
				pid
			)
		};
		if !self.confirm(&question) {
			return Err(Failure(0, "Not confirmed.".to_owned()));
		}
		let mut attached = self.attached.take().unwrap();
		attached.leaving = true;
		let stopping = args::Stop {
			timeout: None,
			kill: true,
			kill_timeout: None,
			json: false
		};
		let said = self.said_by(|| crate::cli::stop::stop(&mut attached.world, &stopping));
		drop(attached);
		self.generation += 1;
		self.history.forget_world();
		said?;
		self.say(&format!("World exited (pid {} stopped).", pid));
		Ok(())
	}

	pub fn said_by<T>(&mut self, work: impl FnOnce() -> T) -> T {
		let lines = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
		let gathered = lines.clone();
		let was = crate::cli::said_to(Some(Box::new(move |text: &str| {
			gathered.borrow_mut().push(text.trim_end_matches('\n').to_owned())
		})));
		let result = work();
		crate::cli::said_to(was);
		for line in lines.borrow().iter() {
			self.say(line);
		}
		result
	}

	pub fn connection_closed(&mut self, reason: &str) {
		let Some(attached) = self.attached.as_mut() else {
			return;
		};
		if attached.leaving {
			return;
		}
		let pid = attached.pid;
		let shutting_down = attached.shutting_down;
		attached.paused = None;
		attached.expect = Expect::Nothing;
		if !local::alive(pid) || shutting_down {
			let pid = attached.pid;
			self.world_exited(pid);
			return;
		}
		attached.reconnecting = Some(Instant::now());
		let generation = self.generation;
		let inbox = self.inbox.clone();
		let _ = reason;
		std::thread::spawn(move || {
			let until = Instant::now() + REBOOT_PATIENCE;
			let found = match when_listening(pid, Some(until), local::connect) {
				Ok(stream) => Ok(stream),
				Err(NotListening::Gone) => Err("gone".to_owned()),
				Err(NotListening::TimedOut) => Err("timed out".to_owned())
			};
			let _ = inbox.send(Input::Connected { generation, found });
		});
		self.update_prompt();
	}

	fn world_exited(&mut self, pid: u32) {
		self.attached = None;
		self.generation += 1;
		self.history.forget_world();
		self.breaks.forget_placements();
		self.event(&format!("World exited (pid {}).", pid));
		self.update_prompt();
	}

	pub fn reconnected(&mut self, found: std::result::Result<local::Stream, String>) {
		let Some(attached) = self.attached.as_ref() else {
			return;
		};
		let pid = attached.pid;
		let stream = match found {
			Ok(stream) => stream,
			Err(why) if why == "gone" || !local::alive(pid) => return self.world_exited(pid),
			Err(_) => {
				self.event(&self.paint(
					Tone::Error,
					&format!(
						"Lost connection to the world (pid {}): it did not answer after a reboot. Use 'reconnect' to try again.",
						pid
					)
				));
				return;
			}
		};
		let world = match self.listened(pid, stream) {
			Ok(world) => world,
			Err(Failure(_, why)) => return self.event(&why)
		};
		self.history.forget_world();
		self.breaks.forget_placements();
		let attached = self.attached.as_mut().unwrap();
		attached.world = world;
		attached.reconnecting = None;
		attached.shutting_down = false;
		attached.journal_after = 0;
		attached.resumed_after = 0;
		if let Err(Failure(_, why)) = self.greet(true) {
			self.event(&self.paint(Tone::Error, &format!("After the reboot: {}", why)));
		}
		self.update_prompt();
	}

	pub fn reconnect_debugger(&mut self) -> Result<()> {
		let Some(attached) = self.attached.as_ref() else {
			return Err("No world attached.".into());
		};
		let pid = attached.pid;
		let until = Instant::now() + Duration::from_secs(10);
		let stream = match when_listening(pid, Some(until), local::connect) {
			Ok(stream) => stream,
			Err(NotListening::Gone) => {
				self.world_exited(pid);
				return Err("The world has exited.".into());
			}
			Err(NotListening::TimedOut) => return Err("The world did not answer within 10 seconds.".into())
		};
		self.reconnected(Ok(stream));
		Ok(())
	}

	pub fn world_event(&mut self, number: u64, event: Response) {
		match event {
			Response::BreakpointHit(stop) => {
				let stale = self.attached.as_ref().is_some_and(|attached| number <= attached.resumed_after);
				if !stale {
					self.stopped(stop, Some(number));
				}
			}
			Response::Resumed => {
				if let Some(attached) = self.attached.as_mut() {
					if number > attached.resumed_after && attached.paused.is_some() {
						attached.paused = None;
						attached.ours = false;
						self.event(&self.paint(
							Tone::Note,
							"[The world was resumed, by another debugger or after a held pause timed out.]"
						));
						self.update_prompt();
					}
				}
			}
			Response::StepEnded => self.step_ended(),
			Response::Log {
				message, file, line, proc, ..
			} => {
				self.breaks.count_log(&proc, file.as_deref(), line);
				let from = format!("{}:{}", file.unwrap_or_default(), line.unwrap_or_default());
				self.log_point(message, from);
			}
			Response::ConditionFailed { message } => {
				let text = self.breaks.condition_failure(&message);
				self.event(&self.paint(Tone::Error, &text));
			}
			Response::WatchEnded { id, reason } => {
				if let Some(number) = self.breaks.watch_ended(id) {
					let reason = if reason.contains("returned") {
						"frame returned".to_owned()
					} else {
						reason
					};
					self.event(&format!("Watchpoint {} deleted: {}", number, reason));
				}
			}
			Response::Journaled(entry) => self.journaled(entry),
			Response::CodeChanged => self.code_changed(),
			Response::ShuttingDown => {
				if let Some(attached) = self.attached.as_mut() {
					attached.shutting_down = true;
				}
			}
			Response::Notification { message } => self.event(&self.paint(Tone::Note, &message)),
			Response::Unavailable { reason } => self.event(&self.paint(Tone::Error, &format!("Debugger initialization failed: {}", reason))),
			_ => {}
		}
	}

	fn journaled(&mut self, entry: JournalEntry) {
		if let Some(attached) = self.attached.as_mut() {
			if entry.number <= attached.journal_after {
				return;
			}
			attached.journal_after = entry.number;
		}
		match &entry.event {
			JournalEvent::Reload {
				applied,
				summary,
				errors,
				failures,
				..
			} => {
				let text = match (applied, failures.is_empty()) {
					(true, true) => format!("Hot reload applied: {}", summary),
					(true, false) => format!(
						"Hot reload partially applied: {} ({})",
						summary,
						plural(failures.len(), "failure", "failures")
					),
					(false, _) => format!(
						"Hot reload rejected: {}{}",
						summary,
						errors.first().map(|error| format!(": {}", error)).unwrap_or_default()
					)
				};
				self.event(&self.paint(Tone::Note, &text));
				self.sources.forget();
				if *applied && self.breaks.catches_reload() {
					self.event("Catchpoint: a hot reload was applied; pausing.");
					let _ = self.pause_world(Expect::Reload);
				}
			}
			JournalEvent::Runtime { message, caught, stack, .. } if self.settings.runtimes => {
				let place = stack
					.first()
					.map(|frame| match (&frame.file, frame.line) {
						(Some(file), Some(line)) => format!(" ({}:{})", file, line),
						_ => format!(" ({})", frame.proc)
					})
					.unwrap_or_default();
				let kind = if *caught { "Caught runtime error" } else { "Runtime error" };
				self.event(&self.paint(Tone::Error, &format!("{}: {}{}", kind, message, place)));
			}
			JournalEvent::Output { lines } if self.settings.output => {
				for line in lines {
					self.event(line);
				}
			}
			JournalEvent::HoldEnded { seconds } => {
				self.event(&format!("The world resumed after {}s with no debugger attached.", seconds));
			}
			JournalEvent::Spawned { .. } => self.spawned(entry),
			_ => {}
		}
	}
}

struct Launch {
	dme: Option<PathBuf>,
	defines: Vec<String>,
	port: Option<u16>,
	byond: Option<PathBuf>,
	args: Option<Vec<String>>
}

pub fn shell_words(line: &str) -> Vec<String> {
	let mut words = vec![];
	let mut word = String::new();
	let mut quote = None;
	let mut any = false;
	let mut chars = line.chars();
	while let Some(c) = chars.next() {
		match (quote, c) {
			(Some(q), c) if c == q => quote = None,
			(Some('"'), '\\') => {
				if let Some(next) = chars.next() {
					word.push(next);
				}
			}
			(Some(_), c) => word.push(c),
			(None, '"' | '\'') => {
				quote = Some(c);
				any = true;
			}
			(None, c) if c.is_whitespace() => {
				if any || !word.is_empty() {
					words.push(std::mem::take(&mut word));
				}
				any = false;
			}
			(None, c) => word.push(c)
		}
	}
	if any || !word.is_empty() {
		words.push(word);
	}
	words
}

#[cfg(test)]
mod tests {
	use super::shell_words;

	#[test]
	fn words_split_at_spaces_outside_quotes() {
		assert_eq!(shell_words("a.dmb -D X=1 -- -trusted"), ["a.dmb", "-D", "X=1", "--", "-trusted"]);
		assert_eq!(shell_words("\"my world.dmb\" ''"), ["my world.dmb", ""]);
	}
}

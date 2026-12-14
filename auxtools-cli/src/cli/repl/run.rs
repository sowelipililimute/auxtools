use std::time::{Duration, Instant};

use auxtools_cli::client::ops::{Operations, Placed, Trigger};
use auxtools_protocol::*;

use super::{
	breaks::{Breakpoint, Catch, Claim, Role, What},
	input::{self, Input},
	plural, Repl, Tone
};
use crate::cli::{proc_name, seconds_text, Failure, Result, TIMED_OUT};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
	Nothing,
	Continue,
	Step { left: u32, kind: StepKind, from: Option<ProcRef> },
	Finish { left: u32 },
	Pause,
	Reboot,
	Reload
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
	Over,
	Into,
	OverInstruction,
	IntoInstruction
}

impl StepKind {
	const fn request(self) -> ContinueKind {
		match self {
			Self::Over => ContinueKind::StepOver { stack_id: 0 },
			Self::Into => ContinueKind::StepInto { stack_id: 0 },
			Self::OverInstruction => ContinueKind::StepOverInstruction { stack_id: 0 },
			Self::IntoInstruction => ContinueKind::StepIntoInstruction { stack_id: 0 }
		}
	}

	const fn instruction(self) -> bool {
		matches!(self, Self::OverInstruction | Self::IntoInstruction)
	}
}

enum Why {
	Breakpoints(Vec<usize>),
	Watch(Vec<usize>, Vec<DataChange>),
	Runtime(String, bool),
	Stepped { proc: Option<ProcRef>, instruction: bool },
	Finished,
	User,
	Catchpoint(&'static str),
	Theirs(String)
}

impl Repl {
	fn classify(&self, stop: &Stop, expect: &Expect) -> Why {
		match &stop.reason {
			BreakpointReason::Breakpoint => {
				let hit = self.breaks.by_claims(&stop.paused_by);
				let shown: Vec<usize> = hit.iter().copied().filter(|&i| self.breaks.list[i].role != Role::Internal).collect();
				if !shown.is_empty() {
					return Why::Breakpoints(shown);
				}
				if !hit.is_empty() {
					return Why::Stepped {
						proc: None,
						instruction: false
					};
				}
				match expect {
					Expect::Step { kind, from, .. } => Why::Stepped {
						proc: from.clone(),
						instruction: kind.instruction()
					},
					_ => Why::Theirs("at another debugger's breakpoint".to_owned())
				}
			}
			BreakpointReason::Data { changes } => {
				let ours = self.breaks.by_watches(changes);
				if ours.is_empty() {
					Why::Theirs("after a change another debugger watches".to_owned())
				} else {
					Why::Watch(ours, changes.clone())
				}
			}
			BreakpointReason::Runtime { message, caught } => {
				if self.breaks.catching(message, *caught).is_empty() {
					Why::Theirs(format!("on a runtime error another debugger catches: {}", message))
				} else {
					Why::Runtime(message.clone(), *caught)
				}
			}
			BreakpointReason::Step => match expect {
				Expect::Step { kind, from, .. } => Why::Stepped {
					proc: from.clone(),
					instruction: kind.instruction()
				},
				Expect::Finish { .. } => Why::Finished,
				_ => Why::Theirs("after another debugger's step".to_owned())
			},
			BreakpointReason::Pause => match expect {
				Expect::Pause => Why::User,
				Expect::Reboot => Why::Catchpoint("world reboot"),
				Expect::Reload => Why::Catchpoint("hot reload"),
				_ => Why::Theirs("by another debugger's pause request".to_owned())
			}
		}
	}

	pub fn stopped(&mut self, stop: Stop, number: Option<u64>) {
		let Some(attached) = self.attached.as_mut() else {
			return;
		};
		let expect = std::mem::replace(&mut attached.expect, Expect::Nothing);
		let _ = number;
		attached.paused = Some(stop.clone());
		attached.thread = 0;
		attached.frame = 0;
		attached.ours = false;
		self.stop_serial += 1;
		let why = self.classify(&stop, &expect);
		let internal: Vec<usize> = (0..self.breaks.list.len())
			.filter(|&i| self.breaks.list[i].role == Role::Internal)
			.collect();
		for index in internal.into_iter().rev() {
			self.delete_index(index);
		}

		match (&why, &expect) {
			(Why::Stepped { .. }, Expect::Step { left, kind, from }) if *left > 1 => {
				let again = Expect::Step {
					left: left - 1,
					kind: *kind,
					from: from.clone()
				};
				if self.resume(kind.request(), again).is_ok() {
					return;
				}
			}
			(Why::Finished, Expect::Finish { left })
				if *left > 1
					&& self
						.resume(ContinueKind::StepOut { stack_id: 0 }, Expect::Finish { left: left - 1 })
						.is_ok() =>
			{
				return;
			}
			_ => {}
		}

		let mut silent = false;
		let mut commands = vec![];
		if let Why::Breakpoints(hit) | Why::Watch(hit, _) = &why {
			let ignored = hit.iter().all(|&i| self.breaks.list[i].ignore > 0);
			for &i in hit {
				let b = &mut self.breaks.list[i];
				b.hit_count += 1;
				b.ignore = b.ignore.saturating_sub(1);
			}
			if ignored {
				let _ = self.resume(ContinueKind::Continue, expect);
				return;
			}
			for &i in hit {
				let b = &self.breaks.list[i];
				if let Some((first, rest)) = b.commands.split_first() {
					if first.trim() == "silent" {
						silent = true;
						commands.extend(rest.iter().cloned());
					} else {
						commands.extend(b.commands.iter().cloned());
					}
				}
			}
		}
		let ours = !matches!(why, Why::Theirs(_));
		if let Some(attached) = self.attached.as_mut() {
			attached.ours = ours;
		}
		if ours && self.settings.hold_max > 0.0 {
			let _ = self.ask(Request::HoldPause);
		}
		if !silent {
			self.report_stop(&why, &stop);
		}
		if let Why::Breakpoints(hit) = &why {
			let mut gone = vec![];
			for &i in hit {
				let (role, once, number) = (self.breaks.list[i].role.clone(), self.breaks.list[i].once, self.breaks.list[i].number);
				if role == Role::Temporary {
					gone.push(i);
				} else if once {
					self.breaks.list[i].once = false;
					let _ = self.cmd_enable(&number.to_string(), false);
				}
			}
			gone.sort_unstable();
			for i in gone.into_iter().rev() {
				self.delete_index(i);
			}
		}
		if !silent {
			self.show_displays();
		}
		for (at, command) in commands.into_iter().enumerate() {
			self.pending.insert(at, command);
		}
		self.update_prompt();
		self.tui_refresh();
	}

	fn report_stop(&mut self, why: &Why, stop: &Stop) {
		let frame = self.frames(0, 0, Some(1)).ok().and_then(|frames| frames.into_iter().next());
		let header = match why {
			Why::Breakpoints(hit) => Some(format!("{}, ", self.breaks.list[hit[0]].title())),
			Why::Watch(hit, changes) => {
				for &i in hit {
					let b: &Breakpoint = &self.breaks.list[i];
					let Some(change) = changes.iter().find(|change| Some(change.id) == b.watch) else {
						continue;
					};
					let text = format!(
						"\n{}: {}\n\nOld value = {}\nNew value = {}",
						b.title(),
						b.asked(),
						short(&change.old),
						short(&change.new)
					);
					self.say(&text);
				}
				None
			}
			Why::Runtime(message, caught) => {
				let text = format!("\nRuntime error: {}{}", message, if *caught { " (caught)" } else { "" });
				self.say(&self.paint(Tone::Error, &text));
				None
			}
			Why::User => {
				self.say("\nPaused by user");
				None
			}
			Why::Catchpoint(what) => {
				let number = self
					.breaks
					.list
					.iter()
					.find(|b| match b.what {
						What::Catch(Catch::Reboot) => *what == "world reboot",
						What::Catch(Catch::Reload) => *what == "hot reload",
						_ => false
					})
					.map(|b| b.number)
					.unwrap_or_default();
				self.say(&format!("\nCatchpoint {} ({})", number, what));
				None
			}
			Why::Theirs(how) => {
				let text = format!("\nPaused (not by this session) {}", how);
				self.say(&self.paint(Tone::Note, &text));
				None
			}
			Why::Stepped { .. } | Why::Finished => None
		};
		let Some(frame) = frame else {
			self.say(&format!("Paused in {}+0x{:x}", proc_name(&stop.at.proc), stop.at.offset_words));
			return;
		};
		let changed_proc = match why {
			Why::Stepped { proc, .. } => proc.as_ref() != Some(&frame.instruction.proc),
			_ => true
		};
		let instruction = matches!(why, Why::Stepped { instruction: true, .. });
		if let Some(attached) = self.attached.as_mut() {
			attached.last_stop_proc = Some(frame.instruction.proc.clone());
		}
		if let Some(header) = header {
			let place = self.frame_title(&frame, true);
			self.say(&format!("\n{}{}", header, place));
			self.say_frame_place(&frame);
		} else if changed_proc || matches!(why, Why::Finished) {
			let place = self.frame_title(&frame, true);
			self.say(&place);
			self.say_frame_place(&frame);
		}
		if instruction {
			self.say_instruction(&frame);
		} else {
			self.say_source_line(&frame, false);
		}
	}

	fn say_frame_place(&mut self, frame: &StackFrame) {
		let at = match (&frame.file, frame.line) {
			(Some(file), Some(line)) => format!("{}:{}", file, line),
			_ => format!(
				"{}+0x{:x} (no line information)",
				proc_name(&frame.instruction.proc),
				frame.instruction.offset_words
			)
		};
		let text = format!("    at {}", self.paint(Tone::Place, &at));
		self.say(&text);
	}

	pub fn say_source_line(&mut self, frame: &StackFrame, marked: bool) {
		let (Some(file), Some(line)) = (&frame.file, frame.line) else {
			return;
		};
		let root = self.attached.as_ref().and_then(|a| a.root.clone());
		self.sources_painted();
		match self.sources.line(root.as_deref(), file, line) {
			Some(text) => {
				let marker = if marked { "=> " } else { "" };
				self.say(&format!("{}{}\t{}", marker, line, text));
			}
			None => self.say(&format!("{}\tin {} (source not found)", line, file))
		}
		self.sources.listed_at(file, line, self.settings.listsize);
	}

	fn say_instruction(&mut self, frame: &StackFrame) {
		let offset = frame.instruction.offset_words;
		let text = match self.ask(Request::Disassemble { code: frame.code }) {
			Ok(Response::Disassemble(Ok(disassembly))) => disassembly
				.instructions
				.iter()
				.find(|instruction| u32::from(instruction.offset_words) == offset)
				.map(|instruction| instruction.text.clone())
				.unwrap_or_else(|| "(not disassembled)".to_owned()),
			_ => "(not disassembled)".to_owned()
		};
		let line = frame.line.map(|line| format!("  ; line {}", line)).unwrap_or_default();
		self.say(&format!("=> {}+0x{:x}: {}{}", proc_name(&frame.instruction.proc), offset, text, line));
	}

	pub fn step_ended(&mut self) {
		let Some(attached) = self.attached.as_mut() else {
			return;
		};
		attached.paused = None;
		attached.expect = Expect::Nothing;
		self.stop_serial += 1;
		self.say("Stepped out of the last frame; world is running.");
		self.update_prompt();
	}

	pub fn need_paused(&self) -> Result<&Stop> {
		match self.attached.as_ref() {
			None => Err("No world attached. Use 'attach PID' or 'launch WORLD.dmb'.".into()),
			Some(attached) => attached
				.paused
				.as_ref()
				.ok_or_else(|| "The world is running. Pause it with 'interrupt' or Ctrl-C first.".into())
		}
	}

	pub fn resume(&mut self, kind: ContinueKind, expect: Expect) -> Result<()> {
		let world = self.world()?;
		match world.request(Request::Continue { kind })? {
			Response::Ack => {}
			other => return Err(crate::cli::unexpected(&other))
		}
		let after = world.answered_after;
		let attached = self.attached.as_mut().unwrap();
		attached.resumed_after = after;
		attached.paused = None;
		attached.ours = false;
		attached.expect = expect;
		self.update_prompt();
		self.tui_refresh();
		Ok(())
	}

	pub fn pause_world(&mut self, expect: Expect) -> Result<()> {
		self.world()?;
		let attached = self.attached.as_mut().unwrap();
		if attached.paused.is_some() {
			return Ok(());
		}
		attached.expect = expect;
		match self.ask(Request::Pause)? {
			Response::Ack => Ok(()),
			other => Err(crate::cli::unexpected(&other))
		}
	}

	pub fn wait_stop(&mut self) -> Result<()> {
		let serial = self.stop_serial;
		let deadline = self.timeout.filter(|_| self.batch).map(|timeout| Instant::now() + timeout);
		self.tui_refresh();
		let mut checked = Instant::now();
		loop {
			if self.stop_serial != serial {
				return Ok(());
			}
			let pausing = self.attached.as_ref().is_some_and(|a| a.expect == Expect::Pause);
			if pausing && checked.elapsed() >= Duration::from_secs(2) {
				checked = Instant::now();
				let _ = self.resync();
				continue;
			}
			match self.attached.as_ref() {
				None if self.batch => return Err(Failure(crate::cli::HUNG_UP, "The world exited before it stopped.".to_owned())),
				None => return Ok(()),
				Some(attached) if attached.reconnecting.is_some() => {
					if self.batch {
						return Err(Failure(crate::cli::HUNG_UP, "The world rebooted before it stopped.".to_owned()));
					}
					self.say("The world rebooted while it was running.");
					return Ok(());
				}
				Some(_) => {}
			}
			if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
				return Err(Failure(
					TIMED_OUT,
					format!(
						"timed out after {} waiting for the world to stop. It is still running.",
						seconds_text(self.timeout.unwrap_or_default())
					)
				));
			}
			match self.next_event(Some(Duration::from_millis(100))) {
				Some(Input::Interrupt) => {
					input::clear_interrupt();
					checked = Instant::now();
					let _ = self.resync();
					if self.attached.as_ref().is_some_and(|a| a.paused.is_none()) {
						let _ = self.pause_world(Expect::Pause);
					}
				}
				Some(input @ (Input::Line(_) | Input::Cancelled | Input::Ended)) => {
					if self.screen.is_some() {
						self.handle(input);
					} else {
						self.deferred.push_back(input);
					}
				}
				Some(Input::Complete { reply, .. }) => {
					let _ = reply.send(vec![]);
				}
				Some(other) => self.handle(other),
				None => self.tick()
			}
		}
	}

	fn go(&mut self, kind: ContinueKind, expect: Expect, background: bool) -> Result<()> {
		self.resume(kind, expect)?;
		if background {
			return Ok(());
		}
		self.wait_stop()
	}

	pub fn cmd_continue(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let (background, args) = match args.strip_suffix('&') {
			Some(rest) => (true, rest.trim()),
			None => (false, args)
		};
		let background = background || (self.sourcing > 0 && self.reading());
		self.world()?;
		if self.attached.as_ref().is_some_and(|a| a.paused.is_none()) {
			self.resync()?;
		}
		if self.attached.as_ref().is_some_and(|a| a.paused.is_none()) {
			self.say("Continuing.");
			if background {
				return Ok(());
			}
			if let Some(attached) = self.attached.as_mut() {
				attached.expect = Expect::Continue;
			}
			return self.wait_stop();
		}
		let stop = self.need_paused()?.clone();
		if !args.is_empty() {
			let count: u32 = args.parse().map_err(|_| format!("Bad count \"{}\".", args))?;
			if let Some(&index) = self.breaks.by_claims(&stop.paused_by).first() {
				self.breaks.list[index].ignore = count.saturating_sub(1);
				let title = self.breaks.list[index].title();
				self.say(&format!(
					"Will ignore next {} of {}.  Continuing.",
					plural(count.saturating_sub(1) as usize, "crossing", "crossings"),
					title.to_lowercase()
				));
			}
		} else {
			self.say("Continuing.");
		}
		self.go(ContinueKind::Continue, Expect::Continue, background)
	}

	pub fn cmd_step(&mut self, args: &str, kind: StepKind) -> Result<()> {
		self.need_paused()?;
		self.on_running_stack("step")?;
		let left: u32 = match args.trim() {
			"" => 1,
			n => n.parse().map_err(|_| format!("Bad count \"{}\".", n))?
		};
		let from = self.frames(0, 0, Some(1))?.into_iter().next().map(|frame| frame.instruction.proc);
		self.go(kind.request(), Expect::Step { left, kind, from }, false)
	}

	fn on_running_stack(&self, what: &str) -> Result<()> {
		let thread = self.attached.as_ref().map_or(0, |a| a.thread);
		if thread != 0 {
			return Err(format!(
				"Cannot {} a sleeping stack: sleeping procs can be inspected but not run one at a time. Use 'thread 1' to return to the running \
				 stack.",
				what
			)
			.into());
		}
		Ok(())
	}

	pub fn cmd_finish(&mut self) -> Result<()> {
		self.need_paused()?;
		self.on_running_stack("finish in")?;
		let selected = self.attached.as_ref().map_or(0, |a| a.frame);
		let frames = self.frames(0, 0, Some(selected + 1))?;
		let frame = frames.get(selected as usize).ok_or("No selected frame.")?;
		if frames.len() as u32 <= selected + 1 && self.frames(0, selected + 1, Some(1))?.is_empty() {
			self.say("\"finish\" not meaningful in the outermost frame; continuing would end the stack, so use 'continue' instead.");
			return Ok(());
		}
		let title = self.frame_title(frame, true);
		self.say(&format!("Run till exit from #{}  {}", selected, title));
		self.go(ContinueKind::StepOut { stack_id: 0 }, Expect::Finish { left: selected + 1 }, false)
	}

	pub fn cmd_until(&mut self, args: &str, advance: bool) -> Result<()> {
		self.need_paused()?;
		self.on_running_stack("run")?;
		if args.trim().is_empty() {
			if advance {
				return Err("Argument required (a location).".into());
			}
			return self.until_next_line();
		}
		let what = self.location(args)?;
		let index = self.breaks.add(what, Role::Internal, None);
		if let Err(e) = self.place(index) {
			self.breaks.list.remove(index);
			return Err(e);
		}
		self.go(ContinueKind::Continue, Expect::Continue, false)
	}

	fn until_next_line(&mut self) -> Result<()> {
		let frame = self.frames(0, 0, Some(1))?.into_iter().next().ok_or("No frame.")?;
		let (Some(file), Some(line)) = (frame.file.clone(), frame.line) else {
			return self.cmd_step("", StepKind::Over);
		};
		let lines = match self.ask(Request::LinesWithCode {
			file: file.clone(),
			start: line + 1,
			end: u32::MAX
		})? {
			Response::LinesWithCode { lines } => lines,
			_ => vec![]
		};
		let mut claims = vec![];
		for next in lines.into_iter().filter(|&next| next > line).take(64) {
			let found: Vec<InstructionRef> = self
				.world()?
				.locate(&file, next)?
				.into_iter()
				.filter(|at| at.proc == frame.instruction.proc)
				.collect();
			if found.is_empty() {
				continue;
			}
			for at in found {
				let id = self.breaks.next_claim();
				if let Placed::Set { at, file, line } = self.world()?.place_breakpoint(id, &at, &Trigger::default(), None, true)? {
					claims.push(Claim { id, at, file, line });
				}
			}
			break;
		}
		if claims.is_empty() {
			return self.cmd_step("", StepKind::Over);
		}
		let index = self.breaks.add(
			What::Line {
				file,
				line: claims[0].line.unwrap_or(line)
			},
			Role::Internal,
			None
		);
		self.breaks.list[index].claims = claims;
		let index_proc = frame.instruction.proc.clone();
		self.go(
			ContinueKind::Continue,
			Expect::Step {
				left: 1,
				kind: StepKind::Over,
				from: Some(index_proc)
			},
			false
		)
	}

	pub fn resync(&mut self) -> Result<()> {
		self.catch_up();
		let actual = match self.ask(Request::Status)? {
			Response::Status { paused } => paused,
			other => return Err(crate::cli::unexpected(&other))
		};
		self.catch_up();
		let Some(attached) = self.attached.as_mut() else {
			return Ok(());
		};
		match (actual, attached.paused.is_some()) {
			(Some(stop), false) => self.stopped(stop, None),
			(None, true) => {
				attached.paused = None;
				attached.ours = false;
				self.update_prompt();
			}
			_ => {}
		}
		Ok(())
	}

	pub fn cmd_interrupt(&mut self) -> Result<()> {
		self.world()?;
		self.resync()?;
		if self.attached.as_ref().is_some_and(|a| a.paused.is_some()) {
			return Err("The world is already paused.".into());
		}
		self.pause_world(Expect::Pause)?;
		self.wait_stop()
	}

	pub fn show_displays(&mut self) {
		let shown: Vec<(u32, String, String)> = self
			.displays
			.list
			.iter()
			.filter(|d| d.enabled)
			.map(|d| (d.number, d.expression.clone(), d.format.clone()))
			.collect();
		for (number, expression, format) in shown {
			let text = match self.evaluate_shown(&expression, &format) {
				Ok(text) => text,
				Err(Failure(_, why)) => format!("<error: {}>", why)
			};
			let format = if format.is_empty() { String::new() } else { format!("/{} ", format) };
			self.say(&format!("{}: {}{} = {}", number, format, expression, text));
		}
	}
}

fn short(text: &str) -> String {
	let length = text.chars().count();
	if length <= 200 {
		return text.to_owned();
	}
	format!("{}… ({} chars)", text.chars().take(200).collect::<String>(), length)
}

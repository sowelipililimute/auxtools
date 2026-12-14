use auxtools_protocol::*;

use super::{values, FrameArguments, Repl, Tone};
use crate::cli::{proc_name, unexpected, Result};

pub struct Thread {
	pub id: u32,
	pub name: String,
	pub file: Option<String>,
	pub line: Option<u32>,
	pub sleeping: bool
}

impl Repl {
	pub fn frames(&mut self, stack: u32, start: u32, count: Option<u32>) -> Result<Vec<StackFrame>> {
		match self.ask(Request::StackFrames {
			stack_id: stack,
			start_frame: Some(start),
			count
		})? {
			Response::StackFrames { frames, .. } => Ok(frames),
			other => Err(unexpected(&other))
		}
	}

	fn frame_count(&mut self, stack: u32) -> Result<u32> {
		match self.ask(Request::StackFrames {
			stack_id: stack,
			start_frame: Some(0),
			count: Some(1)
		})? {
			Response::StackFrames { total_count, .. } => Ok(total_count),
			other => Err(unexpected(&other))
		}
	}

	pub fn threads(&mut self) -> Result<Vec<Thread>> {
		match self.ask(Request::Stacks { sleeping: Some(1000) })? {
			Response::Stacks { stacks, .. } => Ok(stacks
				.into_iter()
				.map(|stack| Thread {
					id: stack.id,
					name: stack.name,
					file: stack.file,
					line: stack.line,
					sleeping: stack.sleeping
				})
				.collect()),
			other => Err(unexpected(&other))
		}
	}

	pub fn selected_stack(&self) -> u32 {
		self.attached.as_ref().map_or(0, |a| a.thread)
	}

	pub fn selected_frame(&mut self) -> Result<StackFrame> {
		self.need_paused()?;
		let (stack, frame) = self.attached.as_ref().map_or((0, 0), |a| (a.thread, a.frame));
		self.frames(stack, frame, Some(1))?
			.into_iter()
			.next()
			.ok_or_else(|| "No frame is selected: the stack has no frames.".into())
	}

	pub fn selected_frame_id_if_paused(&mut self) -> Option<u32> {
		self.attached.as_ref()?.paused.as_ref()?;
		self.selected_frame().ok().map(|frame| frame.id)
	}

	pub fn arguments(&mut self, frame_id: u32) -> Result<Vec<(String, Rendered)>> {
		let Response::Scopes { arguments, .. } = self.ask(Request::Scopes { frame_id })? else {
			return Ok(vec![]);
		};
		self.rendered_vars(arguments)
	}

	pub fn rendered_vars(&mut self, vars: Option<VariablesRef>) -> Result<Vec<(String, Rendered)>> {
		let Some(vars) = vars else {
			return Ok(vec![]);
		};
		match self.ask(Request::RenderVariables { vars, depth: 0 })? {
			Response::RenderVariables(found) => Ok(found?),
			other => Err(unexpected(&other))
		}
	}

	pub fn frame_title(&mut self, frame: &StackFrame, with_args: bool) -> String {
		let name = proc_name(&frame.instruction.proc);
		let name = if frame.old_code { format!("{} (old code)", name) } else { name };
		let args = if with_args && self.settings.frame_arguments != FrameArguments::None {
			let mode = self.settings.frame_arguments;
			self.arguments(frame.id)
				.unwrap_or_default()
				.into_iter()
				.filter(|(name, _)| name != "src" && name != "usr")
				.map(|(name, value)| {
					let shown = if mode == FrameArguments::Scalars && !values::scalar(&value) {
						"...".to_owned()
					} else {
						values::compact(&value)
					};
					format!("{} = {}", name, shown)
				})
				.collect::<Vec<_>>()
				.join(", ")
		} else {
			String::new()
		};
		format!("{}({})", self.paint(Tone::Place, &name), args)
	}

	fn frame_row(&mut self, number: usize, frame: &StackFrame, selected: bool) -> String {
		let title = self.frame_title(frame, true);
		let at = match (&frame.file, frame.line) {
			(Some(file), Some(line)) => format!(" at {}", self.paint(Tone::Place, &format!("{}:{}", file, line))),
			_ => format!(" +0x{:x}", frame.instruction.offset_words)
		};
		let marker = if selected { ">" } else { " " };
		let _ = marker;
		format!("#{:<2} {}{}", number, title, at)
	}

	pub fn cmd_backtrace(&mut self, args: &str) -> Result<()> {
		self.need_paused()?;
		let mut full = false;
		let mut limit: Option<i64> = None;
		for word in args.split_whitespace() {
			match word {
				"full" | "-full" => full = true,
				n => limit = Some(n.parse().map_err(|_| format!("No symbol \"{}\" in current context.", n))?)
			}
		}
		let stack = self.selected_stack();
		self.backtrace(stack, limit, full)
	}

	fn backtrace(&mut self, stack: u32, limit: Option<i64>, full: bool) -> Result<()> {
		let total = self.frame_count(stack)?;
		let (start, count) = match limit {
			Some(n) if n < 0 => (total.saturating_sub(n.unsigned_abs() as u32), n.unsigned_abs() as u32),
			Some(n) => (0, n as u32),
			None => (0, total)
		};
		let frames = self.frames(stack, start, Some(count))?;
		let selected = self.attached.as_ref().map_or(0, |a| a.frame);
		for (i, frame) in frames.iter().enumerate() {
			let number = start as usize + i;
			let row = self.frame_row(number, frame, number as u32 == selected);
			self.say(&row);
			if full {
				let Response::Scopes { locals, .. } = self.ask(Request::Scopes { frame_id: frame.id })? else {
					continue;
				};
				let locals = self.rendered_vars(locals)?;
				if locals.is_empty() {
					self.say("        No locals.");
				}
				for (name, value) in locals {
					let text = values::render(&value, self.shape(false));
					self.say(&format!("        {} = {}", name, text));
				}
			}
		}
		if (start + frames.len() as u32) < total {
			self.say("(More stack frames follow...)");
		}
		Ok(())
	}

	pub fn cmd_frame(&mut self, args: &str, by: i64) -> Result<()> {
		self.need_paused()?;
		let stack = self.selected_stack();
		let total = self.frame_count(stack)?;
		let current = self.attached.as_ref().map_or(0, |a| a.frame) as i64;
		let args = args.trim().trim_start_matches("level").trim();
		let target = match (by, args) {
			(0, "") => current,
			(0, n) => n.parse::<i64>().map_err(|_| format!("Invalid frame number \"{}\".", n))?,
			(step, "") => current + step,
			(step, n) => current + step.signum() * n.parse::<i64>().map_err(|_| format!("Invalid count \"{}\".", n))?
		};
		if total == 0 {
			return Err("No stack.".into());
		}
		let target = if target < 0 {
			if by < 0 {
				return Err("Bottom (innermost) frame selected; you cannot go down.".into());
			}
			return Err(format!("No frame at level {}.", args).into());
		} else if target >= i64::from(total) {
			if by > 0 {
				return Err("Initial frame selected; you cannot go up.".into());
			}
			return Err(format!("No frame at level {}.", target).into());
		} else {
			target as u32
		};
		if let Some(attached) = self.attached.as_mut() {
			attached.frame = target;
		}
		let frame = self.frames(stack, target, Some(1))?.into_iter().next().ok_or("No frame.")?;
		let row = self.frame_row(target as usize, &frame, true);
		self.say(&row);
		self.say_source_line(&frame, false);
		self.tui_refresh();
		Ok(())
	}

	pub fn info_frame(&mut self) -> Result<()> {
		let frame = self.selected_frame()?;
		let number = self.attached.as_ref().map_or(0, |a| a.frame);
		let stack = self.selected_stack();
		let caller = self.frames(stack, number + 1, Some(1))?.into_iter().next();
		let info = self.ask(Request::ProcInfo {
			proc: frame.instruction.proc.clone()
		})?;
		let definitions = match info {
			Response::ProcInfo(Ok(info)) => info.definitions,
			_ => 1
		};
		let Response::Scopes { arguments, .. } = self.ask(Request::Scopes { frame_id: frame.id })? else {
			return Ok(());
		};
		let args = self.rendered_vars(arguments)?;
		let find = |name: &str| {
			args.iter()
				.find(|(n, _)| n == name)
				.map(|(_, v)| values::compact(v))
				.unwrap_or_else(|| "null".to_owned())
		};
		let (src, usr) = (find("src"), find("usr"));
		let count = args.iter().filter(|(n, _)| n != "src" && n != "usr").count();
		self.say(&format!("Stack level {}, frame id {}:", number, frame.id));
		self.say(&format!(
			" proc {} (definition {} of {}){}",
			proc_name(&frame.instruction.proc),
			frame.instruction.proc.override_id,
			definitions,
			if frame.old_code { ", running code replaced by a hot reload" } else { "" }
		));
		match (&frame.file, frame.line) {
			(Some(file), Some(line)) => self.say(&format!(" at {}:{}", file, line)),
			_ => self.say(" no line information (compile with #define DEBUG)")
		}
		self.say(&format!(
			" pc = {}+0x{:x}",
			proc_name(&frame.instruction.proc),
			frame.instruction.offset_words
		));
		self.say(&format!(
			" src = {}\n usr = {}\n {} {}",
			src,
			usr,
			count,
			if count == 1 { "argument" } else { "arguments" }
		));
		match caller {
			Some(caller) => {
				let title = proc_name(&caller.instruction.proc);
				self.say(&format!(" called by frame at level {}: {}", number + 1, title));
			}
			None => self.say(" outermost frame (called by BYOND or spawn)")
		}
		Ok(())
	}

	pub fn info_vars(&mut self, arguments: bool) -> Result<()> {
		let frame = self.selected_frame()?;
		let Response::Scopes { arguments: args, locals, .. } = self.ask(Request::Scopes { frame_id: frame.id })? else {
			return Ok(());
		};
		let found = self.rendered_vars(if arguments { args } else { locals })?;
		let found: Vec<_> = found
			.into_iter()
			.filter(|(name, _)| !arguments || (name != "src" && name != "usr"))
			.collect();
		if found.is_empty() {
			self.say(if arguments { "No arguments." } else { "No locals." });
		}
		let shape = self.shape(false);
		for (name, value) in found {
			let text = values::render(&value, shape);
			self.say(&format!("{} = {}", name, self.paint(Tone::Value, &text)));
		}
		Ok(())
	}

	pub fn info_threads(&mut self) -> Result<()> {
		self.need_paused()?;
		let threads = self.threads()?;
		let selected = self.selected_stack();
		self.say(&self.paint(Tone::Title, "  Id   State     Top frame"));
		for (i, thread) in threads.iter().enumerate() {
			let current = if (selected == 0 && i == 0) || (selected != 0 && thread.id == selected) {
				"*"
			} else {
				" "
			};
			let state = if thread.sleeping { "sleeping" } else { "running" };
			let at = match (&thread.file, thread.line) {
				(Some(file), Some(line)) => format!(" at {}:{}", file, line),
				_ => String::new()
			};
			self.say(&format!("{} {:<4} {:<9} {}{}", current, i + 1, state, thread.name, at));
		}
		Ok(())
	}

	pub fn cmd_thread(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		if let Some(rest) = args.strip_prefix("apply") {
			return self.thread_apply(rest.trim());
		}
		self.need_paused()?;
		let threads = self.threads()?;
		if args.is_empty() {
			let selected = self.selected_stack();
			let at = threads.iter().position(|t| t.id == selected).unwrap_or(0);
			let thread = threads.get(at).map(|t| t.name.clone()).unwrap_or_default();
			self.say(&format!("[Current thread is {} ({})]", at + 1, thread));
			return Ok(());
		}
		let number: usize = args.parse().map_err(|_| format!("Invalid thread ID: {}", args))?;
		let thread = threads
			.get(number.wrapping_sub(1))
			.ok_or_else(|| format!("Invalid thread ID: {}", number))?;
		let (id, sleeping, name) = (thread.id, thread.sleeping, thread.name.clone());
		if let Some(attached) = self.attached.as_mut() {
			attached.thread = if number == 1 { 0 } else { id };
			attached.frame = 0;
		}
		self.say(&format!(
			"[Switching to thread {} ({}){}]",
			number,
			name,
			if sleeping {
				", sleeping: it can be inspected but not stepped"
			} else {
				""
			}
		));
		self.cmd_frame("", 0)
	}

	fn thread_apply(&mut self, args: &str) -> Result<()> {
		let (which, command) = args.split_once(char::is_whitespace).ok_or("Usage: thread apply all|N... COMMAND")?;
		self.need_paused()?;
		let threads = self.threads()?;
		let chosen: Vec<usize> = if which == "all" {
			(0..threads.len()).collect()
		} else {
			which
				.split(',')
				.filter_map(|n| n.trim().parse::<usize>().ok())
				.map(|n| n.saturating_sub(1))
				.collect()
		};
		let saved = self.attached.as_ref().map(|a| (a.thread, a.frame));
		for at in chosen {
			let Some(thread) = threads.get(at) else { continue };
			let title = format!(
				"\nThread {} ({}{}):",
				at + 1,
				thread.name,
				if thread.sleeping { ", sleeping" } else { "" }
			);
			self.say(&self.paint(Tone::Title, &title));
			if let Some(attached) = self.attached.as_mut() {
				attached.thread = if at == 0 { 0 } else { thread.id };
				attached.frame = 0;
			}
			self.run_line(command.trim(), false);
		}
		if let (Some(attached), Some((thread, frame))) = (self.attached.as_mut(), saved) {
			attached.thread = thread;
			attached.frame = frame;
		}
		Ok(())
	}
}

use std::{
	collections::HashMap,
	time::{Duration, Instant}
};

use auxtools_protocol::*;

use super::{
	breaks::Role,
	input::{self, Input},
	plural,
	session::shell_words,
	Repl, Tone
};
use crate::cli::{args, log, place, unexpected, Failure, Result};

impl Repl {
	pub fn info_world(&mut self) -> Result<()> {
		let Some(attached) = self.attached.as_ref() else {
			self.say("No world attached.");
			return Ok(());
		};
		let pid = attached.pid;
		let dmb = attached.dmb.clone();
		let byond = attached.byond;
		let launched = attached.launched;
		let state = match (&attached.paused, attached.ours, &attached.reconnecting) {
			(_, _, Some(_)) => "rebooting or reconnecting".to_owned(),
			(None, ..) => "running".to_owned(),
			(Some(_), true, _) => "paused by this session".to_owned(),
			(Some(_), false, _) => "paused (not by this session)".to_owned()
		};
		self.say(&format!("pid: {}{}", pid, if launched { " (launched by this session)" } else { "" }));
		self.say(&format!(
			"dmb: {}",
			dmb.map_or_else(|| "unknown".to_owned(), |dmb| dmb.display().to_string())
		));
		if let Some((major, build)) = byond {
			self.say(&format!("BYOND: {}.{}", major, build));
		}
		self.say(&format!("protocol: {}", PROTOCOL_VERSION));
		if let Response::Uptime {
			loaded,
			up,
			world_time_ds: world_time,
			loads,
			last_reload,
			..
		} = self.ask(Request::Uptime)?
		{
			self.say(&format!("uptime: {} (loaded at {})", log::duration(up), log::clock(loaded)));
			self.say(&format!("world.time: {}", log::number(world_time)));
			self.say(&format!("loads: {}", loads));
			match last_reload {
				Some(entry) => self.say(&format!("last reload: {}", log::block(&entry))),
				None => self.say("last reload: none")
			}
		}
		self.say(&format!("state: {}", state));
		self.say(&format!(
			"hold-max: {}",
			if self.settings.hold_max > 0.0 {
				format!("{}s", self.settings.hold_max)
			} else {
				"off".to_owned()
			}
		));
		self.say("other debuggers: not reported by the debug server");
		Ok(())
	}

	pub fn cmd_log(&mut self, args: &str) -> Result<()> {
		let mut kinds = vec![];
		let mut count: Option<u32> = Some(20);
		let mut follow = false;
		for word in args.split_whitespace() {
			match word {
				"runtimes" | "runtime" => kinds.push(JournalKind::Runtime),
				"reloads" | "reload" => kinds.push(JournalKind::Reload),
				"output" => kinds.push(JournalKind::Output),
				"world" => kinds.push(JournalKind::World),
				"spawned" => kinds.push(JournalKind::Spawned),
				"follow" | "-f" => follow = true,
				"all" => count = None,
				n => {
					count = Some(n.parse().map_err(|_| {
						format!(
							"log: unknown argument '{}'. Use: log [runtimes|reloads|output|world|spawned] [N|all] [follow]",
							n
						)
					})?)
				}
			}
		}
		let response = self.ask(Request::Journal {
			after: 0,
			kinds: kinds.clone(),
			limit: count,
			follow: false
		})?;
		let _ = self.follow_journal();
		let Response::Journal { entries, last, .. } = response else {
			return Err(unexpected(&response));
		};
		for entry in &entries {
			self.say(&log::block(entry));
		}
		if entries.is_empty() {
			self.say("The journal has no matching entries.");
		}
		if !follow {
			return Ok(());
		}
		self.say(&self.paint(Tone::Dim, "Following the journal; Ctrl-C stops."));
		let shown = if kinds.is_empty() {
			vec![
				JournalKind::Runtime,
				JournalKind::Reload,
				JournalKind::World,
				JournalKind::Output,
				JournalKind::Spawned,
			]
		} else {
			kinds
		};
		self.ask(Request::Journal {
			after: last,
			kinds: shown.clone(),
			limit: Some(0),
			follow: true
		})?;
		let result = self.foreground(|repl, input| {
			if let Input::World {
				event: Response::Journaled(entry),
				..
			} = &input
			{
				if shown.contains(&entry.event.kind()) {
					repl.say(&log::block(entry));
				}
				if let Some(attached) = repl.attached.as_mut() {
					attached.journal_after = attached.journal_after.max(entry.number);
				}
				return None;
			}
			Some(input)
		});
		let _ = self.follow_journal();
		result
	}

	fn foreground(&mut self, mut each: impl FnMut(&mut Self, Input) -> Option<Input>) -> Result<()> {
		input::clear_interrupt();
		loop {
			match self.next_event(Some(Duration::from_millis(100))) {
				Some(Input::Interrupt) => {
					input::clear_interrupt();
					return Ok(());
				}
				Some(Input::Complete { reply, .. }) => {
					let _ = reply.send(vec![]);
				}
				Some(input @ (Input::Line(_) | Input::Cancelled | Input::Ended)) => {
					if self.screen.is_some() {
						self.handle(input);
					} else {
						self.deferred.push_back(input);
					}
				}
				Some(input) => {
					if let Some(input) = each(self, input) {
						self.handle(input);
					}
				}
				None => {
					if self.attached.is_none() {
						return Ok(());
					}
					self.tick();
				}
			}
			if self.foreground_done {
				self.foreground_done = false;
				return Ok(());
			}
		}
	}

	pub fn cmd_trace(&mut self, args: &str) -> Result<()> {
		let words = shell_words(args);
		let mut places = vec![];
		let mut by: Option<String> = None;
		let mut duration = None;
		let mut count = None;
		let mut condition = None;
		let mut message = None;
		let mut words = words.into_iter();
		while let Some(word) = words.next() {
			match word.as_str() {
				"--by" => by = Some(words.next().ok_or("--by needs EXPR or caller")?),
				"--for" => {
					duration = Some(Duration::from_secs_f64(
						words.next().and_then(|s| s.parse().ok()).ok_or("--for needs SECONDS")?
					))
				}
				"--count" => count = Some(words.next().and_then(|s| s.parse::<u64>().ok()).ok_or("--count needs N")?),
				"--if" => condition = Some(words.next().ok_or("--if needs a condition")?),
				"--log" => message = Some(words.next().ok_or("--log needs a message")?),
				_ => places.push(word)
			}
		}
		if places.is_empty() {
			return Err("Usage: trace LOCATION... [--by EXPR|caller] [--for S] [--count N] [--if COND] [--log MESSAGE]".into());
		}
		if by.is_some() && message.is_some() {
			return Err("--by and --log cannot be used together.".into());
		}
		let format = match (&by, &message) {
			(Some(by), _) if by != "caller" => format!("{{{}}}", by),
			(_, Some(message)) => message.clone(),
			_ => String::new()
		};
		let mut indexes = vec![];
		for place in &places {
			let what = self.location(place)?;
			let index = self.breaks.add(what, Role::Internal, condition.clone());
			self.breaks.list[index].role = Role::Log(format.clone());
			let placed = self.place(index);
			self.breaks.list[index].role = Role::Internal;
			if let Err(e) = placed {
				self.drop_internal();
				return Err(e);
			}
			indexes.push(index);
			let spot = self.breaks.list[index].place();
			self.say(&format!("tracing {}", spot));
		}
		let until = duration.map(|d| Instant::now() + d);
		let mut hits: u64 = 0;
		let mut counted: HashMap<String, u64> = HashMap::new();
		let started = Instant::now();
		let mut last_count = Instant::now();
		let by_caller = by.as_deref() == Some("caller");
		let counting = by.is_some();
		let interactive = self.reader.interactive && self.screen.is_none();
		input::clear_interrupt();
		let ended = loop {
			if until.is_some_and(|until| Instant::now() >= until) {
				break "time";
			}
			if count.is_some_and(|count| hits >= count) {
				break "count";
			}
			if self.attached.is_none() {
				break "world";
			}
			match self.next_event(Some(Duration::from_millis(100))) {
				Some(Input::Interrupt) => {
					input::clear_interrupt();
					break "interrupted";
				}
				Some(Input::World {
					generation,
					event: Response::Log {
						message,
						file,
						line,
						proc,
						caller
					},
					..
				}) if generation == self.generation => {
					hits += 1;
					let called_by = caller.as_ref().map_or_else(|| "BYOND or spawn (no DM caller)".to_owned(), place);
					if counting {
						let key = if by_caller { called_by } else { message };
						*counted.entry(key).or_default() += 1;
						if interactive && last_count.elapsed() > Duration::from_millis(250) {
							last_count = Instant::now();
							print!("\r{} hits", hits);
							let _ = std::io::Write::flush(&mut std::io::stdout());
						}
					} else if !format.is_empty() {
						self.say(&message);
					} else {
						let at = match (&file, line) {
							(Some(file), Some(line)) => format!("{}:{}", file, line),
							_ => String::new()
						};
						self.say(&format!("{}  {}, called by {}", crate::cli::proc_name(&proc), at, called_by));
					}
				}
				Some(Input::Complete { reply, .. }) => {
					let _ = reply.send(vec![]);
				}
				Some(input @ (Input::Line(_) | Input::Cancelled | Input::Ended)) => self.deferred.push_back(input),
				Some(other) => self.handle(other),
				None => self.tick()
			}
		};
		if interactive && counting {
			print!("\r\x1b[K");
		}
		let mut skipped = 0;
		for index in indexes.into_iter().rev() {
			for claim in self.breaks.list.get(index).map(|b| b.claims.clone()).unwrap_or_default() {
				if let Ok(n) = self.world().and_then(|world| {
					use auxtools_cli::client::ops::Operations;
					world.remove_breakpoint(claim.id)
				}) {
					skipped += n;
				}
			}
			if let Some(b) = self.breaks.list.get_mut(index) {
				b.claims.clear();
			}
		}
		self.drop_internal();
		let mut table: Vec<(String, u64)> = counted.into_iter().collect();
		table.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
		let width = table.iter().map(|(_, n)| n.to_string().len()).max().unwrap_or(1);
		for (value, n) in &table {
			self.say(&format!("{:>width$}  {}", n, value));
		}
		let skipped = if skipped > 0 { format!(", {} skipped", skipped) } else { String::new() };
		self.say(&format!(
			"summary: {} in {:.1}s{} (ended: {})",
			plural(hits as usize, "hit", "hits"),
			started.elapsed().as_secs_f64(),
			skipped,
			ended
		));
		Ok(())
	}

	fn drop_internal(&mut self) {
		self.breaks.list.retain(|b| b.role != Role::Internal);
	}

	pub fn cmd_profile(&mut self, args: &str) -> Result<()> {
		let mut words = shell_words(args).into_iter();
		let mut profile = args::Profile {
			procs: vec![],
			duration: None,
			top: args::DEFAULT_TOP,
			html: None,
			json: false
		};
		while let Some(word) = words.next() {
			match word.as_str() {
				"--for" => {
					profile.duration = Some(Duration::from_secs_f64(
						words.next().and_then(|s| s.parse().ok()).ok_or("--for needs SECONDS")?
					))
				}
				"--top" => profile.top = words.next().and_then(|s| s.parse().ok()).ok_or("--top needs N")?,
				"--html" => profile.html = Some(words.next().ok_or("--html needs FILE")?.into()),
				"--json" => profile.json = true,
				_ => profile.procs.push(word)
			}
		}
		self.world()?;
		if profile.duration.is_none() {
			self.say("Profiling until Ctrl-C.");
		}
		input::clear_interrupt();
		let mut attached = self.attached.take().unwrap();
		let result = self.said_by(|| crate::cli::profile::profile(&mut attached.world, &profile));
		self.attached = Some(attached);
		input::clear_interrupt();
		result
	}

	pub fn cmd_reload(&mut self, args: &str) -> Result<()> {
		match args.trim() {
			"wait" => {}
			"" => return Err("Hot reload runs in the launcher when you save source files. Use 'reload wait' to wait for the next one.".into()),
			other => return Err(format!("reload: unknown argument '{}'. Use 'reload wait'.", other).into())
		}
		self.world()?;
		self.say("Waiting for the next hot reload (Ctrl-C stops waiting)...");
		let before = self.attached.as_ref().map_or(0, |a| a.journal_after);
		self.reload_seen = None;
		let deadline = self.timeout.filter(|_| self.batch).map(|t| Instant::now() + t);
		let result = self.foreground(move |repl, input| {
			if let Input::World {
				event: Response::Journaled(entry),
				..
			} = &input
			{
				if entry.number > before && matches!(entry.event, JournalEvent::Reload { .. }) {
					repl.reload_seen = Some(entry.clone());
					repl.foreground_done = true;
				}
			}
			if deadline.is_some_and(|d| Instant::now() >= d) {
				repl.foreground_done = true;
			}
			Some(input)
		});
		result?;
		match self.reload_seen.take() {
			Some(entry) => {
				self.say(&log::block(&entry));
				match entry.event {
					JournalEvent::Reload { applied: true, failures, .. } if failures.is_empty() => Ok(()),
					JournalEvent::Reload { applied: true, .. } => Err("the hot reload was partially applied".into()),
					_ => Err("the hot reload was rejected".into())
				}
			}
			None if deadline.is_some() => Err(Failure(crate::cli::TIMED_OUT, "timed out waiting for a hot reload".to_owned())),
			None => Ok(())
		}
	}

	pub fn cmd_reboot(&mut self) -> Result<()> {
		self.world()?;
		if !self.confirm("Reboot the world? Every player reconnects and the world's state is lost.") {
			return Err(Failure(0, "Not confirmed.".to_owned()));
		}
		self.tell(&auxtools_cli::client::ops::Ending::Reboot.request())?;
		self.say("Rebooting the world...");
		Ok(())
	}

	pub fn cmd_reconnect(&mut self) -> Result<()> {
		let lost = self.attached.as_ref().is_some_and(|a| a.reconnecting.is_some());
		if lost {
			return self.reconnect_debugger();
		}
		match self.ask(Request::Reconnect)? {
			Response::Reconnect(Ok(Reconnected::Clients(n))) => self.say(&format!("Asked {} to reconnect.", plural(n as usize, "client", "clients"))),
			Response::Reconnect(Ok(Reconnected::Hosted)) => {
				self.say("DreamSeeker hosts this world, so it cannot reconnect its clients; use 'reboot' instead.")
			}
			Response::Reconnect(Err(why)) => return Err(format!("Cannot reconnect clients: {}", why).into()),
			other => return Err(unexpected(&other))
		}
		Ok(())
	}
}

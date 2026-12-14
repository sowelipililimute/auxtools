use auxtools_cli::client::ops::{Operations, Placed, Trigger};
use auxtools_protocol::*;

use super::{plural, values, Repl, Tone};
use crate::cli::{proc_name, proc_ref, Failure, Place, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
	Line { file: String, line: u32 },
	Proc { proc: ProcRef, all: bool },
	Watch { expression: String },
	Catch(Catch)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Catch {
	Runtime { filter: RuntimeFilter, text: String, caught: bool },
	Reboot,
	Reload
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
	Break,
	Temporary,
	Log(String),
	Internal
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
	pub id: u32,
	pub at: InstructionRef,
	pub file: Option<String>,
	pub line: Option<u32>
}

#[derive(Clone, Debug)]
pub struct Breakpoint {
	pub number: u32,
	pub what: What,
	pub role: Role,
	pub enabled: bool,
	pub once: bool,
	pub condition: Option<String>,
	pub hits: Option<(HitCondition, String)>,
	pub ignore: u32,
	pub hit_count: u32,
	pub commands: Vec<String>,
	pub claims: Vec<Claim>,
	pub watch: Option<u32>,
	pub pending: Option<String>,
	pub definitions: Option<u32>
}

impl Breakpoint {
	pub const fn is_catch(&self) -> bool {
		matches!(self.what, What::Catch(_))
	}

	pub const fn kind(&self) -> &'static str {
		match (&self.what, &self.role) {
			(What::Watch { .. }, _) => "watchpoint",
			(What::Catch(_), _) => "catchpoint",
			(_, Role::Log(_)) => "dprintf",
			_ => "breakpoint"
		}
	}

	pub fn title(&self) -> String {
		match (&self.what, &self.role) {
			(What::Watch { .. }, _) => format!("Watchpoint {}", self.number),
			(What::Catch(_), _) => format!("Catchpoint {}", self.number),
			(_, Role::Log(_)) => format!("Dprintf {}", self.number),
			(_, Role::Temporary) => format!("Temporary breakpoint {}", self.number),
			_ => format!("Breakpoint {}", self.number)
		}
	}

	pub fn asked(&self) -> String {
		match &self.what {
			What::Line { file, line } => format!("{}:{}", file, line),
			What::Proc { proc, .. } => proc_name(proc),
			What::Watch { expression } => expression.clone(),
			What::Catch(Catch::Runtime { text, caught, .. }) => {
				let filter = if text.is_empty() {
					String::new()
				} else {
					format!(" matching {:?}", text)
				};
				format!("{}runtime errors{}", if *caught { "caught and uncaught " } else { "" }, filter)
			}
			What::Catch(Catch::Reboot) => "world reboot".to_owned(),
			What::Catch(Catch::Reload) => "hot reload".to_owned()
		}
	}

	pub fn place(&self) -> String {
		if let Some(claim) = self.claims.first() {
			let line_place = matches!(self.what, What::Line { .. });
			let base = match (&claim.file, claim.line) {
				(Some(file), Some(line)) if line_place => format!("{}:{}", file, line),
				_ => proc_name(&claim.at.proc)
			};
			return match self.definitions {
				Some(n) if n > 1 => format!("{} ({} definitions)", base, n),
				_ if self.claims.len() > 1 && line_place => format!("{} ({} places)", base, self.claims.len()),
				_ => base
			};
		}
		self.asked()
	}

	fn trigger(&self) -> Trigger {
		Trigger {
			condition: self.condition.clone(),
			hit: self.hits.as_ref().map(|(hit, _)| *hit)
		}
	}

	fn log(&self) -> Option<Vec<LogPart>> {
		match &self.role {
			Role::Log(format) => Some(LogPart::parse(format)),
			_ => None
		}
	}

	pub fn command_line(&self) -> String {
		let condition = self.condition.as_ref().map(|c| format!(" if {}", c)).unwrap_or_default();
		match (&self.what, &self.role) {
			(What::Watch { expression }, _) => format!("watch {}{}", expression, condition),
			(What::Catch(Catch::Runtime { text, caught, .. }), _) => {
				format!(
					"catch runtime{}{}",
					if *caught { " caught" } else { "" },
					if text.is_empty() { String::new() } else { format!(" {}", text) }
				)
			}
			(What::Catch(Catch::Reboot), _) => "catch reboot".to_owned(),
			(What::Catch(Catch::Reload), _) => "catch reload".to_owned(),
			(_, Role::Log(format)) => format!("dprintf {}, {}{}", self.asked(), values::dm_text(format), condition),
			(_, Role::Temporary) => format!("tbreak {}{}", self.asked(), condition),
			_ => format!("break {}{}", self.asked(), condition)
		}
	}
}

#[derive(Default)]
pub struct Breaks {
	pub list: Vec<Breakpoint>,
	numbers: u32,
	claims: u32,
	pub last: Option<u32>
}

impl Breaks {
	pub const fn next_claim(&mut self) -> u32 {
		self.claims += 1;
		self.claims
	}

	pub fn add(&mut self, what: What, role: Role, condition: Option<String>) -> usize {
		let number = if role == Role::Internal {
			0
		} else {
			self.numbers += 1;
			self.last = Some(self.numbers);
			self.numbers
		};
		self.list.push(Breakpoint {
			number,
			what,
			role,
			enabled: true,
			once: false,
			condition,
			hits: None,
			ignore: 0,
			hit_count: 0,
			commands: vec![],
			claims: vec![],
			watch: None,
			pending: None,
			definitions: None
		});
		self.list.len() - 1
	}

	pub fn index(&self, number: u32) -> Option<usize> {
		self.list.iter().position(|b| b.number == number && b.role != Role::Internal)
	}

	pub fn catches_reboot(&self) -> bool {
		self.list.iter().any(|b| b.enabled && b.what == What::Catch(Catch::Reboot))
	}

	pub fn catches_reload(&self) -> bool {
		self.list.iter().any(|b| b.enabled && b.what == What::Catch(Catch::Reload))
	}

	pub fn forget_placements(&mut self) {
		for breakpoint in &mut self.list {
			breakpoint.claims.clear();
			breakpoint.watch = None;
		}
	}

	pub fn by_claims(&self, claims: &[u32]) -> Vec<usize> {
		(0..self.list.len())
			.filter(|&i| self.list[i].claims.iter().any(|claim| claims.contains(&claim.id)))
			.collect()
	}

	pub fn by_watches(&self, changes: &[DataChange]) -> Vec<usize> {
		(0..self.list.len())
			.filter(|&i| self.list[i].watch.is_some_and(|id| changes.iter().any(|change| change.id == id)))
			.collect()
	}

	pub fn catching(&self, message: &str, caught: bool) -> Vec<usize> {
		(0..self.list.len())
			.filter(|&i| {
				let b = &self.list[i];
				b.enabled
					&& matches!(&b.what, What::Catch(Catch::Runtime { filter, caught: takes_caught, .. }) if (*takes_caught || !caught) && filter.takes(message))
			})
			.collect()
	}

	pub fn count_log(&mut self, proc: &ProcRef, file: Option<&str>, line: Option<u32>) {
		for b in &mut self.list {
			if matches!(b.role, Role::Log(_))
				&& b.claims.iter().any(|claim| {
					claim.at.proc.path == proc.path && (matches!(b.what, What::Proc { .. }) || (claim.file.as_deref() == file && claim.line == line))
				}) {
				b.hit_count += 1;
				return;
			}
		}
	}

	pub fn condition_failure(&self, message: &str) -> String {
		let condition = message.split('`').nth(1);
		let error = message
			.split_once(" failed: ")
			.map(|(_, rest)| rest.split(". Hits where").next().unwrap_or(rest));
		let (Some(condition), Some(error)) = (condition, error) else {
			return message.to_owned();
		};
		let place = message
			.strip_prefix("Breakpoint at ")
			.and_then(|rest| rest.split_once(':').map(|(file, rest)| (file, rest.split(':').next().unwrap_or(rest))));
		let found = self.list.iter().find(|b| {
			b.condition.as_deref() == Some(condition)
				&& place.is_none_or(|(file, line)| {
					b.claims
						.iter()
						.any(|claim| claim.file.as_deref() == Some(file) && claim.line.map(|l| l.to_string()).as_deref() == Some(line))
				})
		});
		match found {
			Some(b) => format!("{}: condition raised a runtime error: {}; hit skipped (shown once)", b.title(), error),
			None => message.to_owned()
		}
	}

	pub fn watch_ended(&mut self, id: u32) -> Option<u32> {
		let at = self.list.iter().position(|b| b.watch == Some(id))?;
		Some(self.list.remove(at).number)
	}

	fn runtime_filters(&self) -> (Option<RuntimeFilter>, Option<RuntimeFilter>) {
		let filters: Vec<(&RuntimeFilter, bool)> = self
			.list
			.iter()
			.filter(|b| b.enabled)
			.filter_map(|b| match &b.what {
				What::Catch(Catch::Runtime { filter, caught, .. }) => Some((filter, *caught)),
				_ => None
			})
			.collect();
		let union = |filters: Vec<&RuntimeFilter>| -> Option<RuntimeFilter> {
			let first = filters.first()?;
			if filters.iter().any(|f| f.with.is_empty()) {
				return Some(RuntimeFilter {
					with: vec![],
					without: first
						.without
						.iter()
						.filter(|w| filters.iter().all(|f| f.without.contains(w)))
						.cloned()
						.collect()
				});
			}
			Some(RuntimeFilter {
				with: filters.iter().flat_map(|f| f.with.iter().cloned()).collect(),
				without: first
					.without
					.iter()
					.filter(|w| filters.iter().all(|f| f.without.contains(w)))
					.cloned()
					.collect()
			})
		};
		(
			union(filters.iter().map(|(f, _)| *f).collect()),
			union(filters.iter().filter(|(_, caught)| *caught).map(|(f, _)| *f).collect())
		)
	}
}

pub fn numbers(text: &str, last: Option<u32>) -> std::result::Result<Vec<u32>, String> {
	let mut found = vec![];
	for word in text.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()) {
		if word == "$bpnum" {
			found.extend(last);
			continue;
		}
		if let Some((from, to)) = word.split_once('-') {
			let (Ok(from), Ok(to)) = (from.parse::<u32>(), to.parse::<u32>()) else {
				return Err(format!("Bad breakpoint range: \"{}\".", word));
			};
			found.extend(from..=to);
			continue;
		}
		found.push(
			word.parse()
				.map_err(|_| format!("Convenience variable must have integer value.\nBad breakpoint argument: '{}'", word))?
		);
	}
	Ok(found)
}

fn split_condition(text: &str) -> (&str, Option<&str>) {
	let text = text.trim();
	if let Some(at) = text.find(" if ") {
		return (text[..at].trim(), Some(text[at + 4..].trim()));
	}
	if let Some(at) = text.find(" if(") {
		return (text[..at].trim(), Some(text[at + 3..].trim()));
	}
	if let Some(rest) = text.strip_prefix("if ") {
		return ("", Some(rest.trim()));
	}
	(text, None)
}

impl Repl {
	pub fn location(&mut self, text: &str) -> Result<What> {
		let text = text.trim();
		if text.is_empty() {
			let frame = self.selected_frame()?;
			return match (frame.file, frame.line) {
				(Some(file), Some(line)) => Ok(What::Line { file, line }),
				_ => Ok(What::Proc {
					proc: frame.instruction.proc,
					all: false
				})
			};
		}
		if let Ok(line) = text.parse::<u32>() {
			let file = self.current_file().ok_or("No current file; give FILE:LINE.")?;
			return Ok(What::Line { file, line });
		}
		match Place::of(text) {
			Ok(Place::Line(file, line)) => Ok(What::Line {
				file: self.relative_file(file),
				line
			}),
			Ok(Place::Proc(_)) => {
				let proc = proc_ref(text)?;
				Ok(What::Proc {
					all: !text.contains('#'),
					proc
				})
			}
			Err(_) => Err(Failure(
				1,
				format!("Invalid location \"{}\": expected FILE:LINE, LINE or /type/proc/name[#N].", text)
			))
		}
	}

	pub fn place(&mut self, index: usize) -> Result<()> {
		let breakpoint = self.breaks.list[index].clone();
		if !breakpoint.enabled || self.attached.is_none() {
			return Ok(());
		}
		self.unplace(index);
		match &breakpoint.what {
			What::Catch(Catch::Runtime { .. }) => return self.catch_runtimes(),
			What::Catch(_) => return Ok(()),
			What::Watch { expression } => {
				let frame_id = self.selected_frame_id_if_paused();
				let trigger = breakpoint.trigger();
				let place = WatchPlace::Expression {
					frame_id,
					expression: self.substitute(expression)?
				};
				let watched = self.world()?.watch(place, &trigger)?;
				return match watched {
					Ok(watch) => {
						self.breaks.list[index].watch = Some(watch.id);
						self.breaks.list[index].pending = None;
						Ok(())
					}
					Err(why) if frame_id.is_none() && why.contains("undefined") => Err(Failure(
						1,
						format!(
							"Cannot watch {}: {}. No frame selected; the world is running. Pause first, or use a global.",
							expression, why
						)
					)),
					Err(why) => Err(Failure(1, format!("Cannot watch {}: {}", expression, why)))
				};
			}
			_ => {}
		}
		let (instructions, definitions) = match self.resolve(&breakpoint.what) {
			Ok(found) => found,
			Err(Failure(_, why)) => {
				self.breaks.list[index].pending = Some(why.clone());
				return Err(Failure(1, why));
			}
		};
		let trigger = breakpoint.trigger();
		let log = breakpoint.log();
		let mut claims = vec![];
		for instruction in instructions {
			let id = self.breaks.next_claim();
			match self.world()?.place_breakpoint(id, &instruction, &trigger, log.clone(), false)? {
				Placed::Set { at, file, line } => claims.push(Claim { id, at, file, line }),
				Placed::Refused(reason) => {
					let world = self.world()?;
					for claim in &claims {
						let _ = world.remove_breakpoint(claim.id);
					}
					return Err(format!("Cannot set {} at {}: {}", breakpoint.kind(), breakpoint.asked(), reason).into());
				}
				Placed::Nowhere => {}
			}
		}
		let b = &mut self.breaks.list[index];
		b.definitions = definitions;
		if claims.is_empty() {
			b.pending = Some("the proc could not be hooked".to_owned());
		} else {
			b.pending = None;
		}
		b.claims = claims;
		Ok(())
	}

	fn resolve(&mut self, what: &What) -> Result<(Vec<InstructionRef>, Option<u32>)> {
		match what {
			What::Line { file, line } => {
				let world = self.world()?;
				let named = world.name_in_world(file, &format!("{}:{}", file, line))?;
				let found = world.locate(&named, *line)?;
				if found.is_empty() {
					let Failure(_, why) = world.nowhere(file, &named, *line)?;
					let why = why
						.trim_start_matches(&format!("cannot set breakpoint at {}:{}: ", file, line))
						.trim_end_matches('.')
						.to_owned();
					return Err(Failure(1, format!("no code at {}:{} in this load ({})", file, line, why)));
				}
				Ok((found, None))
			}
			What::Proc { proc, all } => {
				let info = self
					.world()?
					.find_proc(proc)
					.map_err(|Failure(code, why)| Failure(code, format!("{}: {}", proc_name(proc), why)))?;
				if !*all || info.definitions <= 1 {
					return Ok((
						vec![InstructionRef {
							proc: info.proc,
							offset_words: 0
						}],
						(info.definitions > 1 && *all).then_some(info.definitions)
					));
				}
				let found = (0..info.definitions)
					.map(|override_id| InstructionRef {
						proc: ProcRef {
							path: info.proc.path.clone(),
							override_id
						},
						offset_words: 0
					})
					.collect();
				Ok((found, Some(info.definitions)))
			}
			_ => Ok((vec![], None))
		}
	}

	pub fn unplace(&mut self, index: usize) {
		let claims = std::mem::take(&mut self.breaks.list[index].claims);
		let watch = self.breaks.list[index].watch.take();
		let Some(attached) = self.attached.as_mut().filter(|attached| attached.reconnecting.is_none()) else {
			return;
		};
		for claim in claims {
			let _ = attached.world.remove_breakpoint(claim.id);
		}
		if let Some(id) = watch {
			let _ = attached.world.request(Request::WatchUnset { id });
		}
		if self.breaks.list[index].is_catch() {
			let _ = self.catch_runtimes();
		}
	}

	pub fn unplace_all(&mut self) {
		for index in 0..self.breaks.list.len() {
			let catch = self.breaks.list[index].is_catch();
			if !catch {
				self.unplace(index);
			}
		}
		if self.breaks.list.iter().any(Breakpoint::is_catch) {
			let _ = self.tell(&Request::CatchRuntimes {
				uncaught: None,
				caught: None
			});
		}
	}

	pub fn catch_runtimes(&mut self) -> Result<()> {
		let (uncaught, caught) = self.breaks.runtime_filters();
		if self.attached.is_none() {
			return Ok(());
		}
		self.tell(&Request::CatchRuntimes { uncaught, caught })
	}

	pub fn reapply_all(&mut self, again: bool) {
		self.breaks.list.retain(|b| b.role != Role::Internal);
		let mut lost = vec![];
		for index in 0..self.breaks.list.len() {
			if !self.breaks.list[index].enabled || self.breaks.list[index].is_catch() {
				continue;
			}
			if matches!(self.breaks.list[index].what, What::Watch { .. }) && !again {
				continue;
			}
			if let Err(Failure(_, why)) = self.place(index) {
				lost.push((index, why));
			}
		}
		let _ = self.catch_runtimes();
		let mut gone = vec![];
		for (index, why) in lost {
			let b = &self.breaks.list[index];
			if matches!(b.what, What::Watch { .. }) {
				gone.push(index);
				let text = format!("Watchpoint {} deleted: {}", b.number, why);
				self.event(&self.paint(Tone::Note, &text));
			} else {
				let text = format!("{} at {} does not resolve in this load: {}. It stays pending.", b.title(), b.asked(), why);
				self.event(&self.paint(Tone::Note, &text));
			}
		}
		for index in gone.into_iter().rev() {
			self.breaks.list.remove(index);
		}
	}

	pub fn code_changed(&mut self) {
		let Ok(placed) = self.world().and_then(|world| world.placed_breakpoints()) else {
			return;
		};
		let mut said = vec![];
		for b in &mut self.breaks.list {
			let before = b.place();
			let mut moved = false;
			b.claims.retain_mut(|claim| match placed.iter().find(|p| p.id == claim.id) {
				Some(now) if now.unlinked => {
					moved = true;
					false
				}
				Some(now) => {
					if now.file != claim.file || now.line != claim.line || now.at != claim.at {
						moved = true;
						claim.at = now.at.clone();
						claim.file = now.file.clone();
						claim.line = now.line;
					}
					true
				}
				None => {
					moved = true;
					false
				}
			});
			if moved && b.role != Role::Internal {
				if b.claims.is_empty() {
					b.pending = Some("its code was removed by a hot reload".to_owned());
					said.push(format!("{} at {} no longer has code after the reload; it is pending.", b.title(), before));
				} else if b.place() != before {
					said.push(format!("{} moved from {} to {}.", b.title(), before, b.place()));
				}
			}
		}
		for text in said {
			self.event(&self.paint(Tone::Note, &text));
		}
		let pending: Vec<usize> = (0..self.breaks.list.len())
			.filter(|&i| {
				self.breaks.list[i].enabled
					&& self.breaks.list[i].claims.is_empty()
					&& matches!(self.breaks.list[i].what, What::Line { .. } | What::Proc { .. })
			})
			.collect();
		for index in pending {
			if self.place(index).is_ok() {
				let b = &self.breaks.list[index];
				let text = format!("{} at {} now resolves.", b.title(), b.place());
				self.event(&self.paint(Tone::Note, &text));
			}
		}
		self.sources.forget();
	}

	fn created(&mut self, index: usize, placed: Result<()>) {
		let b = &self.breaks.list[index];
		let title = b.title();
		match placed {
			Ok(()) if self.attached.is_none() => {
				let text = format!("{} at {} (pending: no world attached).", title, b.asked());
				self.say(&text);
			}
			Ok(()) => {
				let mut text = format!("{} at {}", title, b.place());
				if let (What::Line { line, .. }, Some(claim)) = (&b.what, b.claims.first()) {
					if claim.line.is_some_and(|placed| placed != *line) {
						text = format!("{} at {} (moved from {}: no code on that line)", title, b.place(), line);
					}
				}
				if b.claims.first().is_some_and(|claim| claim.at.proc.path == GLOBAL_INIT) {
					text += " (runs only at world startup)";
				}
				self.say(&format!("{}.", text));
			}
			Err(Failure(_, why)) => {
				let text = format!(
					"{} at {} is pending: {}. It will be retried after a reboot or hot reload.",
					title,
					b.asked(),
					why
				);
				self.say(&self.paint(Tone::Note, &text));
			}
		}
	}

	pub fn cmd_break(&mut self, args: &str, role: Role) -> Result<()> {
		let (place, condition) = split_condition(args);
		let what = self.location(place)?;
		let index = self.breaks.add(what, role, condition.map(str::to_owned));
		let placed = self.place(index);
		if matches!(&placed, Err(Failure(_, why)) if why.starts_with("Cannot set")) {
			self.breaks.list.remove(index);
			return placed;
		}
		self.created(index, placed);
		Ok(())
	}

	pub fn cmd_rbreak(&mut self, args: &str) -> Result<()> {
		let (force, pattern) = match args.trim().strip_prefix("-f ") {
			Some(rest) => (true, rest.trim()),
			None => (false, args.trim())
		};
		if pattern.is_empty() {
			return Err("rbreak needs a pattern, such as /obj/machinery/*/proc/process.".into());
		}
		let found = self.symbols.functions(pattern)?;
		if found.is_empty() {
			return Err(format!("No procs match \"{}\".", pattern).into());
		}
		if found.len() > 200 && !force {
			return Err(format!(
				"\"{}\" matches {} procs; refusing over 200. Narrow the pattern or use 'rbreak -f'.",
				pattern,
				found.len()
			)
			.into());
		}
		for proc in found {
			let index = self.breaks.add(
				What::Proc {
					proc: ProcRef { path: proc, override_id: 0 },
					all: true
				},
				Role::Break,
				None
			);
			let placed = self.place(index);
			self.created(index, placed);
		}
		Ok(())
	}

	pub fn cmd_dprintf(&mut self, args: &str) -> Result<()> {
		let Some((place, format)) = args.split_once(',') else {
			return Err("Usage: dprintf LOCATION, \"FORMAT\" — for example dprintf /mob/proc/death, \"died: {src}\"".into());
		};
		let format = format.trim();
		let (format, condition) = split_format(format);
		let what = self.location(place)?;
		let index = self.breaks.add(what, Role::Log(format), condition);
		let placed = self.place(index);
		if matches!(&placed, Err(Failure(_, why)) if why.starts_with("Cannot set")) {
			self.breaks.list.remove(index);
			return placed;
		}
		self.created(index, placed);
		Ok(())
	}

	pub fn cmd_watch(&mut self, args: &str) -> Result<()> {
		let (expression, condition) = split_condition(args);
		if expression.is_empty() {
			return Err("Argument required (expression to watch).".into());
		}
		self.world()?;
		self.substitute(expression)?;
		let index = self.breaks.add(
			What::Watch {
				expression: expression.to_owned()
			},
			Role::Break,
			condition.map(str::to_owned)
		);
		if let Err(e) = self.place(index) {
			self.breaks.list.remove(index);
			self.breaks.last = None;
			return Err(e);
		}
		let number = self.breaks.list[index].number;
		self.say(&format!("Watchpoint {}: {}", number, expression));
		Ok(())
	}

	pub fn cmd_catch(&mut self, args: &str) -> Result<()> {
		let mut words = args.trim().splitn(2, char::is_whitespace);
		let what = words.next().unwrap_or("");
		let rest = words.next().unwrap_or("").trim();
		let catch = match what {
			"runtime" | "runtimes" | "exception" | "throw" => {
				let (caught, text) = match rest.strip_prefix("caught") {
					Some(more) if more.is_empty() || more.starts_with(' ') => (true, more.trim()),
					_ => (false, rest)
				};
				let text = text.trim_matches('\'').trim_matches('"').to_owned();
				Catch::Runtime {
					filter: RuntimeFilter::parse(&text),
					text,
					caught
				}
			}
			"reboot" => Catch::Reboot,
			"reload" => Catch::Reload,
			"" => return Err("catch needs an event: runtime [caught] [FILTER], reboot, or reload.".into()),
			other => {
				return Err(format!(
					"Catching \"{}\" is not supported in BYOND; catchable events are runtime [caught] [FILTER], reboot and reload.",
					other
				)
				.into())
			}
		};
		let index = self.breaks.add(What::Catch(catch.clone()), Role::Break, None);
		if self.attached.is_some() {
			self.catch_runtimes()?;
		}
		let b = &self.breaks.list[index];
		let note = match catch {
			Catch::Reboot => " — pauses as soon as a rebooted world accepts the debugger; the debug server cannot stop before world/New() runs",
			Catch::Reload => " — pauses just after a hot reload is applied",
			Catch::Runtime { .. } => ""
		};
		let text = format!("Catchpoint {} ({}){}", b.number, b.asked(), note);
		self.say(&text);
		Ok(())
	}

	fn numbered(&self, text: &str) -> Result<usize> {
		let number = numbers(text, self.breaks.last)?
			.first()
			.copied()
			.ok_or("Argument required (breakpoint number).")?;
		self.breaks
			.index(number)
			.ok_or_else(|| format!("No breakpoint number {}.", number).into())
	}

	pub fn cmd_condition(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let (number, condition) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
		let index = self.numbered(number)?;
		let condition = condition.trim();
		self.breaks.list[index].condition = (!condition.is_empty()).then(|| condition.to_owned());
		self.retrigger(index)?;
		let b = &self.breaks.list[index];
		if condition.is_empty() {
			let text = format!("{} now unconditional.", b.title());
			self.say(&text);
		}
		Ok(())
	}

	fn retrigger(&mut self, index: usize) -> Result<()> {
		let b = self.breaks.list[index].clone();
		if self.attached.is_none() || !b.enabled {
			return Ok(());
		}
		if let Some(id) = b.watch {
			let request = Request::WatchTrigger {
				id,
				condition: b.condition.clone(),
				hit: b.hits.as_ref().map(|(hit, _)| *hit)
			};
			return match self.ask(request)? {
				Response::WatchSet(Err(why)) => Err(why.into()),
				_ => Ok(())
			};
		}
		let trigger = b.trigger();
		for claim in &b.claims {
			match self.world()?.edit_breakpoint(claim.id, &trigger, b.log())? {
				Placed::Refused(why) => return Err(format!("Cannot use that condition: {}", why).into()),
				Placed::Nowhere | Placed::Set { .. } => {}
			}
		}
		Ok(())
	}

	pub fn cmd_ignore(&mut self, args: &str) -> Result<()> {
		let mut words = args.split_whitespace();
		let index = self.numbered(words.next().unwrap_or(""))?;
		let count: u32 = words.next().and_then(|n| n.parse().ok()).ok_or("Usage: ignore N COUNT")?;
		self.breaks.list[index].ignore = count;
		let b = &self.breaks.list[index];
		let text = match count {
			0 => format!("Will stop next time {} is reached.", b.title().to_lowercase()),
			n => format!(
				"Will ignore next {} of {}.",
				plural(n as usize, "crossing", "crossings"),
				b.title().to_lowercase()
			)
		};
		self.say(&text);
		Ok(())
	}

	pub fn cmd_hits(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let (number, text) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
		let index = self.numbered(number)?;
		let text = text.trim();
		self.breaks.list[index].hits = if text.is_empty() {
			None
		} else {
			Some((HitCondition::parse(text)?, text.to_owned()))
		};
		self.retrigger(index)?;
		let b = &self.breaks.list[index];
		let text = match &b.hits {
			Some((_, text)) => format!("{} stops only on hits {} (counted from 1, reset now).", b.title(), text),
			None => format!("{} stops on every hit.", b.title())
		};
		self.say(&text);
		Ok(())
	}

	pub fn cmd_commands(&mut self, args: &str) -> Result<()> {
		let index = if args.trim().is_empty() {
			self.breaks.last.and_then(|n| self.breaks.index(n)).ok_or("No breakpoints specified.")?
		} else {
			self.numbered(args)?
		};
		let number = self.breaks.list[index].number;
		if self.sourcing == 0 && !self.batch {
			self.say(&format!(
				"Type commands for breakpoint(s) {}, one per line.\nEnd with a line saying just \"end\".",
				number
			));
		}
		let lines = self.read_block(">");
		if let Some(index) = self.breaks.index(number) {
			self.breaks.list[index].commands = lines;
		}
		Ok(())
	}

	pub fn cmd_delete(&mut self, args: &str) -> Result<()> {
		let args = args.trim().trim_start_matches("breakpoints").trim();
		if args.is_empty() {
			if self.breaks.list.iter().all(|b| b.role == Role::Internal) {
				return Ok(());
			}
			if !self.confirm("Delete all breakpoints, watchpoints, dprintfs and catchpoints?") {
				return Ok(());
			}
			while let Some(index) = self.breaks.list.iter().rposition(|b| b.role != Role::Internal) {
				self.delete_index(index);
			}
			return Ok(());
		}
		for number in numbers(args, self.breaks.last)? {
			match self.breaks.index(number) {
				Some(index) => self.delete_index(index),
				None => self.fail(&format!("No breakpoint number {}.", number))
			}
		}
		Ok(())
	}

	pub fn delete_index(&mut self, index: usize) {
		self.unplace(index);
		let catch = self.breaks.list[index].is_catch();
		self.breaks.list.remove(index);
		if catch {
			let _ = self.catch_runtimes();
		}
	}

	pub fn cmd_enable(&mut self, args: &str, enabled: bool) -> Result<()> {
		let args = args.trim();
		let (once, args) = match args.strip_prefix("once") {
			Some(rest) if enabled => (true, rest.trim()),
			_ => (false, args.trim_start_matches("breakpoints").trim())
		};
		let indexes: Vec<usize> = if args.is_empty() {
			(0..self.breaks.list.len())
				.filter(|&i| self.breaks.list[i].role != Role::Internal)
				.collect()
		} else {
			let mut found = vec![];
			for number in numbers(args, self.breaks.last)? {
				match self.breaks.index(number) {
					Some(index) => found.push(index),
					None => self.fail(&format!("No breakpoint number {}.", number))
				}
			}
			found
		};
		for index in indexes {
			let was = self.breaks.list[index].enabled;
			self.breaks.list[index].enabled = enabled;
			self.breaks.list[index].once = once;
			if was && !enabled {
				self.unplace(index);
				if self.breaks.list[index].is_catch() {
					let _ = self.catch_runtimes();
				}
			} else if enabled && (!was || self.breaks.list[index].claims.is_empty()) {
				if let Err(Failure(_, why)) = self.place(index) {
					let title = self.breaks.list[index].title();
					self.fail(&format!("{} stays pending: {}", title, why));
				}
			}
		}
		Ok(())
	}

	pub fn info_breakpoints(&mut self, args: &str) -> Result<()> {
		let wanted = numbers(args, self.breaks.last)?;
		let watches_only = false;
		let shown: Vec<Breakpoint> = self
			.breaks
			.list
			.iter()
			.filter(|b| b.role != Role::Internal && (wanted.is_empty() || wanted.contains(&b.number)) && (!watches_only || b.kind() == "watchpoint"))
			.cloned()
			.collect();
		if shown.is_empty() {
			self.say("No breakpoints, watchpoints, dprintfs or catchpoints.");
			return Ok(());
		}
		self.say(&self.paint(Tone::Title, "Num     Type           Disp Enb What"));
		for b in shown {
			let disp = match (&b.role, b.once) {
				(Role::Temporary, _) => "del ",
				(_, true) => "dis ",
				_ => "keep"
			};
			let placed = self.attached.is_some() && (b.claims.is_empty() && b.watch.is_none()) && !b.is_catch();
			let what = if placed { format!("<pending> {}", b.asked()) } else { b.place() };
			self.say(&format!(
				"{:<7} {:<14} {} {:<3} {}",
				b.number,
				b.kind(),
				disp,
				if b.enabled { "y" } else { "n" },
				what
			));
			if let Role::Log(format) = &b.role {
				self.say(&format!("        {}", values::dm_text(format)));
			}
			if let Some(condition) = &b.condition {
				self.say(&format!("\tstop only if {}", condition));
			}
			if let Some((_, hits)) = &b.hits {
				self.say(&format!("\tstop only on hits {}", hits));
			}
			if b.hit_count > 0 {
				let what = if matches!(b.role, Role::Log(_)) { "dprintf" } else { b.kind() };
				self.say(&format!("\t{} already hit {}", what, plural(b.hit_count as usize, "time", "times")));
			}
			if b.ignore > 0 {
				self.say(&format!("\tWill ignore next {}.", plural(b.ignore as usize, "crossing", "crossings")));
			}
			if let Some(why) = b.pending.as_ref().filter(|_| placed) {
				self.say(&format!("\tpending: {}", why));
			}
			for command in &b.commands {
				self.say(&format!("        {}", command));
			}
		}
		Ok(())
	}

	pub fn save_breakpoints(&mut self, file: &str) -> Result<()> {
		let file = file.trim();
		if file.is_empty() {
			return Err("Argument required (file name in which to save).".into());
		}
		let mut text = String::new();
		for b in self.breaks.list.iter().filter(|b| b.role != Role::Internal) {
			text += &b.command_line();
			text.push('\n');
			if let Some((_, hits)) = &b.hits {
				text += &format!("hits $bpnum {}\n", hits);
			}
			if b.ignore > 0 {
				text += &format!("ignore $bpnum {}\n", b.ignore);
			}
			if !b.commands.is_empty() {
				text += "commands\n";
				for command in &b.commands {
					text += &format!("  {}\n", command);
				}
				text += "end\n";
			}
			if !b.enabled {
				text += "disable $bpnum\n";
			}
		}
		std::fs::write(file, text).map_err(|e| format!("Cannot write {}: {}", file, e))?;
		self.say(&format!("Saved to file '{}'.", file));
		Ok(())
	}
}

fn split_format(text: &str) -> (String, Option<String>) {
	let text = text.trim();
	if let Some(rest) = text.strip_prefix('"') {
		let mut escaped = false;
		for (at, c) in rest.char_indices() {
			match c {
				_ if escaped => escaped = false,
				'\\' => escaped = true,
				'"' => {
					let format = unescape(&rest[..at]);
					let after = rest[at + 1..].trim();
					let condition = after.strip_prefix("if").map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
					return (format, condition);
				}
				_ => {}
			}
		}
	}
	(text.to_owned(), None)
}

fn unescape(text: &str) -> String {
	let mut out = String::new();
	let mut chars = text.chars();
	while let Some(c) = chars.next() {
		if c != '\\' {
			out.push(c);
			continue;
		}
		match chars.next() {
			Some('n') => out.push('\n'),
			Some('t') => out.push('\t'),
			Some(other) => out.push(other),
			None => {}
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::{numbers, split_condition, split_format};

	#[test]
	fn a_condition_follows_if() {
		assert_eq!(split_condition("code/a.dm:12 if x > 1"), ("code/a.dm:12", Some("x > 1")));
		assert_eq!(split_condition("/proc/f"), ("/proc/f", None));
		assert_eq!(split_condition("if y"), ("", Some("y")));
	}

	#[test]
	fn a_dprintf_format_is_a_dm_string() {
		assert_eq!(split_format("\"death: {src} \\\"x\\\"\""), ("death: {src} \"x\"".to_owned(), None));
		assert_eq!(split_format("\"hit\" if a == 1"), ("hit".to_owned(), Some("a == 1".to_owned())));
	}

	#[test]
	fn breakpoint_numbers_can_be_ranges() {
		assert_eq!(numbers("1 3-5", None).unwrap(), [1, 3, 4, 5]);
		assert_eq!(numbers("$bpnum", Some(7)).unwrap(), [7]);
		assert!(numbers("x", None).is_err());
	}
}

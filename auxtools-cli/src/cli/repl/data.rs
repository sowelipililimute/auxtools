use std::{collections::HashMap, time::Duration};

use auxtools_protocol::*;

use super::{
	input::{self, Input},
	values::{self, Shape},
	Repl, Tone
};
use crate::cli::{json, unexpected, Failure, Result};

#[derive(Clone, Debug)]
pub struct Held {
	pub value: Rendered,
	pub reference: Option<String>,
	pub load: Option<(u32, u64)>
}

#[derive(Default)]
pub struct History {
	pub entries: Vec<Held>,
	pub convenience: HashMap<String, Held>,
	pub world: u64
}

impl History {
	pub const fn forget_world(&mut self) {
		self.world += 1;
	}
}

pub struct Display {
	pub number: u32,
	pub expression: String,
	pub format: String,
	pub enabled: bool
}

#[derive(Default)]
pub struct Displays {
	pub list: Vec<Display>,
	numbers: u32
}

const UNAVAILABLE: &[&str] = &["..()", "__FILE__", "__LINE__", "__PROC__", "__TYPE__"];

#[derive(Clone, Copy, Default)]
pub struct Format {
	pub hex: bool,
	pub json: bool,
	pub vars: bool,
	pub all_vars: bool
}

pub fn format_of(args: &str) -> std::result::Result<(Format, &str), String> {
	let mut format = Format::default();
	let Some(rest) = args.strip_prefix('/') else {
		let args = args.trim();
		if let Some(rest) = args.strip_prefix('*') {
			format.vars = true;
			return Ok((format, rest.trim()));
		}
		return Ok((format, args));
	};
	let (letters, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
	for letter in letters.chars() {
		match letter {
			'x' => format.hex = true,
			'j' => format.json = true,
			'v' => format.vars = true,
			'V' => {
				format.vars = true;
				format.all_vars = true;
			}
			'd' | 'u' => {}
			other => return Err(format!("Undefined output format \"{}\".", other))
		}
	}
	let rest = rest.trim();
	if let Some(more) = rest.strip_prefix('*') {
		format.vars = true;
		return Ok((format, more.trim()));
	}
	Ok((format, rest))
}

pub fn unavailable(expression: &str) -> Option<&'static str> {
	UNAVAILABLE.iter().copied().find(|word| {
		let mut rest = expression;
		while let Some(at) = rest.find(word) {
			let before = rest[..at].chars().last();
			let after = rest[at + word.len()..].chars().next();
			let bounded = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
			if (word.starts_with('.') || bounded(before)) && (word.ends_with(')') || bounded(after)) {
				return true;
			}
			rest = &rest[at + word.len()..];
		}
		false
	})
}

pub fn assignment(text: &str) -> Option<(&str, &str)> {
	let bytes = text.as_bytes();
	let mut depth = 0i32;
	let mut quoted = false;
	for (at, &c) in bytes.iter().enumerate() {
		match c {
			b'"' => quoted = !quoted,
			_ if quoted => {}
			b'(' | b'[' => depth += 1,
			b')' | b']' => depth -= 1,
			b'=' if depth == 0 => {
				let before = at.checked_sub(1).map(|i| bytes[i]);
				let after = bytes.get(at + 1).copied();
				if matches!(
					before,
					Some(b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'|' | b'&' | b'^' | b'%' | b':')
				) || after == Some(b'=')
				{
					continue;
				}
				return Some((text[..at].trim(), text[at + 1..].trim()));
			}
			_ => {}
		}
	}
	None
}

enum Token {
	Text(String),
	Var(Var)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Var {
	Last(usize),
	Number(usize),
	Named(String)
}

fn tokens(expression: &str) -> Vec<Token> {
	let mut out = vec![];
	let mut text = String::new();
	let mut chars = expression.char_indices().peekable();
	let mut quoted = false;
	let mut escaped = false;
	while let Some((_, c)) = chars.next() {
		if quoted {
			text.push(c);
			match c {
				_ if escaped => escaped = false,
				'\\' => escaped = true,
				'"' => quoted = false,
				_ => {}
			}
			continue;
		}
		if c == '"' {
			quoted = true;
			text.push(c);
			continue;
		}
		if c != '$' {
			text.push(c);
			continue;
		}
		let var = if chars.peek().is_some_and(|(_, c)| *c == '$') {
			chars.next();
			let mut digits = String::new();
			while let Some((_, d)) = chars.peek().filter(|(_, d)| d.is_ascii_digit()) {
				digits.push(*d);
				chars.next();
			}
			Var::Last(if digits.is_empty() { 1 } else { digits.parse().unwrap_or(1) })
		} else if chars.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
			let mut digits = String::new();
			while let Some((_, d)) = chars.peek().filter(|(_, d)| d.is_ascii_digit()) {
				digits.push(*d);
				chars.next();
			}
			Var::Number(digits.parse().unwrap_or(0))
		} else if chars.peek().is_some_and(|(_, c)| c.is_alphabetic() || *c == '_') {
			let mut name = String::new();
			while let Some((_, d)) = chars.peek().filter(|(_, d)| d.is_alphanumeric() || *d == '_') {
				name.push(*d);
				chars.next();
			}
			Var::Named(name)
		} else {
			Var::Last(0)
		};
		out.push(Token::Text(std::mem::take(&mut text)));
		out.push(Token::Var(var));
	}
	out.push(Token::Text(text));
	out
}

fn wrapped(expression: &str) -> String {
	format!(
		"var/auxtools_value = ({})\nreturn list(auxtools_value, isnum(auxtools_value) || istext(auxtools_value) || isnull(auxtools_value) ? null : \
		 \"\\ref[auxtools_value]\")",
		expression
	)
}

impl Repl {
	pub const fn shape(&self, hex: bool) -> Shape {
		Shape {
			elements: self.settings.elements,
			characters: self.settings.characters,
			hex
		}
	}

	fn load_mark(&self) -> Option<(u32, u64)> {
		self.attached.as_ref().map(|a| (a.load, self.history.world))
	}

	fn held(&self, var: &Var) -> Result<(String, Held)> {
		let count = self.history.entries.len();
		let (name, found) = match var {
			Var::Last(back) => {
				let name = match back {
					0 => "$".to_owned(),
					1 => "$$".to_owned(),
					n => format!("$${}", n)
				};
				(name, count.checked_sub(back + 1).and_then(|i| self.history.entries.get(i)))
			}
			Var::Number(n) => (format!("${}", n), n.checked_sub(1).and_then(|i| self.history.entries.get(i))),
			Var::Named(name) => (format!("${}", name), self.history.convenience.get(name))
		};
		match found {
			Some(held) => Ok((name, held.clone())),
			None if matches!(var, Var::Named(_)) => Err(format!("{} is void: set it first with 'set {} = EXPR'.", name, name).into()),
			None if count == 0 => Err("History is empty.".into()),
			None => Err(format!("History has not yet reached {}.", name).into())
		}
	}

	pub fn substitute(&mut self, expression: &str) -> Result<String> {
		if let Some(word) = unavailable(expression) {
			return Err(format!("{} is not available in debugger expressions.", word).into());
		}
		if !expression.contains('$') {
			return Ok(expression.to_owned());
		}
		let mut out = String::new();
		let mut checks: Vec<(String, String, Rendered)> = vec![];
		for token in tokens(expression) {
			match token {
				Token::Text(text) => out.push_str(&text),
				Token::Var(Var::Named(name)) if name == "bpnum" => out.push_str(&self.breaks.last.unwrap_or(0).to_string()),
				Token::Var(var) => {
					let (name, held) = self.held(&var)?;
					out.push_str(&self.dm_of(&name, &held)?);
					if let Some(reference) = &held.reference {
						checks.push((name, reference.clone(), held.value.clone()));
					}
				}
			}
		}
		if !checks.is_empty() {
			let probe = format!(
				"list({})",
				checks.iter().map(|(_, reference, _)| locate(reference)).collect::<Vec<_>>().join(", ")
			);
			let frame_id = self.selected_frame_id_if_paused();
			if let Ok(Response::Render(Ok(Rendered::List { entries: Some(entries), .. }))) = self.ask(Request::Render {
				frame_id,
				expression: probe,
				depth: 1
			}) {
				for ((name, reference, then), (now, _)) in checks.iter().zip(entries) {
					let same = match (then, &now) {
						(
							Rendered::Object { kind, .. },
							Rendered::Object {
								kind: now, reference: at, ..
							}
						) => kind == now && at == reference,
						(Rendered::List { .. }, Rendered::List { .. }) => true,
						_ => false
					};
					if !same {
						return Err(format!("{} refers to an object that has been deleted <deleted> {}.", name, reference).into());
					}
				}
			}
		}
		Ok(out)
	}

	fn dm_of(&self, name: &str, held: &Held) -> Result<String> {
		if held.reference.is_some() && held.load != self.load_mark() {
			return Err(format!("{} is <gone after reboot>.", name).into());
		}
		Ok(match (&held.value, &held.reference) {
			(_, Some(reference)) => locate(reference),
			(Rendered::Null, _) => "null".to_owned(),
			(Rendered::Number(n), _) => values::literal(*n),
			(Rendered::Text(text), _) => values::dm_text(text),
			(Rendered::Other { kind, text }, _) if kind == "path" => text.clone(),
			(other, None) => return Err(format!("{} ({}) cannot be used in an expression.", name, values::compact(other)).into())
		})
	}

	fn running_hint(&self, why: String) -> Failure {
		let why = match why.strip_prefix("line ").and_then(|rest| rest.split_once(": ")) {
			Some((number, rest)) if number.chars().all(|c| c.is_ascii_digit()) => rest.to_owned(),
			_ => why
		};
		let running = self.attached.as_ref().is_some_and(|a| a.paused.is_none());
		if let Some(name) = why.strip_prefix("undefined variable: ") {
			let looks_defined = name.len() > 1 && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
			if looks_defined && !why.contains("define") {
				return Failure(
					1,
					format!(
						"{}. It looks like a #define: defines can be used only when the world was launched with hot reload (with its -D defines).",
						why
					)
				);
			}
		}
		if why.contains("slept") {
			return Failure(1, "Code slept; it was stopped. Use 'call --spawn' to run code that sleeps.".to_owned());
		}
		if running && why.starts_with("undefined variable") {
			return Failure(
				1,
				format!("{}. No frame selected; the world is running. Pause first, or use a global.", why)
			);
		}
		Failure(1, why)
	}

	pub fn evaluate(&mut self, expression: &str, depth: u32) -> Result<(Rendered, Option<String>)> {
		let expression = self.substitute(expression)?;
		let frame_id = self.selected_frame_id_if_paused();
		let rendered = match self.ask(Request::Render {
			frame_id,
			expression: wrapped(&expression),
			depth: depth + 1
		})? {
			Response::Render(result) => result.map_err(|why| self.running_hint(why)),
			other => return Err(unexpected(&other))
		};
		self.catch_up();
		match rendered? {
			Rendered::List {
				entries: Some(mut entries), ..
			} if entries.len() == 2 => {
				let reference = match entries.pop() {
					Some((Rendered::Text(reference), _)) => Some(reference),
					_ => None
				};
				let value = entries.pop().map(|(value, _)| value).unwrap_or(Rendered::Null);
				let reference = reference.filter(|_| matches!(value, Rendered::Object { .. } | Rendered::List { .. }));
				Ok((value, reference))
			}
			other => Ok((other, None))
		}
	}

	pub fn record(&mut self, value: Rendered, reference: Option<String>) -> usize {
		let load = self.load_mark();
		self.history.entries.push(Held { value, reference, load });
		self.history.entries.len()
	}

	fn shown(&mut self, value: &Rendered, format: Format) -> String {
		if format.json {
			return json::value(value).to_string();
		}
		let shape = self.shape(format.hex);
		if format.vars {
			return values::expanded(value, shape).join("\n");
		}
		values::render(value, shape)
	}

	pub fn evaluate_shown(&mut self, expression: &str, format: &str) -> Result<String> {
		let (format, _) = format_of(&format!("/{}", if format.is_empty() { "d" } else { format }))?;
		let depth = if format.vars { self.settings.depth + 1 } else { self.settings.depth };
		let (value, _) = self.evaluate(expression, depth)?;
		Ok(self.shown(&value, format))
	}

	pub fn cmd_print(&mut self, args: &str, call: bool) -> Result<()> {
		let (format, expression) = format_of(args.trim())?;
		if let Some(rest) = expression.strip_prefix("--spawn") {
			if call {
				return self.call_spawned(rest.trim());
			}
		}
		let expression = if expression.is_empty() {
			if call {
				return Err("The history is empty.".into());
			}
			"$".to_owned()
		} else {
			expression.to_owned()
		};
		self.world()?;
		let (value, reference) = if format.vars && !format.all_vars {
			self.non_default(&expression)?
		} else {
			let depth = if format.vars { self.settings.depth + 1 } else { self.settings.depth };
			self.evaluate(&expression, depth)?
		};
		if call && value == Rendered::Null {
			return Ok(());
		}
		let text = self.shown(&value, format);
		let number = self.record(value, reference);
		let text = self.paint(Tone::Value, &text);
		self.say(&format!("${} = {}", number, text));
		Ok(())
	}

	fn non_default(&mut self, expression: &str) -> Result<(Rendered, Option<String>)> {
		let (value, reference) = self.evaluate(expression, self.settings.depth)?;
		let Some(reference) = reference.clone().filter(|_| matches!(value, Rendered::Object { .. })) else {
			let depth = self.settings.depth + 1;
			return self.evaluate(expression, depth);
		};
		let body = format!(
			"var/datum/auxtools_o = {}\nvar/list/auxtools_d = list()\nfor(var/auxtools_n in auxtools_o.vars)\n\tif(auxtools_o.vars[auxtools_n] != \
			 initial(auxtools_o.vars[auxtools_n]))\n\t\tauxtools_d[auxtools_n] = auxtools_o.vars[auxtools_n]\nreturn auxtools_d",
			locate(&reference)
		);
		let frame_id = self.selected_frame_id_if_paused();
		let changed = match self.ask(Request::Render {
			frame_id,
			expression: body,
			depth: self.settings.depth + 1
		})? {
			Response::Render(Ok(Rendered::List { entries: Some(entries), .. })) => entries,
			_ => {
				let depth = self.settings.depth + 1;
				return self.evaluate(expression, depth);
			}
		};
		let vars = changed
			.into_iter()
			.filter_map(|(key, value)| match key {
				Rendered::Text(_) if matches!(value, Some(Rendered::List { len: 0, .. })) => None,
				Rendered::Text(name) => Some((name, value.unwrap_or(Rendered::Null))),
				_ => None
			})
			.collect();
		let value = match value {
			Rendered::Object { reference, kind, name, .. } => Rendered::Object {
				reference,
				kind,
				name,
				vars: Some(vars)
			},
			other => other
		};
		Ok((value, Some(reference)))
	}

	fn call_spawned(&mut self, expression: &str) -> Result<()> {
		if expression.is_empty() {
			return Err("Usage: call --spawn EXPR".into());
		}
		let expression = self.substitute(expression)?;
		let number = match self.ask(Request::Spawn { expression, object: None })? {
			Response::Spawned(number) => number?,
			other => return Err(unexpected(&other))
		};
		if self.attached.as_ref().is_some_and(|a| a.paused.is_some()) {
			self.say(&format!(
				"Spawn {} will run once the world resumes; waiting (Ctrl-C stops waiting, not the proc).",
				number
			));
		}
		self.spawn_waiting = Some(number);
		self.spawn_result = None;
		let deadline = self.timeout.filter(|_| self.batch).map(|t| std::time::Instant::now() + t);
		loop {
			if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
				self.spawn_waiting = None;
				return Err(Failure(
					crate::cli::TIMED_OUT,
					format!("timed out waiting for spawn {}; it carries on in the world.", number)
				));
			}
			if let Some(result) = self.spawn_result.take() {
				self.spawn_waiting = None;
				let value = result?;
				if value.rendered != Rendered::Null {
					let text = values::render(&value.rendered, self.shape(false));
					let n = self.record(value.rendered, None);
					self.say(&format!("${} = {}", n, self.paint(Tone::Value, &text)));
				}
				return Ok(());
			}
			match self.next_input(Some(Duration::from_millis(100))) {
				Some(Input::Interrupt) => {
					input::clear_interrupt();
					self.spawn_waiting = None;
					self.say(&format!("Stopped waiting; spawn {} carries on in the world.", number));
					return Ok(());
				}
				Some(Input::Complete { reply, .. }) => {
					let _ = reply.send(vec![]);
				}
				Some(input @ (Input::Line(_) | Input::Cancelled | Input::Ended)) => self.deferred.push_back(input),
				Some(other) => self.handle(other),
				None => {
					if self.attached.is_none() {
						self.spawn_waiting = None;
						return Err("The world went away before the spawned code finished.".into());
					}
					self.tick();
				}
			}
		}
	}

	pub fn spawned(&mut self, entry: JournalEntry) {
		if let JournalEvent::Spawned { spawn, result, .. } = entry.event {
			if self.spawn_waiting == Some(spawn) {
				self.spawn_result = Some(result.map_err(Into::into));
			}
		}
	}

	pub fn cmd_eval(&mut self, args: &str) -> Result<()> {
		let code = if args.trim().is_empty() {
			if self.sourcing == 0 && !self.batch {
				self.say("Type DM statements, one per line. End with a line saying just \"end\".");
			}
			self.read_block(">").join("\n")
		} else {
			args.replace("; ", "\n").replace(';', "\n")
		};
		if code.trim().is_empty() {
			return Ok(());
		}
		let code = self.substitute(&code)?;
		let frame_id = self.selected_frame_id_if_paused();
		let rendered = match self.ask(Request::Render {
			frame_id,
			expression: code,
			depth: self.settings.depth
		})? {
			Response::Render(result) => result.map_err(|why| self.running_hint(why))?,
			other => return Err(unexpected(&other))
		};
		let text = values::render(&rendered, self.shape(false));
		self.say(&self.paint(Tone::Value, &text));
		Ok(())
	}

	pub fn cmd_set_var(&mut self, args: &str) -> Result<()> {
		let (target, value) = assignment(args).ok_or("Usage: set var LVALUE = EXPR")?;
		if target.is_empty() || value.is_empty() {
			return Err("Usage: set var LVALUE = EXPR".into());
		}
		let value = self.substitute(value)?;
		let plain = target.chars().all(|c| c.is_alphanumeric() || c == '_');
		let mut done = false;
		if plain && self.attached.as_ref().is_some_and(|a| a.paused.is_some()) {
			let frame = self.selected_frame()?;
			if let Response::Scopes { arguments, locals, .. } = self.ask(Request::Scopes { frame_id: frame.id })? {
				for vars in [locals, arguments].into_iter().flatten() {
					let named = match self.ask(Request::Variables {
						vars: vars.clone(),
						start: None,
						count: None
					})? {
						Response::Variables { vars } => vars.iter().any(|var| var.name == target),
						_ => false
					};
					if named {
						match self.ask(Request::SetVariable {
							vars,
							name: target.to_owned(),
							value: value.clone()
						})? {
							Response::SetVariable(result) => {
								result?;
							}
							other => return Err(unexpected(&other))
						}
						done = true;
						break;
					}
				}
			}
		}
		if !done {
			let target = self.substitute(target)?;
			let frame_id = self.selected_frame_id_if_paused();
			match self.ask(Request::Eval {
				frame_id,
				command: format!("{} = ({})", target, value),
				ending: false
			})? {
				Response::Eval(result) => {
					result.map_err(|error| self.running_hint(error.message))?;
				}
				other => return Err(unexpected(&other))
			}
		}
		let (now, _) = self.evaluate(target, self.settings.depth)?;
		let text = values::render(&now, self.shape(false));
		self.say(&format!("{} = {}", target, self.paint(Tone::Value, &text)));
		Ok(())
	}

	pub fn cmd_set_convenience(&mut self, name: &str, expression: &str) -> Result<()> {
		if !name.chars().all(|c| c.is_alphanumeric() || c == '_') || name.is_empty() {
			return Err(format!("Invalid convenience variable name ${}.", name).into());
		}
		let (value, reference) = self.evaluate(expression, self.settings.depth)?;
		let load = self.load_mark();
		self.history.convenience.insert(name.to_owned(), Held { value, reference, load });
		Ok(())
	}

	pub fn cmd_keep(&mut self, args: &str) -> Result<()> {
		let name = args.trim();
		if !name.starts_with('$') {
			return Err("Usage: keep $N (or keep $name)".into());
		}
		let var = match tokens(name).into_iter().find_map(|t| match t {
			Token::Var(var) => Some(var),
			_ => None
		}) {
			Some(var) => var,
			None => return Err("Usage: keep $N".into())
		};
		let (label, held) = self.held(&var)?;
		let dm = self.dm_of(&label, &held)?;
		let frame_id = self.selected_frame_id_if_paused();
		match self.ask(Request::Eval {
			frame_id,
			command: format!("auxtools_kept()[{}] = {}", values::dm_text(&label), dm),
			ending: false
		})? {
			Response::Eval(Ok(_)) => {}
			Response::Eval(Err(error)) => return Err(format!("Cannot keep {}: {}", label, error.message).into()),
			other => return Err(unexpected(&other))
		}
		self.say(&format!(
			"{} is now kept alive in auxtools_kept()[{}] until the world reboots.",
			label,
			values::dm_text(&label)
		));
		Ok(())
	}

	pub fn cmd_display(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		if args.is_empty() {
			self.show_displays();
			return Ok(());
		}
		let (format, expression) = match args.strip_prefix('/') {
			Some(rest) => {
				let (letters, expression) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
				format_of(&format!("/{}", letters))?;
				(letters.to_owned(), expression.trim().to_owned())
			}
			None => (String::new(), args.to_owned())
		};
		self.displays.numbers += 1;
		let number = self.displays.numbers;
		self.displays.list.push(Display {
			number,
			expression: expression.clone(),
			format: format.clone(),
			enabled: true
		});
		if self.attached.is_some() {
			let text = match self.evaluate_shown(&expression, &format) {
				Ok(text) => text,
				Err(Failure(_, why)) => format!("<error: {}>", why)
			};
			let shown = if format.is_empty() { String::new() } else { format!("/{} ", format) };
			self.say(&format!("{}: {}{} = {}", number, shown, expression, text));
		}
		Ok(())
	}

	pub fn cmd_undisplay(&mut self, args: &str) -> Result<()> {
		if args.trim().is_empty() {
			if self.confirm("Delete all auto-display expressions?") {
				self.displays.list.clear();
			}
			return Ok(());
		}
		for number in super::breaks::numbers(args, None)? {
			let before = self.displays.list.len();
			self.displays.list.retain(|d| d.number != number);
			if before == self.displays.list.len() {
				self.fail(&format!("No display number {}.", number));
			}
		}
		Ok(())
	}

	pub fn info_display(&mut self) {
		if self.displays.list.is_empty() {
			self.say("There are no auto-display expressions now.");
			return;
		}
		self.say("Auto-display expressions now in effect:\nNum Enb Expression");
		let rows: Vec<String> = self
			.displays
			.list
			.iter()
			.map(|d| {
				let format = if d.format.is_empty() { String::new() } else { format!("/{} ", d.format) };
				format!("{}:   {}  {}{}", d.number, if d.enabled { "y" } else { "n" }, format, d.expression)
			})
			.collect();
		for row in rows {
			self.say(&row);
		}
	}

	pub fn show_values(&mut self) {
		let start = self.history.entries.len().saturating_sub(10);
		let shape = self.shape(false);
		let rows: Vec<String> = self.history.entries[start..]
			.iter()
			.enumerate()
			.map(|(i, held)| {
				let gone = held.reference.is_some() && held.load != self.load_mark();
				let text = if gone {
					"<gone after reboot>".to_owned()
				} else {
					values::render(&held.value, shape)
				};
				format!("${} = {}", start + i + 1, text)
			})
			.collect();
		if rows.is_empty() {
			self.say("History is empty.");
		}
		for row in rows {
			self.say(&row);
		}
		let mut names: Vec<_> = self.history.convenience.keys().cloned().collect();
		names.sort();
		for name in names {
			let held = self.history.convenience[&name].clone();
			let gone = held.reference.is_some() && held.load != self.load_mark();
			let text = if gone {
				"<gone after reboot>".to_owned()
			} else {
				values::render(&held.value, shape)
			};
			self.say(&format!("${} = {}", name, text));
		}
	}

	pub fn cmd_whatis(&mut self, args: &str) -> Result<()> {
		let expression = args.trim();
		if expression.starts_with('/') && !expression.contains(['(', '.', ' ', '[']) {
			self.say(&format!("type = {}", expression));
			return Ok(());
		}
		let (value, _) = self.evaluate(expression, 0)?;
		let kind = kind_of(&value);
		self.say(&format!("type = {}", kind));
		Ok(())
	}

	pub fn cmd_ptype(&mut self, args: &str) -> Result<()> {
		let expression = args.trim();
		if expression.is_empty() {
			return Err("Argument required (an expression or /type/path).".into());
		}
		let path = if expression.starts_with('/') && !expression.contains(['(', '.', ' ', '[']) {
			expression.to_owned()
		} else {
			let (value, _) = self.evaluate(expression, 0)?;
			let kind = kind_of(&value);
			if !kind.starts_with('/') || kind == "/list" {
				self.say(&format!("type = {}", kind));
				return Ok(());
			}
			kind
		};
		match self.symbols.describe_type(&path) {
			Some(lines) => {
				for line in lines {
					self.say(&line);
				}
			}
			None => {
				self.say(&format!("type = {}", path));
				let mut chain = vec![];
				let mut at = path.as_str();
				while let Some((parent, _)) = at.rsplit_once('/') {
					if parent.is_empty() {
						break;
					}
					chain.push(parent.to_owned());
					at = parent;
				}
				if !chain.is_empty() {
					self.say(&format!(
						"  parents: {} (from the path; parent_type overrides and declared vars need the project's .dme)",
						chain.join(" → ")
					));
				}
				let why = self.symbols.why_missing();
				self.say(&self.paint(Tone::Dim, &format!("  ({})", why)));
			}
		}
		Ok(())
	}

	pub fn cmd_explore(&mut self, args: &str) -> Result<()> {
		let mut expression = args.trim().to_owned();
		if expression.is_empty() {
			return Err("Argument required (expression to explore).".into());
		}
		loop {
			let (value, _) = self.evaluate(&expression, 2)?;
			let shape = self.shape(false);
			let header = values::render(&value, shape);
			self.say(&format!("{} = {}", expression, header));
			let children: Vec<(String, String, String)> = match &value {
				Rendered::Object { vars: Some(vars), .. } => vars
					.iter()
					.map(|(name, v)| (name.clone(), format!("({}).{}", expression, name), values::render(v, shape)))
					.collect(),
				Rendered::List { entries: Some(entries), .. } => entries
					.iter()
					.enumerate()
					.map(|(i, (key, v))| match v {
						Some(v) => {
							let key_text = values::render(key, shape);
							(
								format!("[{}]", key_text),
								format!("({})[{}]", expression, key_dm(key).unwrap_or_else(|| (i + 1).to_string())),
								values::render(v, shape)
							)
						}
						None => (format!("[{}]", i + 1), format!("({})[{}]", expression, i + 1), values::render(key, shape))
					})
					.collect(),
				_ => vec![]
			};
			if children.is_empty() {
				return Ok(());
			}
			for (i, (name, _, text)) in children.iter().enumerate().take(200) {
				self.say(&format!("  {:>3}  {} = {}", i, name, text));
			}
			let Some(answer) = self.ask_line("Enter a number to explore, .. to go up, or q to quit: ") else {
				return Ok(());
			};
			match answer.trim() {
				"q" | "" => return Ok(()),
				".." => {
					if let Some(at) = expression.rfind([')']) {
						if expression.starts_with('(') {
							expression = expression[1..at].to_owned();
							continue;
						}
					}
					return Ok(());
				}
				number => match number.parse::<usize>().ok().and_then(|n| children.get(n)) {
					Some((_, child, _)) => expression = child.clone(),
					None => self.say("Not a field number.")
				}
			}
		}
	}
}

fn key_dm(key: &Rendered) -> Option<String> {
	match key {
		Rendered::Text(text) => Some(values::dm_text(text)),
		Rendered::Number(n) => Some(values::literal(*n)),
		Rendered::Other { kind, text } if kind == "path" => Some(text.clone()),
		_ => None
	}
}

pub fn kind_of(value: &Rendered) -> String {
	match value {
		Rendered::Null => "null".to_owned(),
		Rendered::Number(_) => "num".to_owned(),
		Rendered::Text(_) => "text".to_owned(),
		Rendered::List { .. } => "/list".to_owned(),
		Rendered::Object { kind, .. } => kind.clone(),
		Rendered::Other { kind, .. } if kind == "path" => "path".to_owned(),
		Rendered::Other { kind, .. } => kind.clone()
	}
}

pub fn locate(reference: &str) -> String {
	format!("(locate(\"\\{}\"))", reference)
}

#[cfg(test)]
mod tests {
	use super::{assignment, format_of, locate, tokens, unavailable, Token, Var};

	#[test]
	fn history_names_are_found_outside_strings() {
		let found: Vec<Var> = tokens("$3.health + $ + $$ + $$2 + $mob + \"$4\"")
			.into_iter()
			.filter_map(|t| match t {
				Token::Var(v) => Some(v),
				Token::Text(_) => None
			})
			.collect();
		assert_eq!(found, [
			Var::Number(3),
			Var::Last(0),
			Var::Last(1),
			Var::Last(2),
			Var::Named("mob".to_owned())
		]);
	}

	#[test]
	fn formats_and_assignments_parse() {
		let (format, rest) = format_of("/x 255").unwrap();
		assert!(format.hex && rest == "255");
		let (format, rest) = format_of("*src").unwrap();
		assert!(format.vars && rest == "src");
		assert!(format_of("/q x").is_err());
		assert_eq!(assignment("health = health - 1"), Some(("health", "health - 1")));
		assert_eq!(assignment("a == b"), None);
		assert_eq!(assignment("L[\"x=y\"] = 2"), Some(("L[\"x=y\"]", "2")));
		assert_eq!(locate("[0x3000000]"), "(locate(\"\\[0x3000000]\"))");
	}

	#[test]
	fn compile_time_names_are_refused() {
		assert_eq!(unavailable("__FILE__"), Some("__FILE__"));
		assert_eq!(unavailable("..()"), Some("..()"));
		assert_eq!(unavailable("my__FILE__x"), None);
	}
}

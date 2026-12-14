use std::{
	collections::{BTreeSet, HashMap},
	path::{Path, PathBuf}
};

use auxtools_protocol::*;

use super::{breaks::Role, Repl, Tone};
use crate::cli::{proc_name, proc_ref, unexpected, Place, Result};

#[derive(Default)]
pub struct Sources {
	texts: HashMap<PathBuf, Option<Vec<String>>>,
	painted: HashMap<PathBuf, Option<Vec<String>>>,
	pub painting: bool,
	code_lines: HashMap<String, BTreeSet<u32>>,
	pub listed: Option<(String, u32, u32)>
}

impl Sources {
	pub fn forget(&mut self) {
		self.texts.clear();
		self.painted.clear();
		self.code_lines.clear();
	}

	pub fn text(&mut self, root: Option<&Path>, file: &str) -> Option<&Vec<String>> {
		let path = match root {
			Some(root) => root.join(file),
			None => PathBuf::from(file)
		};
		let cache = if self.painting { &mut self.painted } else { &mut self.texts };
		let painting = self.painting;
		cache
			.entry(path.clone())
			.or_insert_with(|| {
				let text = std::fs::read_to_string(&path).ok()?;
				Some(match painting {
					true => super::highlight::painted(text.trim_end_matches(['\r', '\n'])),
					false => text.lines().map(str::to_owned).collect()
				})
			})
			.as_ref()
	}

	pub fn line(&mut self, root: Option<&Path>, file: &str, line: u32) -> Option<String> {
		self.text(root, file)?.get(line.checked_sub(1)? as usize).cloned()
	}

	pub fn listed_at(&mut self, file: &str, line: u32, size: u32) {
		let first = line.saturating_sub(size / 2).max(1);
		self.listed = Some((file.to_owned(), first, first.saturating_sub(1)));
	}
}

impl Repl {
	pub fn root(&self) -> Option<PathBuf> {
		self.attached.as_ref().and_then(|a| a.root.clone())
	}

	pub fn current_file(&mut self) -> Option<String> {
		if let Some((file, ..)) = &self.sources.listed {
			return Some(file.clone());
		}
		self.selected_frame().ok().and_then(|frame| frame.file)
	}

	pub fn relative_file(&self, file: &str) -> String {
		let path = Path::new(file);
		if path.is_absolute() {
			if let Some(relative) = self.root().and_then(|root| crate::adapter::files::relative_to(&root, path)) {
				return relative.to_string_lossy().replace('\\', "/");
			}
		}
		file.replace('\\', "/")
	}

	pub fn code_lines(&mut self, file: &str) -> BTreeSet<u32> {
		if let Some(lines) = self.sources.code_lines.get(file) {
			return lines.clone();
		}
		let lines: BTreeSet<u32> = match self.ask(Request::LinesWithCode {
			file: file.to_owned(),
			start: 0,
			end: u32::MAX
		}) {
			Ok(Response::LinesWithCode { lines }) => lines.into_iter().collect(),
			_ => BTreeSet::new()
		};
		self.sources.code_lines.insert(file.to_owned(), lines.clone());
		lines
	}

	pub fn breakpoint_lines(&self, file: &str) -> HashMap<u32, (bool, bool, bool, bool)> {
		let mut found = HashMap::new();
		for b in self.breaks.list.iter().filter(|b| b.role != Role::Internal) {
			for claim in &b.claims {
				if claim.file.as_deref() == Some(file) {
					if let Some(line) = claim.line {
						found.insert(line, (b.hit_count > 0, b.enabled, b.condition.is_some(), matches!(b.role, Role::Log(_))));
					}
				}
			}
			if b.claims.is_empty() {
				if let super::breaks::What::Line { file: asked, line } = &b.what {
					if asked == file {
						found.insert(*line, (false, b.enabled, b.condition.is_some(), matches!(b.role, Role::Log(_))));
					}
				}
			}
		}
		found
	}

	pub fn cmd_list(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let size = self.settings.listsize.max(1);
		let (file, first) = match args {
			"" => match self.sources.listed.clone() {
				Some((file, _, last)) => (file, last + 1),
				None => {
					let frame = self
						.selected_frame()
						.map_err(|_| "No current source: give a location, such as list code/foo.dm:120.")?;
					let (Some(file), Some(line)) = (frame.file, frame.line) else {
						return Err("The selected frame has no line information.".into());
					};
					(file, line.saturating_sub(size / 2).max(1))
				}
			},
			"-" => match self.sources.listed.clone() {
				Some((file, first, _)) if first > 1 => (file, first.saturating_sub(size).max(1)),
				Some(_) => return Err("Already at the start of the file.".into()),
				None => return Err("No current source.".into())
			},
			_ => {
				let (file, line) = self.list_place(args)?;
				(file, line.saturating_sub(size / 2 + 1).max(1))
			}
		};
		if self.screen.is_some() {
			self.tui_show_source(&file, first + size / 2);
			self.sources.listed = Some((file, first, first + size - 1));
			return Ok(());
		}
		let root = self.root();
		self.sources_painted();
		let Some(text) = self.sources.text(root.as_deref(), &file).cloned() else {
			return Err(format!(
				"Cannot read {} from {}.",
				file,
				root.map_or_else(|| "the current directory".to_owned(), |root| root.display().to_string())
			)
			.into());
		};
		if first as usize > text.len() {
			return Err(format!("Line number {} out of range; \"{}\" has {} lines.", first, file, text.len()).into());
		}
		let last = (first + size - 1).min(text.len() as u32);
		let code = if self.attached.is_some() {
			self.code_lines(&file)
		} else {
			BTreeSet::new()
		};
		let marks = self.breakpoint_lines(&file);
		let current = self
			.selected_frame()
			.ok()
			.filter(|f| f.file.as_deref() == Some(file.as_str()))
			.and_then(|f| f.line);
		for line in first..=last {
			let source = &text[line as usize - 1];
			let mark = match marks.get(&line) {
				Some((_, _, _, true)) => 'D',
				Some((hit, enabled, ..)) => match (hit, enabled) {
					(true, true) => 'B',
					(true, false) => 'B',
					(false, _) => 'b'
				},
				None => ' '
			};
			let here = if current == Some(line) { '>' } else { ' ' };
			let number = format!("{:>5}", line);
			let number = if code.contains(&line) || code.is_empty() {
				number
			} else {
				self.paint(Tone::Dim, &number)
			};
			let code_mark = if code.contains(&line) { ':' } else { ' ' };
			self.say(&format!("{}{} {}{} {}", mark, here, number, code_mark, source));
		}
		self.sources.listed = Some((file, first, last));
		Ok(())
	}

	fn list_place(&mut self, text: &str) -> Result<(String, u32)> {
		if let Ok(line) = text.parse::<u32>() {
			let file = self.current_file().ok_or("No current file; give FILE:LINE.")?;
			return Ok((file, line));
		}
		match Place::of(text) {
			Ok(Place::Line(file, line)) => Ok((self.relative_file(file), line)),
			Ok(Place::Proc(_)) => {
				let info = self.find(text)?;
				match (info.file, info.line) {
					(Some(file), Some(line)) => Ok((file, line)),
					_ => Err(format!("{} has no line information.", text).into())
				}
			}
			Err(_) if !text.contains(':') => Ok((self.relative_file(text), 1)),
			Err(e) => Err(e)
		}
	}

	fn find(&mut self, text: &str) -> Result<ProcInfo> {
		let proc = proc_ref(text)?;
		match self.ask(Request::ProcInfo { proc })? {
			Response::ProcInfo(info) => Ok(info?),
			other => Err(unexpected(&other))
		}
	}

	pub fn info_line(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let (file, line) = if args.is_empty() {
			let frame = self.selected_frame()?;
			(frame.file.ok_or("No line information.")?, frame.line.ok_or("No line information.")?)
		} else if args.starts_with('/') && !args.contains(".dm:") {
			let info = self.find(args)?;
			let at = match (&info.file, info.line) {
				(Some(file), Some(line)) => format!("starts at {}:{}", file, line),
				_ => "has no line information".to_owned()
			};
			self.say(&format!("{} {}.", proc_name(&info.proc), at));
			return Ok(());
		} else {
			self.list_place(args)?
		};
		use auxtools_cli::client::ops::{Operations, Unplaced};
		let world = self.world()?;
		let place = format!("{}:{}", file, line);
		let named = world.name_in_world(&file, &place).map_err(|crate::cli::Failure(code, why)| {
			crate::cli::Failure(code, why.replacen(&format!("cannot set breakpoint at {}", place), &place, 1))
		})?;
		let found = world.locate(&named, line)?;
		if found.is_empty() {
			let text = match world.unplaced(&named) {
				Unplaced::Ambiguous(files) => format!("{}.", crate::adapter::ambiguous_text(&named, &files)),
				_ => format!("Line {} of \"{}\" has no code.", line, file)
			};
			self.say(&text);
			return Ok(());
		}
		for at in found {
			self.say(&format!(
				"Line {} of \"{}\" is in {} at offset 0x{:x}.",
				line,
				file,
				proc_name(&at.proc),
				at.offset_words
			));
		}
		Ok(())
	}

	pub fn info_source(&mut self) -> Result<()> {
		let file = self.current_file();
		let root = self.root();
		let dme = self.symbols.dme().map(Path::to_owned);
		match &file {
			Some(file) => self.say(&format!("Current source file is {}", file)),
			None => self.say("No current source file.")
		}
		self.say(&format!(
			"Source directory: {}",
			root.as_ref()
				.map_or_else(|| "unknown (not attached)".to_owned(), |root| root.display().to_string())
		));
		self.say(&format!(
			"Project: {}",
			dme.map_or_else(|| "no .dme found".to_owned(), |dme| dme.display().to_string())
		));
		if self.attached.is_some() {
			let has_lines = match self.ask(Request::Files) {
				Ok(Response::Files { files }) => files.iter().any(|file| file != HELPER_FILE),
				_ => true
			};
			self.say(if has_lines {
				"The world has line information (#define DEBUG)."
			} else {
				"The world has no line information: compile it with #define DEBUG for files and lines."
			});
		}
		if let (Some(file), Some(root)) = (file, root) {
			if !root.join(&file).is_file() {
				self.say(&format!("{} is not readable at {}.", file, root.join(&file).display()));
			}
		}
		Ok(())
	}

	pub fn info_proc(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		if args.is_empty() {
			return Err("Usage: info proc /type/proc/name[#N]".into());
		}
		let info = self.find(args)?;
		let mut place = proc_name(&info.proc);
		match (&info.file, info.line) {
			(Some(file), Some(line)) => place += &format!("  {}:{}", file, line),
			(Some(file), None) => place += &format!("  {}", file),
			_ => {}
		}
		self.say(&place);
		self.say(&format!("definitions: {}", info.definitions));
		self.say(&format!("reloaded: {}", match info.reloaded {
			None => "no",
			Some(Reloaded::Lines) => "lines (line numbers updated)",
			Some(Reloaded::Code) => "code (bytecode replaced)",
			Some(Reloaded::Added) => "added (new proc)"
		}));
		Ok(())
	}

	pub fn cmd_disassemble(&mut self, args: &str) -> Result<()> {
		let mut args = args.trim();
		let mut with_source = false;
		if let Some(rest) = args.strip_prefix("/s").or_else(|| args.strip_prefix("/m")) {
			with_source = true;
			args = rest.trim();
		}
		let (code, proc, current) = if args.is_empty() {
			let frame = self.selected_frame()?;
			(frame.code, frame.instruction.proc.clone(), Some(frame.instruction.offset_words))
		} else {
			let info = self.find(args)?;
			let current = self
				.selected_frame()
				.ok()
				.filter(|frame| frame.instruction.proc == info.proc)
				.map(|frame| frame.instruction.offset_words);
			(info.code, info.proc, current)
		};
		let disassembly = match self.ask(Request::Disassemble { code })? {
			Response::Disassemble(disassembly) => disassembly?,
			other => return Err(unexpected(&other))
		};
		let root = self.root();
		self.say(&format!(
			"Dump of bytecode for {}{}:",
			proc_name(&proc),
			disassembly.file.as_ref().map(|file| format!(" ({})", file)).unwrap_or_default()
		));
		let mut line = None;
		self.sources_painted();
		for instruction in &disassembly.instructions {
			if with_source && instruction.line.is_some() && instruction.line != line {
				line = instruction.line;
				let number = line.unwrap();
				let text = disassembly
					.file
					.as_deref()
					.and_then(|file| self.sources.line(root.as_deref(), file, number))
					.unwrap_or_default();
				self.say(&format!("{}\t{}", self.paint(Tone::Dim, &number.to_string()), text));
			}
			let marker = if current == Some(u32::from(instruction.offset_words)) {
				"=> "
			} else {
				"   "
			};
			let text = if instruction.text.is_empty() {
				disassembly
					.error
					.as_ref()
					.map_or_else(|| "(not disassembled)".to_owned(), |e| format!("(not disassembled: {})", e))
			} else {
				instruction.text.clone()
			};
			self.say(&format!(
				"{}0x{:04x} <+{}>:\t{}",
				marker, instruction.offset_words, instruction.offset_words, text
			));
		}
		self.say("End of bytecode dump.");
		Ok(())
	}
}

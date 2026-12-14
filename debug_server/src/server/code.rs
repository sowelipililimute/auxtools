use auxtools_protocol::{
	file_names::{self, Ambiguous},
	CURRENT_CODE, MAX_OLD_CODE, UNNUMBERED
};

use super::*;

struct OldCodes {
	by_id: Vec<usize>,
	by_ptr: HashMap<usize, u32>,
	limit: u32
}

impl OldCodes {
	fn new(limit: u32) -> Self {
		Self {
			by_id: vec![],
			by_ptr: HashMap::new(),
			limit
		}
	}

	fn assign(&mut self, running: usize) -> u32 {
		if let Some(&id) = self.by_ptr.get(&running) {
			return id;
		}
		let Ok(count) = u32::try_from(self.by_id.len()) else {
			return UNNUMBERED;
		};
		if count >= self.limit {
			return UNNUMBERED;
		}
		let Some(id) = count.checked_add(1).filter(|&id| id != CURRENT_CODE && id != UNNUMBERED) else {
			return UNNUMBERED;
		};
		self.by_id.push(running);
		self.by_ptr.insert(running, id);
		id
	}

	fn get(&self, old: u32) -> Option<usize> {
		let index = old.checked_sub(1).and_then(|i| usize::try_from(i).ok())?;
		self.by_id.get(index).copied()
	}
}

pub(super) struct Codes {
	old_codes: RefCell<OldCodes>
}

impl Codes {
	pub(super) fn new() -> Self {
		Self {
			old_codes: RefCell::new(OldCodes::new(MAX_OLD_CODE))
		}
	}

	#[cfg(test)]
	fn with_old_code_limit(limit: u32) -> Self {
		Self {
			old_codes: RefCell::new(OldCodes::new(limit))
		}
	}

	pub(super) fn old_code_of(frame: &debug::StackFrame) -> Option<Arc<Code>> {
		Self::old_code_running(&frame.proc, frame.context)
	}

	pub(super) fn old_code_running(proc: &Proc, context: *mut raw_types::procs::ExecutionContext) -> Option<Arc<Code>> {
		code_index::running(proc, unsafe { *(*context).bytecode() })
	}

	pub(super) fn code_of(&self, frame: &debug::StackFrame, old: bool) -> CodeRef {
		let mut code = CodeRef {
			proc: frame.proc.id().index(),
			old: CURRENT_CODE
		};
		if old {
			code.old = self.old_code_number(unsafe { *(*frame.context).bytecode() } as usize);
		}
		code
	}

	pub(super) fn old_code_number(&self, running: usize) -> u32 {
		self.old_codes.borrow_mut().assign(running)
	}

	pub(super) fn old_code(&self, path: &str, old: u32) -> Result<usize, String> {
		let old_codes = self.old_codes.borrow();
		if old == UNNUMBERED {
			return Err(format!("{}: debugger reached its limit of {} old code versions", path, old_codes.limit));
		}
		old_codes.get(old).ok_or_else(|| format!("{} has no old code version {}", path, old))
	}

	pub(super) fn disassemble(&self, code: CodeRef) -> Result<Disassembly, String> {
		let proc = crate::proc_by_id(raw_types::procs::ProcId::new(code.proc)).ok_or_else(|| format!("the world has no proc {:#x}", code.proc))?;
		let bytecode = if code.old == CURRENT_CODE {
			original_code(&proc)
		} else {
			let running = self.old_code(proc.path(), code.old)?;
			match auxtools::internals::bytecode::bytecode_at(crate::byond(), running as *const u32) {
				Some(old) => Cow::Owned(crate::instruction_hooking::unpatched(running as *const u32, old)),
				None => return Err(format!("{} has no old code version {}", proc.path(), code.old))
			}
		};

		let mut env = disassemble_env::DisassembleEnv { byond: crate::byond() };
		let (nodes, error) = dmasm::disassembler::disassemble(&bytecode, &mut env);
		let first_line = nodes.iter().find_map(|node| match node {
			dmasm::Node::Instruction(dmasm::Instruction::DbgLine(line), _) => Some(*line),
			_ => None
		});
		let mut line = first_line;
		let mut instructions = vec![];
		let mut read = 0;
		for node in &nodes {
			let dmasm::Node::Instruction(ins, debug) = node else {
				continue;
			};
			if let dmasm::Instruction::DbgLine(at) = ins {
				line = Some(*at);
			}
			instructions.push(BytecodeInstruction {
				offset_words: debug.offset as u16,
				words: debug.bytecode.to_vec(),
				text: ins.to_string(),
				line
			});
			read = debug.offset as usize + debug.bytecode.len();
		}
		for (at, word) in bytecode.iter().enumerate().skip(read) {
			instructions.push(BytecodeInstruction {
				offset_words: at as u16,
				words: vec![*word],
				text: String::new(),
				line: None
			});
		}

		Ok(Disassembly {
			proc: unnamed::proc_ref(&proc),
			file: code_index::start_file(&bytecode),
			instructions,
			error: error.map(|error| format!("{:?}", error))
		})
	}

	pub(super) fn handle_disassemble(&mut self, path: &str, id: u32) -> String {
		match unnamed::find(path, id) {
			Some(proc) => {
				let bytecode = original_code(&proc);

				let mut env = crate::DisassembleEnv { byond: crate::byond() };
				let (nodes, error) = dmasm::disassembler::disassemble(&bytecode, &mut env);
				let dism = dmasm::format_disassembly(&nodes, None);

				match error {
					Some(error) => {
						format!("Disassembly for {:?}\n{}\n\tError: {:?}", proc, dism, error)
					}

					None => {
						format!("Disassembly for {:?}\n{}", proc, dism)
					}
				}
			}

			None => "Proc not found".to_owned()
		}
	}

	pub(super) fn proc_info(wanted: &ProcRef) -> Result<ProcInfo, String> {
		let definitions = (0..).take_while(|&n| unnamed::find(&wanted.path, n).is_some()).count() as u32;
		let proc = match unnamed::find(&wanted.path, wanted.override_id) {
			Some(proc) => proc,
			None if definitions == 0 => return Err(format!("the world has no proc {}", wanted.path)),
			None if definitions == 1 => return Err(format!("{} has one definition, #0. There is no #{}", wanted.path, wanted.override_id)),
			None => {
				return Err(format!(
					"{} has {} definitions, #0 to #{}. There is no #{}",
					wanted.path,
					definitions,
					definitions - 1,
					wanted.override_id
				))
			}
		};
		Ok(ProcInfo {
			proc: unnamed::proc_ref(&proc),
			code: CodeRef {
				proc: proc.id().index(),
				old: 0
			},
			file: code_index::file_of(&proc),
			line: code_index::of(&proc).lines().next(),
			definitions,
			reloaded: hot_reload::reloaded(proc.id().index())
		})
	}

	pub(super) fn frame_place(&self, frame: &debug::StackFrame, asleep: bool) -> (Option<String>, Option<u32>) {
		Self::place_running(&frame.proc, frame.context, frame.offset, asleep)
	}

	pub(super) fn place_running(
		proc: &Proc,
		context: *mut raw_types::procs::ExecutionContext,
		offset: u16,
		asleep: bool
	) -> (Option<String>, Option<u32>) {
		let offset = if asleep { (offset as u32).saturating_sub(1) } else { offset as u32 };

		if let Some(code) = Self::old_code_running(proc, context) {
			return match code.place(offset, false) {
				Some((file, line)) => (file.map(str::to_owned).or_else(|| code_index::file_of(proc)), Some(line)),
				None => (code_index::file_of(proc), None)
			};
		}
		Self::place_of(proc, offset)
	}

	pub(super) fn frame_info(&self, frame: &debug::StackFrame, id: u32, asleep: bool) -> StackFrame {
		let old_code = Self::old_code_of(frame).is_some();
		let (file, line) = self.frame_place(frame, asleep);
		StackFrame {
			id,
			instruction: InstructionRef {
				proc: unnamed::proc_ref(&frame.proc),
				offset_words: frame.offset as u32
			},
			line,
			file,
			old_code,
			code: self.code_of(frame, old_code)
		}
	}

	pub(super) fn procs_in(file: &str) -> (Vec<String>, Vec<(ProcRef, Vec<u32>)>) {
		let index = code_index::by_file();
		let named = file_names::matching(file, index.keys().map(String::as_str)).unwrap_or_else(|Ambiguous(_)| vec![]);
		let mut ids: Vec<u32> = named.iter().flat_map(|name| index[*name].iter().copied()).collect();
		ids.sort_unstable();
		ids.dedup();
		let files: Vec<String> = named.iter().map(|name| file_names::normalized(name)).collect();
		let procs = ids
			.into_iter()
			.filter_map(|id| crate::proc_by_id(raw_types::procs::ProcId::new(id)))
			.map(|proc| {
				let lines = code_index::of(&proc).lines_in(|file| files.contains(&file_names::normalized(file)));
				let proc = unnamed::proc_ref(&proc);
				(proc, lines)
			})
			.collect();
		(files, procs)
	}

	pub(super) fn lines_with_code(file: &str, start: u32, end: u32) -> Vec<u32> {
		let mut lines: Vec<u32> = Self::procs_in(file)
			.1
			.into_iter()
			.flat_map(|(_, lines)| lines)
			.filter(|line| (start..=end).contains(line))
			.collect();
		lines.sort_unstable();
		lines.dedup();
		lines
	}

	pub(super) fn locate(&self, file: &str, line: u32) -> Vec<InstructionRef> {
		let (files, procs) = Self::procs_in(file);
		let Some(line) = procs.iter().flat_map(|(_, lines)| lines.iter().copied()).filter(|&l| l >= line).min() else {
			return vec![];
		};

		let mut found = vec![];
		for (proc, lines) in procs {
			if !lines.contains(&line) {
				continue;
			}
			if let Some(offset_words) = self.offset_of(proc.clone(), line, Some(&files)) {
				found.push(InstructionRef { proc, offset_words });
			}
		}
		found
	}

	pub(super) fn place_of(proc: &Proc, offset: u32) -> (Option<String>, Option<u32>) {
		let breakpoint_here = crate::instruction_hooking::hooked_at(proc, offset as usize);
		Self::place_at(proc, offset, breakpoint_here)
	}

	pub(super) fn breakpoint_place(proc: &Proc, offset: u32) -> (Option<String>, Option<u32>) {
		Self::place_at(proc, offset, true)
	}

	pub(super) fn place_at(proc: &Proc, offset: u32, before: bool) -> (Option<String>, Option<u32>) {
		let code = code_index::of(proc);
		match code.place(offset, before) {
			Some((file, line)) => (file.or_else(|| code.file()).map(str::to_owned), Some(line)),
			None => (code.file().map(str::to_owned), None)
		}
	}

	pub(super) fn get_offset(&self, proc: ProcRef, line: u32) -> Option<u32> {
		self.offset_of(proc, line, None)
	}

	pub(super) fn offset_of(&self, proc: ProcRef, line: u32, files: Option<&[String]>) -> Option<u32> {
		let proc = unnamed::find(&proc.path, proc.override_id)?;
		let wanted = |file: &str| files.is_some_and(|files| files.contains(&file_names::normalized(file)));
		code_index::of(&proc).offset_of(line, files.map(|_| &wanted as &dyn Fn(&str) -> bool))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn old_codes_past_u16_max_stay_numbered_and_unique() {
		let codes = Codes::new();
		let total = u32::from(u16::MAX) + 5;
		for n in 1..=total {
			let ptr = 0x1000 + n as usize * 4;
			assert_eq!(codes.old_code_number(ptr), n);
		}
		for n in [1, u32::from(u16::MAX) - 1, u32::from(u16::MAX), u32::from(u16::MAX) + 1, total] {
			let ptr = 0x1000 + n as usize * 4;
			assert_eq!(codes.old_code_number(ptr), n);
			assert_eq!(codes.old_code("/f", n), Ok(ptr));
		}
	}

	#[test]
	fn old_code_past_the_last_id_is_refused() {
		let codes = Codes::with_old_code_limit(3);
		let (first, second, last, past, further) = (0x1000_0000, 0x1000_0004, 0x1000_0008, 0x2000_0000, 0x3000_0000);
		assert_eq!(codes.old_code_number(first), 1);
		assert_eq!(codes.old_code_number(second), 2);
		assert_eq!(codes.old_code_number(last), 3);
		assert_eq!(codes.old_code_number(past), UNNUMBERED);
		assert_eq!(codes.old_code_number(further), UNNUMBERED);
		assert_eq!(codes.old_code_number(last), 3);
		assert_eq!(codes.old_code("/f", 3), Ok(last));
		assert_eq!(
			codes.old_code("/f", UNNUMBERED),
			Err("/f: debugger reached its limit of 3 old code versions".to_owned())
		);
		assert_eq!(codes.old_code("/f", CURRENT_CODE), Err("/f has no old code version 0".to_owned()));
	}
}

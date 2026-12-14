use std::{
	cell::RefCell,
	collections::{BTreeMap, HashMap}
};

use auxtools::{
	internals::{
		instruction_hook,
		procs::ProcInternals,
		raw_types::{
			procs::{ExecutionContext, ProcId},
			strings::StringId
		},
		runtime_tables
	},
	*
};
use auxtools_protocol::{Coverage, CoveredBranch, CoveredFile, CoveredLine, ProcRef, HELPER_FILE};

use crate::{
	code_index::Code,
	instruction_hooking::{original_code, original_dbg_line, original_opcode, original_words}
};

const DBG_LINE: u32 = dmasm::Opcode::DbgLine.word();
const DBG_FILE: u32 = dmasm::Opcode::DbgFile.word();
const OPCODE_THROW: u32 = dmasm::Opcode::Throw.word();

const OPCODE_JNZ: u32 = dmasm::Opcode::Jnz.word();
const OPCODE_JZ: u32 = dmasm::Opcode::Jz.word();
const OPCODE_SWITCH: u32 = dmasm::Opcode::Switch.word();
const OPCODE_PICK_SWITCH: u32 = dmasm::Opcode::PickSwitch.word();
const OPCODE_SWITCH_RANGE: u32 = dmasm::Opcode::SwitchRange.word();
const OPCODE_PICK_PROB: u32 = dmasm::Opcode::PickProb.word();
const OPCODE_JMP_OR: u32 = dmasm::Opcode::JmpOr.word();
const OPCODE_JMP_AND: u32 = dmasm::Opcode::JmpAnd.word();
const OPCODE_JNZ_LOOP: u32 = dmasm::Opcode::JnzLoop.word();
const OPCODE_JZ_LOOP: u32 = dmasm::Opcode::JzLoop.word();
const OPCODE_FOR_RANGE: u32 = dmasm::Opcode::ForRange.word();
const OPCODE_FOR_RANGE_STEP: u32 = dmasm::Opcode::ForRangeStep.word();
const OPCODE_SET_CACHE_JMP_IF_NULL: u32 = dmasm::Opcode::SetCacheJmpIfNull.word();
const OPCODE_SET_CACHE_POP_JMP_IF_NULL: u32 = dmasm::Opcode::SetCachePopJmpIfNull.word();

const MOST_LINES: usize = 1 << 22;

const BRANCH_OPCODES: [u32; 14] = [
	OPCODE_JNZ,
	OPCODE_JZ,
	OPCODE_SWITCH,
	OPCODE_PICK_SWITCH,
	OPCODE_SWITCH_RANGE,
	OPCODE_PICK_PROB,
	OPCODE_JMP_OR,
	OPCODE_JMP_AND,
	OPCODE_JNZ_LOOP,
	OPCODE_JZ_LOOP,
	OPCODE_FOR_RANGE,
	OPCODE_FOR_RANGE_STEP,
	OPCODE_SET_CACHE_JMP_IF_NULL,
	OPCODE_SET_CACHE_POP_JMP_IF_NULL
];

#[inline]
const fn is_branch_opcode(opcode: u32) -> bool {
	matches!(
		opcode,
		OPCODE_JNZ
			| OPCODE_JZ
			| OPCODE_SWITCH
			| OPCODE_PICK_SWITCH
			| OPCODE_SWITCH_RANGE
			| OPCODE_PICK_PROB
			| OPCODE_JMP_OR
			| OPCODE_JMP_AND
			| OPCODE_JNZ_LOOP
			| OPCODE_JZ_LOOP
			| OPCODE_FOR_RANGE
			| OPCODE_FOR_RANGE_STEP
			| OPCODE_SET_CACHE_JMP_IF_NULL
			| OPCODE_SET_CACHE_POP_JMP_IF_NULL
	)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchKind {
	Binary,
	Multiway
}

const fn branch_kind(opcode: dmasm::Opcode) -> Option<BranchKind> {
	match opcode {
		dmasm::Opcode::Jnz
		| dmasm::Opcode::Jz
		| dmasm::Opcode::JmpOr
		| dmasm::Opcode::JmpAnd
		| dmasm::Opcode::JnzLoop
		| dmasm::Opcode::JzLoop
		| dmasm::Opcode::ForRange
		| dmasm::Opcode::ForRangeStep
		| dmasm::Opcode::SetCacheJmpIfNull
		| dmasm::Opcode::SetCachePopJmpIfNull => Some(BranchKind::Binary),
		dmasm::Opcode::Switch | dmasm::Opcode::PickSwitch | dmasm::Opcode::SwitchRange | dmasm::Opcode::PickProb => Some(BranchKind::Multiway),
		_ => None
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BranchSite {
	offset: u32,
	opcode: dmasm::Opcode,
	file: String,
	line: u32,
	decision: u32,
	targets: Vec<u32>
}

fn discover_branches(words: &[u32], has_caller_and_callee: bool, mut file_name: impl FnMut(u32) -> Option<String>) -> Vec<BranchSite> {
	let Ok(scanned) = dmasm::scan_for(words, has_caller_and_callee) else {
		return vec![];
	};
	let starts: Vec<u32> = scanned.instructions.iter().map(|ins| ins.offset).collect();
	let is_start = |offset: u32| starts.binary_search(&offset).is_ok();

	let mut files: Vec<String> = vec![];
	let mut file_ids: HashMap<u32, Option<usize>> = HashMap::new();
	let mut decisions: HashMap<(usize, u32), u32> = HashMap::new();
	let mut current_file: Option<usize> = None;
	let mut current_line: Option<u32> = None;
	let mut label_at = 0;
	let mut sites = vec![];

	for ins in &scanned.instructions {
		let start = ins.offset;
		let end = start + ins.bytecode.len() as u32;
		while label_at < scanned.label_operands.len() && scanned.label_operands[label_at].word_offset < start {
			label_at += 1;
		}
		let labels_start = label_at;
		while label_at < scanned.label_operands.len() && scanned.label_operands[label_at].word_offset < end {
			label_at += 1;
		}
		let labels = &scanned.label_operands[labels_start..label_at];

		match ins.opcode {
			dmasm::Opcode::DbgFile => {
				current_file = ins.bytecode.get(1).copied().and_then(|id| {
					*file_ids.entry(id).or_insert_with(|| {
						let name = file_name(id)?;
						if let Some(existing) = files.iter().position(|file| *file == name) {
							Some(existing)
						} else {
							files.push(name);
							Some(files.len() - 1)
						}
					})
				});
				current_line = None;
				continue;
			}
			dmasm::Opcode::DbgLine => {
				current_line = ins.bytecode.get(1).copied();
				continue;
			}
			_ => {}
		}

		let Some(kind) = branch_kind(ins.opcode) else {
			continue;
		};
		let (Some(file_idx), Some(line)) = (current_file, current_line) else {
			continue;
		};
		if line == 0 || line as usize >= MOST_LINES || files[file_idx] == HELPER_FILE {
			continue;
		}

		let mut targets = Vec::new();
		let mut add_target = |dest: u32| {
			if is_start(dest) && !targets.contains(&dest) {
				targets.push(dest);
			}
		};
		match kind {
			BranchKind::Binary => {
				add_target(end);
				if let Some(label) = labels.first() {
					add_target(label.target);
				}
			}
			BranchKind::Multiway => {
				for label in labels {
					add_target(label.target);
				}
			}
		}

		if targets.len() < 2 {
			continue;
		}

		let decision = decisions.entry((file_idx, line)).or_insert(0);
		let ordinal = *decision;
		*decision += 1;
		sites.push(BranchSite {
			offset: start,
			opcode: ins.opcode,
			file: files[file_idx].clone(),
			line,
			decision: ordinal,
			targets
		});
	}

	sites
}

fn discover_branches_with_opcodes(
	words: &[u32],
	has_caller_and_callee: bool,
	file_name: impl FnMut(u32) -> Option<String>
) -> (Vec<BranchSite>, Vec<u32>) {
	let sites = discover_branches(words, has_caller_and_callee, file_name);
	let mut successor_opcodes = vec![];
	for site in &sites {
		for &target in &site.targets {
			if let Some(&op) = words.get(target as usize) {
				if !successor_opcodes.contains(&op) {
					successor_opcodes.push(op);
				}
			}
		}
	}
	(sites, successor_opcodes)
}

fn byond_file_name(id: u32) -> Option<String> {
	let name = unsafe { StringRef::from_id(StringId::new(id)) };
	Some(String::from_utf8_lossy(&name.to_bytes()).into_owned())
}

fn load_branch_code(byond: Byond, proc_id: ProcId, bytecode: *mut u32) -> Option<(Vec<BranchSite>, Vec<u32>)> {
	if crate::launched::is_installed_helper(proc_id) {
		return None;
	}
	let proc = auxtools::internals::procs::from_id(byond, proc_id)?;
	let (current, _) = unsafe { proc.bytecode_mut_ptr() };
	let has_caller_and_callee = crate::has_caller_and_callee();
	if std::ptr::eq(current, bytecode) {
		let words = original_code(&proc);
		Some(discover_branches_with_opcodes(&words, has_caller_and_callee, byond_file_name))
	} else {
		let hooked = auxtools::internals::bytecode::bytecode_at(byond, bytecode)?;
		let words = original_words(bytecode, hooked);
		Some(discover_branches_with_opcodes(&words, has_caller_and_callee, byond_file_name))
	}
}

struct HeardOpcodes {
	opcodes: Vec<u32>,
	mask: [u64; 8]
}

impl HeardOpcodes {
	fn new() -> Self {
		let mut heard = Self {
			opcodes: Vec::with_capacity(32),
			mask: [0; 8]
		};
		heard.insert(OPCODE_THROW);
		heard.insert(DBG_LINE);
		for opcode in BRANCH_OPCODES {
			heard.insert(opcode);
		}
		heard
	}

	fn insert(&mut self, opcode: u32) -> bool {
		let idx = opcode as usize;
		if idx < 512 {
			let bit = 1u64 << (idx & 63);
			let slot = &mut self.mask[idx >> 6];
			if *slot & bit != 0 {
				return false;
			}
			*slot |= bit;
			self.opcodes.push(opcode);
			return true;
		}
		if self.opcodes.contains(&opcode) {
			return false;
		}
		self.opcodes.push(opcode);
		true
	}

	fn as_slice(&self) -> &[u32] {
		&self.opcodes
	}
}

struct RecordedSite {
	site: BranchSite,
	hits: Vec<u64>
}

struct BranchCode {
	sites: Vec<RecordedSite>
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingBranch {
	proc: u32,
	bytecode: usize,
	site: usize
}

struct CurrentProc {
	proc_id: u32,
	proc_ref: ProcRef,
	linked: bool,
	helper: bool,
	bytecode_addr: usize,
	lines: Vec<(String, u32)>,
	sites: Vec<BranchSite>
}

struct File {
	name: String,
	hits: Vec<u32>
}

struct Recording {
	files: HashMap<u32, Box<File>>,
	last: (u32, *mut File),
	heard: HeardOpcodes,
	branch_codes: HashMap<(u32, usize), Option<BranchCode>>,
	pending: HashMap<u32, PendingBranch>
}

static RECORDING: ByondCell<RefCell<Option<Box<Recording>>>> = ByondCell::new(|| RefCell::new(None));

fn take(byond: Byond) -> Option<Box<Recording>> {
	RECORDING.get(byond).ok()?.try_borrow_mut().ok()?.take()
}

pub fn start(byond: Byond) {
	if let Some(mut recording) = RECORDING.get(byond).ok().and_then(|recording| recording.try_borrow_mut().ok()) {
		*recording = Some(Box::new(Recording::new()));
	}
	instruction_hook::hear_all();
}

pub fn running(byond: Byond) -> bool {
	RECORDING
		.get(byond)
		.is_ok_and(|recording| recording.try_borrow().is_ok_and(|recording| recording.is_some()))
}

pub(crate) fn with_heard<R>(byond: Byond, use_heard: impl FnOnce(&[u32]) -> R) -> Option<R> {
	let recording = RECORDING.get(byond).ok()?.try_borrow().ok()?;
	let recording = recording.as_deref()?;
	Some(use_heard(recording.heard.as_slice()))
}

pub fn stop(byond: Byond) -> Option<Coverage> {
	let recording = take(byond)?;
	instruction_hook::hear_all();
	Some(recording.report(byond))
}

pub fn discard(byond: Byond) {
	if take(byond).is_some() {
		instruction_hook::hear_all();
	}
}

pub(crate) fn runtime_error(byond: Byond, ctx: *mut ExecutionContext) {
	if ctx.is_null() {
		return;
	}
	let Some(mut recording) = RECORDING.get(byond).ok().and_then(|recording| recording.try_borrow_mut().ok()) else {
		return;
	};
	let Some(recording) = recording.as_mut() else {
		return;
	};
	unsafe {
		let instance = *(*ctx).proc_instance();
		if !instance.is_null() {
			recording.clear_pending((*instance).argslist_idx.id);
		}
	}
}

#[shutdown(world)]
fn coverage_shutdown(byond: Byond) {
	discard(byond);
}

#[inline]
pub fn enter(byond: Byond, ctx: *mut ExecutionContext) {
	let Some(mut recording) = RECORDING.get(byond).ok().and_then(|recording| recording.try_borrow_mut().ok()) else {
		return;
	};
	unsafe {
		let Some(recording) = recording.as_mut() else {
			return;
		};
		let bytecode = *(*ctx).bytecode();
		let offset = *(*ctx).bytecode_offset() as u32;
		let at = bytecode.add(offset as usize);
		let opcode = original_opcode(at);
		let instance = *(*ctx).proc_instance();
		if !instance.is_null() {
			let instance_id = (*instance).argslist_idx.id;
			let proc_id = (*instance).proc;
			let grew = recording.step_branch(instance_id, proc_id.index(), bytecode as usize, offset, opcode, || {
				load_branch_code(byond, proc_id, bytecode)
			});
			if grew {
				instruction_hook::hear_all();
			}
		}
		if let Some(line) = original_dbg_line(at) {
			if !matches!(original_opcode(at.add(2)), DBG_LINE | DBG_FILE) {
				recording.ran(*(*ctx).filename(), line);
			}
		}
	}
}

impl Recording {
	fn new() -> Self {
		Self {
			files: HashMap::new(),
			last: (0, std::ptr::null_mut()),
			heard: HeardOpcodes::new(),
			branch_codes: HashMap::new(),
			pending: HashMap::new()
		}
	}

	fn clear_pending(&mut self, instance_id: u32) {
		self.pending.remove(&instance_id);
	}

	#[inline]
	fn step_branch(
		&mut self,
		instance_id: u32,
		proc_id: u32,
		bytecode_addr: usize,
		offset: u32,
		opcode: u32,
		load: impl FnOnce() -> Option<(Vec<BranchSite>, Vec<u32>)>
	) -> bool {
		if !self.pending.is_empty() {
			if let Some(pending) = self.pending.remove(&instance_id) {
				if pending.proc == proc_id && pending.bytecode == bytecode_addr {
					if let Some(Some(code)) = self.branch_codes.get_mut(&(pending.proc, pending.bytecode)) {
						if let Some(entry) = code.sites.get_mut(pending.site) {
							if let Some(target_idx) = entry.site.targets.iter().position(|&target| target == offset) {
								entry.hits[target_idx] = entry.hits[target_idx].saturating_add(1);
							}
						}
					}
				}
			}
		}

		if !is_branch_opcode(opcode) {
			return false;
		}

		let mut grew = false;
		let key = (proc_id, bytecode_addr);
		if !self.branch_codes.contains_key(&key) {
			let loaded = load().and_then(|(sites, successor_opcodes)| {
				if sites.is_empty() {
					return None;
				}
				for op in successor_opcodes {
					grew |= self.heard.insert(op);
				}
				Some(BranchCode {
					sites: sites
						.into_iter()
						.map(|site| {
							let len = site.targets.len();
							RecordedSite { site, hits: vec![0; len] }
						})
						.collect()
				})
			});
			self.branch_codes.insert(key, loaded);
		}
		if let Some(Some(code)) = self.branch_codes.get(&key) {
			if let Ok(site) = code.sites.binary_search_by_key(&offset, |entry| entry.site.offset) {
				self.pending.insert(instance_id, PendingBranch {
					proc: proc_id,
					bytecode: bytecode_addr,
					site
				});
			}
		}
		grew
	}

	#[inline]
	unsafe fn ran(&mut self, file: StringId, line: u32) {
		self.ran_in(file.index(), line, || {
			let name = unsafe { StringRef::from_id(file) };
			String::from_utf8_lossy(&name.to_bytes()).into_owned()
		});
	}

	#[inline]
	fn ran_in(&mut self, file: u32, line: u32, name: impl FnOnce() -> String) {
		if self.last.0 != file || self.last.1.is_null() {
			let known = self.files.entry(file).or_insert_with(|| Box::new(File { name: name(), hits: vec![] }));
			self.last = (file, &mut **known);
		}
		let hits = unsafe { &mut (*self.last.1).hits };
		let line = line as usize;
		if line >= hits.len() {
			if line >= MOST_LINES {
				return;
			}
			hits.resize(line + 1, 0);
		}
		hits[line] = hits[line].saturating_add(1);
	}

	fn report(self, byond: Byond) -> Coverage {
		self.build_report(current_procs(byond))
	}

	fn build_report(self, procs: Vec<CurrentProc>) -> Coverage {
		let mut files: BTreeMap<String, (BTreeMap<u32, u64>, Vec<CoveredBranch>)> = BTreeMap::new();
		for proc in &procs {
			for (file, line) in &proc.lines {
				if file == HELPER_FILE {
					continue;
				}
				let (lines, _) = files.entry(file.clone()).or_default();
				lines.entry(*line).or_insert(0);
			}
		}

		for file in self.files.into_values() {
			let Some((lines, _)) = files.get_mut(&file.name) else {
				continue;
			};
			for (line, hits) in lines.iter_mut() {
				*hits = hits.saturating_add(file.hits.get(*line as usize).copied().unwrap_or(0) as u64);
			}
		}

		let mut recorded_by_proc: HashMap<u32, Vec<(usize, BranchCode)>> = HashMap::new();
		for ((proc_id, bytecode_addr), code) in self.branch_codes {
			if let Some(code) = code {
				recorded_by_proc.entry(proc_id).or_default().push((bytecode_addr, code));
			}
		}

		for proc in procs {
			if !proc.linked || proc.helper || proc.sites.is_empty() {
				continue;
			}
			let mut hits: Vec<Vec<u64>> = proc.sites.iter().map(|site| vec![0; site.targets.len()]).collect();
			if let Some(recorded_codes) = recorded_by_proc.get(&proc.proc_id) {
				for (bytecode_addr, code) in recorded_codes {
					if *bytecode_addr == proc.bytecode_addr {
						for recorded in &code.sites {
							if let Ok(idx) = proc.sites.binary_search_by_key(&recorded.site.offset, |site| site.offset) {
								if hits[idx].len() == recorded.hits.len() {
									for (total, added) in hits[idx].iter_mut().zip(&recorded.hits) {
										*total = total.saturating_add(*added);
									}
								}
							}
						}
					} else {
						for recorded in &code.sites {
							if let Some(idx) = proc.sites.iter().position(|site| {
								site.file == recorded.site.file
									&& site.line == recorded.site.line
									&& site.decision == recorded.site.decision
									&& site.opcode == recorded.site.opcode
									&& site.targets.len() == recorded.hits.len()
							}) {
								for (total, added) in hits[idx].iter_mut().zip(&recorded.hits) {
									*total = total.saturating_add(*added);
								}
							}
						}
					}
				}
			}
			for (site, site_hits) in proc.sites.into_iter().zip(hits) {
				let Some((lines, branches)) = files.get_mut(&site.file) else {
					continue;
				};
				if !lines.contains_key(&site.line) {
					continue;
				}
				branches.push(CoveredBranch {
					line: site.line,
					proc: proc.proc_ref.clone(),
					decision: site.decision,
					hits: site_hits
				});
			}
		}

		for (_, branches) in files.values_mut() {
			branches.sort_by(|a, b| (a.line, &a.proc, a.decision).cmp(&(b.line, &b.proc, b.decision)));
		}

		Coverage {
			files: files
				.into_iter()
				.map(|(file, (lines, branches))| CoveredFile {
					file,
					lines: lines.into_iter().map(|(line, hits)| CoveredLine { line, hits }).collect(),
					branches
				})
				.collect()
		}
	}
}

fn current_procs(byond: Byond) -> Vec<CurrentProc> {
	let has_caller_and_callee = crate::has_caller_and_callee();
	let mut procs = vec![];
	for id in 0..unsafe { runtime_tables::proc_count() } {
		let Some(proc) = auxtools::internals::procs::from_id(byond, ProcId::new(id)) else {
			continue;
		};
		let words = original_code(&proc);
		let code = Code::read(&words, &mut crate::DisassembleEnv { byond });
		let lines: Vec<(String, u32)> = code
			.lines_with_code()
			.into_iter()
			.filter(|(file, _)| *file != HELPER_FILE)
			.map(|(file, line)| (file.to_owned(), line))
			.collect();
		let helper = crate::launched::is_installed_helper(proc.id());
		let sites = if helper {
			vec![]
		} else {
			discover_branches(&words, has_caller_and_callee, byond_file_name)
		};
		if lines.is_empty() && sites.is_empty() {
			continue;
		}
		let proc_ref = if sites.is_empty() {
			ProcRef {
				path: String::new(),
				override_id: 0
			}
		} else {
			crate::unnamed::proc_ref(&proc)
		};
		let linked = sites.is_empty() || crate::unnamed::find(&proc_ref.path, proc_ref.override_id).is_some_and(|found| found.id() == proc.id());
		let (bytecode_ptr, _) = unsafe { proc.bytecode_mut_ptr() };
		procs.push(CurrentProc {
			proc_id: id,
			proc_ref,
			linked,
			helper,
			bytecode_addr: bytecode_ptr as usize,
			lines,
			sites
		});
	}
	procs
}

#[cfg(test)]
mod tests {
	use dmasm::Opcode;

	use super::*;

	fn file(id: u32) -> [u32; 2] {
		[Opcode::DbgFile.word(), id]
	}

	fn line(number: u32) -> [u32; 2] {
		[Opcode::DbgLine.word(), number]
	}

	fn test_file_name(id: u32) -> Option<String> {
		match id {
			0 => Some(HELPER_FILE.to_owned()),
			99 => None,
			other => Some(format!("file{}.dm", other))
		}
	}

	#[test]
	fn branch_opcode_table_matches_branch_kind() {
		let mut found = vec![];
		for word in 0..0x200u32 {
			if let Some(opcode) = Opcode::from_word(word) {
				if branch_kind(opcode).is_some() {
					found.push(word);
				}
			}
		}
		assert_eq!(found, BRANCH_OPCODES);
		for excluded in [
			Opcode::Jmp,
			Opcode::JmpLoop,
			Opcode::Catch,
			Opcode::TryJmp,
			Opcode::Try,
			Opcode::Throw,
			Opcode::Spawn,
			Opcode::IterNext,
			Opcode::KeyValueIter,
			Opcode::Test,
			Opcode::Pick,
			Opcode::Ret,
			Opcode::End,
			Opcode::Sleep,
			Opcode::CallGlob
		] {
			assert_eq!(branch_kind(excluded), None, "{:?} must be excluded", excluded);
		}
	}

	#[test]
	fn discovers_all_binary_opcodes_including_backward_and_variable_length_ranges() {
		const LOCAL: u32 = 0xFFDA;
		const SET_CACHE: u32 = 0xFFDC;
		const SRC: u32 = 0xFFCE;

		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(10));
		let loop_head = words.len() as u32;
		words.extend([Opcode::PushInt.word(), 1]);

		let jnz_at = words.len() as u32;
		words.extend([Opcode::Jnz.word(), 0]);
		let jz_at = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let jmp_or_at = words.len() as u32;
		words.extend([Opcode::JmpOr.word(), 0]);
		let jmp_and_at = words.len() as u32;
		words.extend([Opcode::JmpAnd.word(), 0]);
		let jnz_loop_at = words.len() as u32;
		words.extend([Opcode::JnzLoop.word(), loop_head]);
		let jz_loop_at = words.len() as u32;
		words.extend([Opcode::JzLoop.word(), loop_head]);
		let for_range_at = words.len() as u32;
		words.extend([Opcode::ForRange.word(), 0, LOCAL, 0]);
		let for_range_step_at = words.len() as u32;
		words.extend([Opcode::ForRangeStep.word(), 0, SET_CACHE, SRC, 7]);
		let cache_jmp_at = words.len() as u32;
		words.extend([Opcode::SetCacheJmpIfNull.word(), 0]);
		let cache_pop_at = words.len() as u32;
		words.extend([Opcode::SetCachePopJmpIfNull.word(), 0]);
		let done = words.len() as u32;
		words.push(Opcode::Ret.word());

		for at in [
			jnz_at,
			jz_at,
			jmp_or_at,
			jmp_and_at,
			for_range_at,
			for_range_step_at,
			cache_jmp_at,
			cache_pop_at
		] {
			words[at as usize + 1] = done;
		}

		let sites = discover_branches(&words, true, test_file_name);
		let summary: Vec<_> = sites
			.iter()
			.map(|site| (site.offset, site.opcode, site.line, site.decision, site.targets.clone()))
			.collect();
		assert_eq!(
			summary,
			[
				(jnz_at, Opcode::Jnz, 10, 0, vec![jz_at, done]),
				(jz_at, Opcode::Jz, 10, 1, vec![jmp_or_at, done]),
				(jmp_or_at, Opcode::JmpOr, 10, 2, vec![jmp_and_at, done]),
				(jmp_and_at, Opcode::JmpAnd, 10, 3, vec![jnz_loop_at, done]),
				(jnz_loop_at, Opcode::JnzLoop, 10, 4, vec![jz_loop_at, loop_head]),
				(jz_loop_at, Opcode::JzLoop, 10, 5, vec![for_range_at, loop_head]),
				(for_range_at, Opcode::ForRange, 10, 6, vec![for_range_step_at, done]),
				(for_range_step_at, Opcode::ForRangeStep, 10, 7, vec![cache_jmp_at, done]),
				(cache_jmp_at, Opcode::SetCacheJmpIfNull, 10, 8, vec![cache_pop_at, done]),
				(cache_pop_at, Opcode::SetCachePopJmpIfNull, 10, 9, vec![done])
			][..9]
		);
		assert_eq!(sites.len(), 9);
		assert!(sites.iter().all(|site| site.file == "file1.dm"));

		let mut separate = words;
		let after_pop = done;
		separate[cache_pop_at as usize + 1] = loop_head;
		let sites = discover_branches(&separate, true, test_file_name);
		assert_eq!(sites.len(), 10);
		assert_eq!(sites[9], BranchSite {
			offset: cache_pop_at,
			opcode: Opcode::SetCachePopJmpIfNull,
			file: "file1.dm".to_owned(),
			line: 10,
			decision: 9,
			targets: vec![after_pop, loop_head]
		});
	}

	#[test]
	fn discovers_multiway_opcodes_preserving_table_order_and_deduplicating() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(20));
		let switch_at = words.len() as u32;
		words.extend([Opcode::Switch.word(), 3, 0, 0, 0, 0, 0, 0, 0x2A, 0x3F80, 0, 0, 0]);
		words.extend(line(21));
		let pick_switch_at = words.len() as u32;
		words.extend([Opcode::PickSwitch.word(), 2, 10, 0, 30, 0, 0]);
		words.extend(line(22));
		let switch_range_at = words.len() as u32;
		words.extend([Opcode::SwitchRange.word(), 1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
		words.extend(line(23));
		let pick_prob_at = words.len() as u32;
		words.extend([Opcode::PickProb.word(), 3, 0, 0, 0]);

		let a = words.len() as u32;
		words.push(Opcode::Pop.word());
		let b = words.len() as u32;
		words.push(Opcode::Pop.word());
		let c = words.len() as u32;
		words.push(Opcode::Pop.word());
		let default = words.len() as u32;
		words.push(Opcode::Ret.word());

		words[switch_at as usize + 4] = b;
		words[switch_at as usize + 7] = a;
		words[switch_at as usize + 11] = b;
		words[switch_at as usize + 12] = default;

		words[pick_switch_at as usize + 3] = a;
		words[pick_switch_at as usize + 5] = default;
		words[pick_switch_at as usize + 6] = default;

		words[switch_range_at as usize + 6] = c;
		words[switch_range_at as usize + 10] = a;
		words[switch_range_at as usize + 13] = c;
		words[switch_range_at as usize + 14] = default;

		words[pick_prob_at as usize + 2] = c;
		words[pick_prob_at as usize + 3] = a;
		words[pick_prob_at as usize + 4] = c;

		let sites = discover_branches(&words, true, test_file_name);
		assert_eq!(sites, [
			BranchSite {
				offset: switch_at,
				opcode: Opcode::Switch,
				file: "file1.dm".to_owned(),
				line: 20,
				decision: 0,
				targets: vec![b, a, default]
			},
			BranchSite {
				offset: pick_switch_at,
				opcode: Opcode::PickSwitch,
				file: "file1.dm".to_owned(),
				line: 21,
				decision: 0,
				targets: vec![a, default]
			},
			BranchSite {
				offset: switch_range_at,
				opcode: Opcode::SwitchRange,
				file: "file1.dm".to_owned(),
				line: 22,
				decision: 0,
				targets: vec![c, a, default]
			},
			BranchSite {
				offset: pick_prob_at,
				opcode: Opcode::PickProb,
				file: "file1.dm".to_owned(),
				line: 23,
				decision: 0,
				targets: vec![c, a]
			}
		]);
	}

	#[test]
	fn skips_excluded_opcodes_invalid_targets_and_filtered_locations() {
		let mut words: Vec<u32> = vec![];
		words.extend([Opcode::Jz.word(), 6]);
		words.extend(file(0));
		words.extend(line(5));
		words.extend([Opcode::Jz.word(), 12]);
		words.extend(file(1));
		words.extend([Opcode::Jz.word(), 12]);
		words.extend(line(0));
		words.extend([Opcode::Jz.word(), 14]);
		words.extend(line(MOST_LINES as u32));
		words.extend([Opcode::Jz.word(), 18]);
		words.extend(line(10));
		words.extend([Opcode::Jmp.word(), 22]);
		words.extend([Opcode::Spawn.word(), 24]);
		words.extend([Opcode::Try.word(), 26]);
		let mid_instruction_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 1]);
		let oob_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 999]);
		let same_target_switch = words.len() as u32;
		words.extend([Opcode::Switch.word(), 1, 0, 0, 0, 0]);
		let kept_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		words.extend(file(2));
		let unlined_file2_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		words.extend(line(3));
		let file2_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		words.extend(file(99));
		words.extend(line(4));
		let unknown_file_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		words.extend(file(1));
		words.extend(line(10));
		let returned_to_file1_jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let end = words.len() as u32;
		words.push(Opcode::Ret.word());

		words[same_target_switch as usize + 4] = end;
		words[same_target_switch as usize + 5] = end;
		words[kept_jz as usize + 1] = end;
		words[unlined_file2_jz as usize + 1] = end;
		words[file2_jz as usize + 1] = end;
		words[unknown_file_jz as usize + 1] = end;
		words[returned_to_file1_jz as usize + 1] = end;

		let sites = discover_branches(&words, true, test_file_name);
		assert_eq!(
			sites,
			[
				BranchSite {
					offset: kept_jz,
					opcode: Opcode::Jz,
					file: "file1.dm".to_owned(),
					line: 10,
					decision: 0,
					targets: vec![kept_jz + 2, end]
				},
				BranchSite {
					offset: file2_jz,
					opcode: Opcode::Jz,
					file: "file2.dm".to_owned(),
					line: 3,
					decision: 0,
					targets: vec![file2_jz + 2, end]
				},
				BranchSite {
					offset: returned_to_file1_jz,
					opcode: Opcode::Jz,
					file: "file1.dm".to_owned(),
					line: 10,
					decision: 1,
					targets: vec![end]
				}
			][..2]
		);
		let _ = (mid_instruction_jz, oob_jz);

		let mut with_distinct_return = words;
		with_distinct_return[returned_to_file1_jz as usize + 1] = kept_jz;
		let sites = discover_branches(&with_distinct_return, true, test_file_name);
		assert_eq!(sites.len(), 3);
		assert_eq!(sites[2].file, "file1.dm");
		assert_eq!(sites[2].line, 10);
		assert_eq!(sites[2].decision, 1);
		assert_eq!(sites[2].targets, vec![end, kept_jz]);
	}

	#[test]
	fn respects_byond_version_for_caller_operand_length() {
		const CALLER: u32 = 0xFFF0;

		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(7));
		let range_at = words.len() as u32;
		words.extend([Opcode::ForRange.word(), 0, CALLER]);
		let after = words.len() as u32;
		words.push(Opcode::Pop.word());
		let exit = words.len() as u32;
		words.push(Opcode::Ret.word());
		words[range_at as usize + 1] = exit;

		let sites_516 = discover_branches(&words, true, test_file_name);
		let sites_515 = discover_branches(&words, false, test_file_name);
		assert_eq!(sites_516.len(), 1);
		assert_eq!(sites_515.len(), 1);
		assert_eq!(sites_516[0].targets, vec![after, exit]);
		assert_eq!(sites_515[0].targets, vec![after, exit]);

		let trailing = [file(1).as_slice(), line(7).as_slice(), &[Opcode::Jz.word(), 0]].concat();
		assert_eq!(discover_branches(&trailing, true, test_file_name), []);
	}

	fn proc_ref(path: &str, override_id: u32) -> ProcRef {
		ProcRef {
			path: path.to_owned(),
			override_id
		}
	}

	fn step(recording: &mut Recording, instance_id: u32, proc_id: u32, bytecode_addr: usize, offset: u32, words: &[u32]) -> bool {
		recording.step_branch(instance_id, proc_id, bytecode_addr, offset, words[offset as usize], || {
			Some(discover_branches_with_opcodes(words, true, test_file_name))
		})
	}

	fn current_proc(proc_id: u32, path: &str, override_id: u32, bytecode_addr: usize, lines: &[(&str, u32)], words: &[u32]) -> CurrentProc {
		CurrentProc {
			proc_id,
			proc_ref: proc_ref(path, override_id),
			linked: true,
			helper: false,
			bytecode_addr,
			lines: lines.iter().map(|&(f, l)| (f.to_owned(), l)).collect(),
			sites: discover_branches(words, true, test_file_name)
		}
	}

	#[test]
	fn records_taken_fallthrough_consecutive_and_shared_successors_without_dbgline() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(10));
		let first_branch = words.len() as u32;
		words.extend([Opcode::JmpAnd.word(), 0]);
		let second_branch = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let body = words.len() as u32;
		words.extend([Opcode::PushInt.word(), 1]);
		let shared = words.len() as u32;
		words.push(Opcode::Ret.word());
		words[first_branch as usize + 1] = shared;
		words[second_branch as usize + 1] = shared;

		let mut recording = Recording::new();
		assert!(recording.heard.as_slice().contains(&OPCODE_THROW));
		assert!(recording.heard.as_slice().contains(&DBG_LINE));
		for op in BRANCH_OPCODES {
			assert!(recording.heard.as_slice().contains(&op));
		}
		assert!(!recording.heard.as_slice().contains(&Opcode::PushInt.word()));
		assert!(!recording.heard.as_slice().contains(&Opcode::Ret.word()));

		let grew = step(&mut recording, 1, 7, 0x1000, first_branch, &words);
		assert!(grew);
		assert!(recording.heard.as_slice().contains(&Opcode::PushInt.word()));
		assert!(recording.heard.as_slice().contains(&Opcode::Ret.word()));

		assert!(!step(&mut recording, 1, 7, 0x1000, second_branch, &words));
		assert!(!step(&mut recording, 1, 7, 0x1000, body, &words));

		assert!(!step(&mut recording, 2, 7, 0x1000, first_branch, &words));
		assert!(!step(&mut recording, 2, 7, 0x1000, shared, &words));

		assert!(!step(&mut recording, 3, 7, 0x1000, first_branch, &words));
		assert!(!step(&mut recording, 3, 7, 0x1000, second_branch, &words));
		assert!(!step(&mut recording, 3, 7, 0x1000, shared, &words));

		let report = recording.build_report(vec![current_proc(7, "/proc/check", 0, 0x1000, &[("file1.dm", 10)], &words)]);
		assert_eq!(report.files.len(), 1);
		assert_eq!(report.files[0].branches, [
			CoveredBranch {
				line: 10,
				proc: proc_ref("/proc/check", 0),
				decision: 0,
				hits: vec![2, 1]
			},
			CoveredBranch {
				line: 10,
				proc: proc_ref("/proc/check", 0),
				decision: 1,
				hits: vec![1, 1]
			}
		]);
	}

	#[test]
	fn isolates_nested_and_sleeping_frames_by_proc_instance_id() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(12));
		let jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let fall = words.len() as u32;
		words.push(Opcode::Sleep.word());
		let jump = words.len() as u32;
		words.push(Opcode::Ret.word());
		words[jz as usize + 1] = jump;

		let mut recording = Recording::new();
		assert!(step(&mut recording, 10, 3, 0x2000, jz, &words));
		assert!(!step(&mut recording, 11, 3, 0x2000, jz, &words));
		assert!(!step(&mut recording, 11, 3, 0x2000, jump, &words));
		assert!(!step(&mut recording, 10, 3, 0x2000, fall, &words));

		let report = recording.build_report(vec![current_proc(3, "/proc/sleeper", 0, 0x2000, &[("file1.dm", 12)], &words)]);
		assert_eq!(report.files[0].branches, [CoveredBranch {
			line: 12,
			proc: proc_ref("/proc/sleeper", 0),
			decision: 0,
			hits: vec![1, 1]
		}]);
	}

	#[test]
	fn merges_compatible_reloaded_bytecode_and_drops_incompatible_or_removed_sites() {
		let make_binary = |opcode: Opcode, line_num: u32| -> (Vec<u32>, u32, u32, u32) {
			let mut words = vec![];
			words.extend(file(1));
			words.extend(line(line_num));
			let at = words.len() as u32;
			words.extend([opcode.word(), 0]);
			let fall = words.len() as u32;
			words.push(Opcode::Pop.word());
			let jump = words.len() as u32;
			words.push(Opcode::Ret.word());
			words[at as usize + 1] = jump;
			(words, at, fall, jump)
		};

		let (old_same, old_at, old_fall, _) = make_binary(Opcode::Jz, 5);
		let (new_same, new_at, _, new_jump) = make_binary(Opcode::Jz, 5);
		let (old_changed, changed_at, changed_fall, _) = make_binary(Opcode::Jz, 8);
		let (new_changed, ..) = make_binary(Opcode::Jnz, 8);
		let (uncalled, ..) = make_binary(Opcode::Jz, 15);

		let mut recording = Recording::new();
		step(&mut recording, 1, 1, 0x1000, old_at, &old_same);
		step(&mut recording, 1, 1, 0x1000, old_fall, &old_same);
		step(&mut recording, 2, 1, 0x1100, new_at, &new_same);
		step(&mut recording, 2, 1, 0x1100, new_jump, &new_same);

		step(&mut recording, 3, 2, 0x2000, changed_at, &old_changed);
		step(&mut recording, 3, 2, 0x2000, changed_fall, &old_changed);

		step(&mut recording, 4, 99, 0x9000, old_at, &old_same);
		step(&mut recording, 4, 99, 0x9000, old_fall, &old_same);

		let report = recording.build_report(vec![
			current_proc(1, "/proc/reloaded", 0, 0x1100, &[("file1.dm", 5)], &new_same),
			current_proc(2, "/proc/changed", 0, 0x2100, &[("file1.dm", 8)], &new_changed),
			current_proc(3, "/proc/uncalled", 0, 0x3000, &[("file1.dm", 15)], &uncalled),
		]);
		assert_eq!(report.files[0].branches, [
			CoveredBranch {
				line: 5,
				proc: proc_ref("/proc/reloaded", 0),
				decision: 0,
				hits: vec![1, 1]
			},
			CoveredBranch {
				line: 8,
				proc: proc_ref("/proc/changed", 0),
				decision: 0,
				hits: vec![0, 0]
			},
			CoveredBranch {
				line: 15,
				proc: proc_ref("/proc/uncalled", 0),
				decision: 0,
				hits: vec![0, 0]
			}
		]);
	}

	#[test]
	fn unlinked_removed_proc_does_not_leak_hits_into_reintroduced_replacement() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(14));
		let jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let fall = words.len() as u32;
		words.push(Opcode::Pop.word());
		let jump = words.len() as u32;
		words.push(Opcode::Ret.word());
		words[jz as usize + 1] = jump;

		let mut recording = Recording::new();
		step(&mut recording, 1, 10, 0x1000, jz, &words);
		step(&mut recording, 1, 10, 0x1000, fall, &words);

		let mut removed = current_proc(10, "/proc/reborn", 0, 0x1000, &[("file1.dm", 14)], &words);
		removed.linked = false;
		let replacement = current_proc(11, "/proc/reborn", 0, 0x2000, &[("file1.dm", 14)], &words);

		let report = recording.build_report(vec![removed, replacement]);
		assert_eq!(report.files[0].branches, [CoveredBranch {
			line: 14,
			proc: proc_ref("/proc/reborn", 0),
			decision: 0,
			hits: vec![0, 0]
		}]);
	}

	#[test]
	fn excludes_installed_debugger_helpers_but_keeps_world_owned_auxtools_procs() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		words.extend(line(6));
		let jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let fall = words.len() as u32;
		words.push(Opcode::Pop.word());
		let jump = words.len() as u32;
		words.push(Opcode::Ret.word());
		words[jz as usize + 1] = jump;

		let mut recording = Recording::new();
		step(&mut recording, 1, 20, 0x5000, jz, &words);
		step(&mut recording, 1, 20, 0x5000, fall, &words);
		step(&mut recording, 2, 21, 0x6000, jz, &words);
		step(&mut recording, 2, 21, 0x6000, jump, &words);

		let world_keepalive = current_proc(20, "/proc/auxtools_keepalive", 0, 0x5000, &[("file1.dm", 6)], &words);
		let mut installed_stub = current_proc(21, "/proc/auxtools_expr_stub", 0, 0x6000, &[("file1.dm", 6)], &words);
		installed_stub.helper = true;
		let report = recording.build_report(vec![world_keepalive, installed_stub]);
		assert_eq!(report.files[0].branches, [CoveredBranch {
			line: 6,
			proc: proc_ref("/proc/auxtools_keepalive", 0),
			decision: 0,
			hits: vec![1, 0]
		}]);
	}

	#[test]
	fn handles_patched_opcodes_unwinding_mismatch_saturation_and_reset() {
		let mut words: Vec<u32> = vec![];
		words.extend(file(1));
		let skipped_dbg_line = words.len() as u32;
		words.extend(line(2));
		let active_dbg_line = words.len() as u32;
		words.extend(line(3));
		let jz = words.len() as u32;
		words.extend([Opcode::Jz.word(), 0]);
		let fall = words.len() as u32;
		words.push(Opcode::Pop.word());
		let jump = words.len() as u32;
		words.push(Opcode::Ret.word());
		let other = words.len() as u32;
		words.push(Opcode::End.word());
		words[jz as usize + 1] = jump;

		let mut patched = words.clone();
		let addr = patched.as_ptr() as usize;
		let base = patched.as_mut_ptr();
		let mut recording = Recording::new();

		let patches = unsafe {
			[
				(
					base.add(skipped_dbg_line as usize),
					&words[skipped_dbg_line as usize..skipped_dbg_line as usize + 2]
				),
				(
					base.add(active_dbg_line as usize),
					&words[active_dbg_line as usize..active_dbg_line as usize + 2]
				),
				(base.add(jz as usize), &words[jz as usize..jz as usize + 2]),
				(base.add(jump as usize), &words[jump as usize..jump as usize + 1])
			]
		};

		crate::instruction_hooking::with_patched(&patches, || {
			assert_eq!(patched[active_dbg_line as usize], Opcode::AuxtoolsDebugBreak.word());
			assert_eq!(patched[active_dbg_line as usize + 1], Opcode::AuxtoolsDebugBreakNop.word());
			assert_eq!(patched[jz as usize], Opcode::AuxtoolsDebugBreak.word());
			assert_eq!(patched[jz as usize + 1], Opcode::AuxtoolsDebugBreakNop.word());
			assert_eq!(patched[jump as usize], Opcode::AuxtoolsDebugBreak.word());

			unsafe {
				let skipped_ptr = base.add(skipped_dbg_line as usize);
				assert_eq!(original_dbg_line(skipped_ptr), Some(2));
				assert_eq!(original_opcode(skipped_ptr.add(2)), DBG_LINE);

				let active_ptr = base.add(active_dbg_line as usize);
				let line_num = original_dbg_line(active_ptr).expect("patched DbgLine recovers line");
				assert_eq!(line_num, 3);
				assert!(!matches!(original_opcode(active_ptr.add(2)), DBG_LINE | DBG_FILE));
				recording.ran_in(1, line_num, || "file1.dm".to_owned());

				let jz_op = original_opcode(base.add(jz as usize));
				assert_eq!(jz_op, Opcode::Jz.word());
				let grew = recording.step_branch(5, 4, addr, jz, jz_op, || {
					let unpatched = original_words(base, patched.clone());
					Some(discover_branches_with_opcodes(&unpatched, true, test_file_name))
				});
				assert!(grew);
				assert!(recording.heard.as_slice().contains(&Opcode::Ret.word()));
				assert!(!recording.heard.as_slice().contains(&Opcode::AuxtoolsDebugBreak.word()));

				let jump_op = original_opcode(base.add(jump as usize));
				assert_eq!(jump_op, Opcode::Ret.word());
				recording.step_branch(5, 4, addr, jump, jump_op, || None);
			}
		});

		recording.step_branch(6, 4, addr, jz, Opcode::Jz.word(), || None);
		recording.clear_pending(6);
		recording.step_branch(6, 4, addr, fall, Opcode::Pop.word(), || None);

		recording.step_branch(7, 4, addr, jz, Opcode::Jz.word(), || None);
		recording.step_branch(7, 4, addr, other, Opcode::End.word(), || None);
		recording.step_branch(7, 4, addr, fall, Opcode::Pop.word(), || None);

		if let Some(Some(code)) = recording.branch_codes.get_mut(&(4, addr)) {
			assert_eq!(code.sites[0].hits, vec![0, 1]);
			code.sites[0].hits[1] = u64::MAX;
		}
		recording.step_branch(8, 4, addr, jz, Opcode::Jz.word(), || None);
		recording.step_branch(8, 4, addr, jump, Opcode::Ret.word(), || None);

		let report = recording.build_report(vec![current_proc(4, "/proc/edge", 0, addr, &[("file1.dm", 3)], &words)]);
		assert_eq!(report.files[0].lines, [CoveredLine { line: 3, hits: 1 }]);
		assert_eq!(report.files[0].branches[0].hits, vec![0, u64::MAX]);

		let fresh = Recording::new();
		assert!(!fresh.heard.as_slice().contains(&Opcode::Pop.word()));
		assert!(!fresh.heard.as_slice().contains(&Opcode::Ret.word()));
		assert!(fresh.pending.is_empty());
		assert!(fresh.branch_codes.is_empty());
	}
}

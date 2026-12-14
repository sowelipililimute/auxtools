use std::{
	collections::HashMap,
	sync::{Arc, LazyLock, Mutex}
};

use auxtools::{
	init,
	internals::{debug, procs::ProcInternals, raw_types::procs::ProcId},
	shutdown, Proc
};
use auxtools_protocol::{file_names, LocalBlock, ProcLocalScopes};

use crate::code_index::{self, Code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotChoice {
	Slot(u32),
	Hidden,
	Fallback
}

#[derive(Debug, PartialEq, Eq)]
pub struct BoundScopes {
	names: Box<[String]>,
	offsets: Box<[u16]>,
	choices: Box<[SlotChoice]>
}

impl BoundScopes {
	pub fn choice(&self, name: &str, offset: u32) -> Option<SlotChoice> {
		let name_idx = self.names.binary_search_by(|entry| entry.as_str().cmp(name)).ok()?;
		let stride = self.names.len();
		let row = self.offsets.partition_point(|&start| u32::from(start) <= offset).checked_sub(1)?;
		Some(self.choices[row * stride + name_idx])
	}
}

enum Binding {
	Pending {
		scopes: Arc<ProcLocalScopes>,
		locals: Vec<String>
	},
	Ready {
		scopes: Arc<ProcLocalScopes>,
		locals: Vec<String>,
		bound: Option<Arc<BoundScopes>>
	}
}

impl Binding {
	fn matches(&self, scopes: &ProcLocalScopes, locals: &[String]) -> bool {
		match self {
			Self::Pending {
				scopes: had,
				locals: had_locals
			}
			| Self::Ready {
				scopes: had,
				locals: had_locals,
				..
			} => had.as_ref() == scopes && had_locals.as_slice() == locals
		}
	}
}

#[derive(Default)]
struct ScopeStore {
	by_version: HashMap<(ProcId, usize), Binding>,
	current: HashMap<ProcId, Arc<ProcLocalScopes>>
}

impl ScopeStore {
	fn record_resolved(&mut self, resolved: Vec<(ProcId, usize, Vec<String>, Arc<ProcLocalScopes>)>) {
		let mut next_current = HashMap::with_capacity(resolved.len());
		for (id, ptr, locals, proc_scopes) in resolved {
			next_current.insert(id, proc_scopes.clone());
			let key = (id, ptr);
			if self.by_version.get(&key).is_some_and(|had| had.matches(&proc_scopes, &locals)) {
				continue;
			}
			self.by_version.insert(key, Binding::Pending { scopes: proc_scopes, locals });
		}
		self.current = next_current;
	}
}

static SCOPES: LazyLock<Mutex<ScopeStore>> = LazyLock::new(Default::default);

pub fn record_source_scopes(scopes: &[ProcLocalScopes]) {
	let mut resolved: Vec<(ProcId, usize, Vec<String>, Arc<ProcLocalScopes>)> = Vec::with_capacity(scopes.len());
	for entry in scopes {
		let Some(proc) = crate::unnamed::find(&entry.proc.path, entry.proc.override_id) else {
			continue;
		};
		let (ptr, _) = unsafe { proc.bytecode_mut_ptr() };
		let locals = debug::local_names_for(&proc, ptr);
		resolved.push((proc.id(), ptr as usize, locals, Arc::new(entry.clone())));
	}

	let mut store = SCOPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	store.record_resolved(resolved);
}

pub fn pin_version(proc: &Proc, bytecode: *const u32) {
	let id = proc.id();
	let key = (id, bytecode as usize);
	let mut store = SCOPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	if store.by_version.contains_key(&key) {
		return;
	}
	let Some(scopes) = store.current.get(&id).cloned() else {
		return;
	};
	let locals = debug::local_names_for(proc, bytecode);
	store.by_version.insert(key, Binding::Pending { scopes, locals });
}

pub fn for_frame(frame: &debug::StackFrame) -> Option<Arc<BoundScopes>> {
	let id = frame.proc.id();
	let running_ptr = unsafe { *(*frame.context).bytecode() };
	let key = (id, running_ptr as usize);
	let (scopes, locals) = {
		let mut store = SCOPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
		if let Some(binding) = store.by_version.get(&key) {
			match binding {
				Binding::Ready { bound, .. } => return bound.clone(),
				Binding::Pending { scopes, locals } => (scopes.clone(), locals.clone())
			}
		} else {
			let (current_ptr, _) = unsafe { frame.proc.bytecode_mut_ptr() };
			if !std::ptr::eq(running_ptr, current_ptr) {
				return None;
			}
			let scopes = store.current.get(&id).cloned()?;
			let locals = debug::local_names_for(&frame.proc, running_ptr);
			store.by_version.insert(key, Binding::Pending {
				scopes: scopes.clone(),
				locals: locals.clone()
			});
			(scopes, locals)
		}
	};

	let code = code_index::exact_running(&frame.proc, running_ptr)?;
	let bound = bind(&scopes, &locals, &code).map(Arc::new);
	let mut store = SCOPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	if store.by_version.get(&key).is_some_and(|had| had.matches(&scopes, &locals)) {
		store.by_version.insert(key, Binding::Ready {
			scopes,
			locals,
			bound: bound.clone()
		});
	}
	bound
}

pub fn bind(scopes: &ProcLocalScopes, local_names: &[String], code: &Code) -> Option<BoundScopes> {
	if !code.is_complete() {
		return None;
	}
	code.lines().next()?;
	if scopes.declarations.len() != local_names.len() || !scopes.declarations.iter().zip(local_names).all(|(decl, name)| decl.name == *name) {
		return None;
	}
	if !valid_structure(scopes) {
		return None;
	}

	let mut duplicate_names: Vec<String> = local_names
		.iter()
		.filter(|name| local_names.iter().filter(|other| *other == *name).count() > 1)
		.cloned()
		.collect();
	duplicate_names.sort_unstable();
	duplicate_names.dedup();
	if duplicate_names.is_empty() {
		return None;
	}

	let file_map = map_files(code.files(), &scopes.files)?;
	if code.file().is_some() && file_map.first().copied().flatten().is_none() {
		return None;
	}

	let min_line_by_file = min_lines(scopes);
	let places = code.instruction_places();
	let ops = code.local_ops();
	let mut op_at = 0usize;

	let mut offsets: Vec<u16> = vec![];
	let mut choices: Vec<SlotChoice> = vec![];
	let mut row: Vec<SlotChoice> = Vec::with_capacity(duplicate_names.len());
	let mut candidates: Vec<usize> = vec![];
	let mut any_matched = false;

	for &(offset, file_idx, line, executable) in &places {
		let mapped_file = file_idx.and_then(|idx| file_map.get(idx).copied().flatten());
		candidates.clear();
		if let Some(line) = line {
			for (idx, stmt) in scopes.statements.iter().enumerate() {
				if line < stmt.first_line || line > stmt.last_line {
					continue;
				}
				let file_ok = match file_idx {
					Some(_) => mapped_file.is_some_and(|mf| stmt.file.is_none() || stmt.file == Some(mf)),
					None => scopes.files.len() <= 1
				};
				if file_ok {
					candidates.push(idx);
				}
			}
		}

		if executable && !candidates.is_empty() {
			any_matched = true;
		}

		if op_at < ops.len() && ops[op_at].offset < offset {
			return None;
		}
		while op_at < ops.len() && ops[op_at].offset == offset {
			let op = ops[op_at];
			op_at += 1;
			let slot = op.slot as usize;
			if slot >= scopes.declarations.len() || candidates.is_empty() {
				return None;
			}
			let valid = candidates
				.iter()
				.any(|&stmt_idx| is_in_scope(scopes, stmt_idx, slot) || (op.catch_store && is_try_for_catch_decl(scopes, stmt_idx, slot)));
			if !valid {
				return None;
			}
		}

		row.clear();
		if candidates.is_empty() {
			let before_body = match (line, file_idx) {
				(None, _) => true,
				(Some(line), Some(_)) => mapped_file
					.and_then(|mf| min_line_by_file.get(mf as usize).copied().flatten())
					.is_some_and(|min| line < min),
				(Some(line), None) => min_line_by_file.first().copied().flatten().is_some_and(|min| line < min)
			};
			let choice = if before_body { SlotChoice::Hidden } else { SlotChoice::Fallback };
			row.resize(duplicate_names.len(), choice);
		} else {
			for name in &duplicate_names {
				let first = resolve_at_statement(scopes, candidates[0], name);
				let agrees = candidates[1..]
					.iter()
					.all(|&stmt_idx| resolve_at_statement(scopes, stmt_idx, name) == first);
				let choice = if agrees {
					match first {
						Some(slot) => SlotChoice::Slot(slot),
						None => SlotChoice::Hidden
					}
				} else {
					SlotChoice::Fallback
				};
				row.push(choice);
			}
		}

		let same_as_last = !offsets.is_empty() && choices[choices.len() - duplicate_names.len()..] == row[..];
		if !same_as_last {
			offsets.push(offset);
			choices.extend_from_slice(&row);
		}
	}

	if op_at != ops.len() || !any_matched || offsets.is_empty() {
		return None;
	}

	Some(BoundScopes {
		names: duplicate_names.into(),
		offsets: offsets.into(),
		choices: choices.into()
	})
}

fn valid_structure(scopes: &ProcLocalScopes) -> bool {
	let statements = scopes.statements.len() as u32;
	let blocks = scopes.blocks.len() as u32;
	let files = scopes.files.len() as u32;
	scopes.blocks.iter().enumerate().all(|(i, block)| {
		block.parent.is_none_or(|parent| parent < i as u32) && block.first_statement <= block.end_statement && block.end_statement <= statements
	}) && scopes
		.statements
		.iter()
		.all(|stmt| stmt.block < blocks && stmt.file.is_none_or(|file| file < files) && stmt.first_line <= stmt.last_line)
		&& scopes.declarations.iter().all(|decl| decl.block < blocks && decl.statement < statements)
}

fn map_files(code_files: &[String], scope_files: &[String]) -> Option<Vec<Option<u32>>> {
	let mut mapped = Vec::with_capacity(code_files.len());
	for dbg_file in code_files {
		let matched = file_names::matching(dbg_file, scope_files.iter().map(String::as_str)).ok()?;
		if matched.is_empty() {
			mapped.push(None);
			continue;
		}
		let mut index = None;
		for name in matched {
			let at = scope_files.iter().position(|candidate| candidate == name)? as u32;
			if index.is_some_and(|had| had != at) {
				return None;
			}
			index = Some(at);
		}
		mapped.push(index);
	}
	Some(mapped)
}

fn min_lines(scopes: &ProcLocalScopes) -> Vec<Option<u32>> {
	let mut mins = vec![None; scopes.files.len().max(1)];
	for stmt in &scopes.statements {
		let slot = stmt.file.unwrap_or(0) as usize;
		if let Some(entry) = mins.get_mut(slot) {
			*entry = Some(entry.map_or(stmt.first_line, |had: u32| had.min(stmt.first_line)));
		}
	}
	mins
}

fn is_ancestor(blocks: &[LocalBlock], ancestor: u32, mut block: u32) -> bool {
	loop {
		if block == ancestor {
			return true;
		}
		let Some(parent) = blocks.get(block as usize).and_then(|entry| entry.parent) else {
			return false;
		};
		block = parent;
	}
}

fn is_in_scope(scopes: &ProcLocalScopes, stmt_idx: usize, decl_idx: usize) -> bool {
	let decl = &scopes.declarations[decl_idx];
	decl.statement <= stmt_idx as u32 && is_ancestor(&scopes.blocks, decl.block, scopes.statements[stmt_idx].block)
}

fn is_try_for_catch_decl(scopes: &ProcLocalScopes, stmt_idx: usize, decl_idx: usize) -> bool {
	let decl = &scopes.declarations[decl_idx];
	let stmt_block = scopes.statements[stmt_idx].block;
	if stmt_block == decl.block && stmt_idx as u32 + 1 == decl.statement {
		return true;
	}
	let mut block = stmt_block;
	loop {
		let Some(entry) = scopes.blocks.get(block as usize) else {
			return false;
		};
		if entry.parent == Some(decl.block) && entry.end_statement == decl.statement {
			return true;
		}
		let Some(parent) = entry.parent else {
			return false;
		};
		block = parent;
	}
}

fn resolve_at_statement(scopes: &ProcLocalScopes, stmt_idx: usize, name: &str) -> Option<u32> {
	let mut in_block: Option<(u32, u32)> = None;
	let mut preceding: Option<(u32, u32)> = None;
	let stmt = stmt_idx as u32;
	let cur_block = scopes.statements[stmt_idx].block;

	for (slot, decl) in scopes.declarations.iter().enumerate() {
		if decl.name != name || decl.statement > stmt {
			continue;
		}
		let slot = slot as u32;
		if is_ancestor(&scopes.blocks, decl.block, cur_block) {
			if in_block.is_none_or(|(best_stmt, _)| decl.statement >= best_stmt) {
				in_block = Some((decl.statement, slot));
			}
		} else if preceding.is_none_or(|(best_stmt, _)| decl.statement >= best_stmt) {
			preceding = Some((decl.statement, slot));
		}
	}

	in_block.or(preceding).map(|(_, slot)| slot)
}

fn forget_all() {
	*SCOPES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = ScopeStore::default();
}

#[shutdown(world)]
fn world_ended(_: auxtools::Byond) {
	forget_all();
}

#[init(world)]
fn world_loaded(_: auxtools::Byond) -> Result<(), String> {
	forget_all();
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use auxtools::internals::raw_types::procs::ProcId;
	use auxtools_protocol::{LocalBlock, LocalDeclaration, LocalStatement, ProcLocalScopes};
	use dmasm::{reload::ProcKey, Instruction, Label, Node, Opcode, Variable};

	use super::{bind, Binding, ScopeStore, SlotChoice};
	use crate::code_index::Code;

	struct Env(Vec<String>);

	impl dmasm::disassembler::DisassembleEnv for Env {
		fn get_string_data(&mut self, index: u32) -> Option<Vec<u8>> {
			self.0.get(index as usize).map(|s| s.as_bytes().to_vec())
		}

		fn get_variable_name(&mut self, index: u32) -> Option<Vec<u8>> {
			Some(format!("v{}", index).into_bytes())
		}

		fn get_proc_name(&mut self, index: u32) -> Option<String> {
			Some(format!("/proc/p{}", index))
		}

		fn value_to_string_data(&mut self, _tag: u32, _data: u32) -> Option<Vec<u8>> {
			None
		}
	}

	struct AsmEnv(Vec<String>);

	impl dmasm::assembler::AssembleEnv for AsmEnv {
		fn get_string_index(&mut self, data: &[u8]) -> Option<u32> {
			let text = String::from_utf8_lossy(data).into_owned();
			let at = self.0.iter().position(|had| *had == text).unwrap_or_else(|| {
				self.0.push(text);
				self.0.len() - 1
			});
			Some(at as u32)
		}

		fn get_variable_name_index(&mut self, _: &[u8]) -> Option<u32> {
			Some(0)
		}

		fn get_proc_index(&mut self, _: &str) -> Option<u32> {
			Some(0)
		}

		fn get_type(&mut self, _: &str) -> Option<(u8, u32)> {
			Some((0x20, 0))
		}

		fn get_global_index(&mut self, _: &[u8], _: Option<&dmasm::StaticScope>) -> Option<u32> {
			Some(0)
		}

		fn get_resource_index(&mut self, _: &str) -> Option<u32> {
			Some(0)
		}

		fn get_instance(&mut self, _: &str, _: &[u32]) -> Option<u32> {
			Some(0)
		}
	}

	fn assemble_code(nodes: &[Node]) -> Code {
		let mut asm = AsmEnv(vec![]);
		let bytecode = dmasm::assembler::assemble(nodes, &mut asm).unwrap();
		Code::read(&bytecode, &mut Env(asm.0))
	}

	fn ins(instruction: Instruction) -> Node {
		Node::Instruction(instruction, ())
	}

	fn file(name: &str) -> Node {
		ins(Instruction::DbgFile(dmasm::DMString(name.as_bytes().to_vec())))
	}

	fn line(n: u32) -> Node {
		ins(Instruction::DbgLine(n))
	}

	fn set_local(slot: u32, value: i32) -> Vec<Node> {
		vec![ins(Instruction::PushInt(value)), ins(Instruction::SetVar(Variable::Local(slot)))]
	}

	fn use_local(slot: u32) -> Vec<Node> {
		vec![ins(Instruction::GetVar(Variable::Local(slot))), ins(Instruction::Pop)]
	}

	fn noop() -> Vec<Node> {
		vec![ins(Instruction::PushInt(0)), ins(Instruction::Pop)]
	}

	fn proc_key(path: &str) -> ProcKey {
		ProcKey {
			path: path.to_owned(),
			override_id: 0
		}
	}

	fn sibling_scopes(file_name: &str, shift: u32) -> ProcLocalScopes {
		ProcLocalScopes {
			proc: proc_key("/f"),
			files: vec![file_name.to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 1,
					statement: 1,
					line: 10 + shift
				},
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 2,
					statement: 4,
					line: 14 + shift
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 7
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 1,
					end_statement: 3
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 4,
					end_statement: 6
				},
			],
			statements: vec![
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 9 + shift,
					last_line: 9 + shift
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 10 + shift,
					last_line: 10 + shift
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 11 + shift,
					last_line: 11 + shift
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 13 + shift,
					last_line: 13 + shift
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 14 + shift,
					last_line: 14 + shift
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 15 + shift,
					last_line: 15 + shift
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 16 + shift,
					last_line: 16 + shift
				},
			]
		}
	}

	#[test]
	fn uninitialized_decl_pause_after_final_use_and_post_block_compatibility_resolve() {
		let scopes = sibling_scopes("code.dm", 0);
		let mut nodes = vec![file("code.dm"), line(9)];
		nodes.extend(noop());
		nodes.push(line(10));
		nodes.extend(set_local(0, 1));
		nodes.push(line(11));
		nodes.extend(noop());
		nodes.push(line(13));
		nodes.extend(noop());
		nodes.push(line(14));
		nodes.push(line(15));
		nodes.extend(noop());
		nodes.push(line(16));
		nodes.extend(noop());
		nodes.push(ins(Instruction::End));

		let code = assemble_code(&nodes);
		let locals = vec!["twin".to_owned(), "twin".to_owned()];
		let bound = bind(&scopes, &locals, &code).expect("binding should validate");

		assert_eq!(bound.choice("twin", code.offset_of(9, None).unwrap()), Some(SlotChoice::Hidden));
		assert_eq!(bound.choice("twin", code.offset_of(10, None).unwrap()), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("twin", code.offset_of(11, None).unwrap()), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("twin", code.offset_of(15, None).unwrap()), Some(SlotChoice::Slot(1)));
		assert_eq!(bound.choice("twin", code.offset_of(16, None).unwrap()), Some(SlotChoice::Slot(1)));
	}

	#[test]
	fn same_line_declarations_fall_back_only_when_conflicting() {
		let scopes = ProcLocalScopes {
			proc: proc_key("/same_line"),
			files: vec!["code.dm".to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "x".to_owned(),
					block: 1,
					statement: 0,
					line: 10
				},
				LocalDeclaration {
					name: "x".to_owned(),
					block: 2,
					statement: 2,
					line: 10
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 5
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 0,
					end_statement: 2
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 2,
					end_statement: 4
				},
			],
			statements: vec![
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 11,
					last_line: 11
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 12,
					last_line: 12
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 13,
					last_line: 13
				},
			]
		};
		let mut nodes = vec![file("code.dm"), line(10)];
		nodes.extend(set_local(0, 1));
		nodes.push(line(11));
		nodes.extend(use_local(0));
		nodes.push(line(10));
		nodes.extend(set_local(1, 2));
		nodes.push(line(12));
		nodes.extend(use_local(1));
		nodes.push(line(13));
		nodes.extend(noop());
		nodes.push(ins(Instruction::End));

		let code = assemble_code(&nodes);
		let locals = vec!["x".to_owned(), "x".to_owned()];
		let bound = bind(&scopes, &locals, &code).expect("same-line binding should validate");
		assert_eq!(bound.choice("x", code.offset_of(10, None).unwrap()), Some(SlotChoice::Fallback));
		assert_eq!(bound.choice("x", code.offset_of(11, None).unwrap()), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("x", code.offset_of(12, None).unwrap()), Some(SlotChoice::Slot(1)));
		assert_eq!(bound.choice("x", code.offset_of(13, None).unwrap()), Some(SlotChoice::Slot(1)));
	}

	#[test]
	fn missing_lines_ambiguous_paths_mismatched_slots_and_stale_lines_return_none() {
		let scopes = sibling_scopes("code.dm", 0);
		let locals = vec!["twin".to_owned(), "twin".to_owned()];

		let mut no_lines = vec![file("code.dm")];
		no_lines.extend(set_local(0, 1));
		no_lines.extend(set_local(1, 2));
		no_lines.push(ins(Instruction::End));
		assert!(bind(&scopes, &locals, &assemble_code(&no_lines)).is_none());

		let mut valid_nodes = vec![file("code.dm"), line(10)];
		valid_nodes.extend(set_local(0, 1));
		valid_nodes.push(line(14));
		valid_nodes.extend(set_local(1, 2));
		valid_nodes.push(ins(Instruction::End));
		let valid_code = assemble_code(&valid_nodes);

		let wrong_slots = vec!["other".to_owned(), "twin".to_owned()];
		assert!(bind(&scopes, &wrong_slots, &valid_code).is_none());
		assert!(bind(&scopes, &["twin".to_owned()], &valid_code).is_none());

		let shifted_scopes = sibling_scopes("code.dm", 5);
		assert!(bind(&shifted_scopes, &locals, &valid_code).is_none());

		let mut ambiguous = sibling_scopes("a/map.dm", 0);
		ambiguous.files.push("b/map.dm".to_owned());
		let mut map_nodes = vec![file("map.dm"), line(10)];
		map_nodes.extend(set_local(0, 1));
		map_nodes.push(line(14));
		map_nodes.extend(set_local(1, 2));
		map_nodes.push(ins(Instruction::End));
		assert!(bind(&ambiguous, &locals, &assemble_code(&map_nodes)).is_none());
	}

	#[test]
	fn catch_store_validates_under_try_line_while_try_keeps_its_own_local() {
		let scopes = ProcLocalScopes {
			proc: proc_key("/catching"),
			files: vec!["code.dm".to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "e".to_owned(),
					block: 1,
					statement: 1,
					line: 11
				},
				LocalDeclaration {
					name: "e".to_owned(),
					block: 0,
					statement: 3,
					line: 13
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 6
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 1,
					end_statement: 3
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 4,
					end_statement: 5
				},
			],
			statements: vec![
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 11,
					last_line: 11
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 12,
					last_line: 12
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 13,
					last_line: 13
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 14,
					last_line: 14
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 15,
					last_line: 15
				},
			]
		};
		let mut nodes = vec![
			file("code.dm"),
			line(10),
			ins(Instruction::Try(Label::Named("catch".to_owned()))),
			line(11),
		];
		nodes.extend(set_local(0, 1));
		nodes.push(line(12));
		nodes.extend(use_local(0));
		nodes.push(ins(Instruction::Catch(Label::Named("end".to_owned()))));
		nodes.push(Node::Label(Label::Named("catch".to_owned())));
		nodes.push(ins(Instruction::SetVar(Variable::Local(1))));
		nodes.push(line(14));
		nodes.extend(use_local(1));
		nodes.push(Node::Label(Label::Named("end".to_owned())));
		nodes.push(line(15));
		nodes.extend(noop());
		nodes.push(ins(Instruction::End));

		let code = assemble_code(&nodes);
		let locals = vec!["e".to_owned(), "e".to_owned()];
		let bound = bind(&scopes, &locals, &code).expect("catch store should validate");
		assert_eq!(bound.choice("e", code.offset_of(11, None).unwrap()), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("e", code.offset_of(12, None).unwrap()), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("e", code.offset_of(14, None).unwrap()), Some(SlotChoice::Slot(1)));
		assert_eq!(bound.choice("e", code.offset_of(15, None).unwrap()), Some(SlotChoice::Slot(1)));
	}

	#[test]
	fn sleeping_frame_steps_back_into_sleep_block_when_offset_points_past_sleep() {
		let scopes = sibling_scopes("code.dm", 0);
		let mut nodes = vec![file("code.dm"), line(10)];
		nodes.extend(set_local(0, 1));
		nodes.push(line(11));
		nodes.push(ins(Instruction::PushInt(1)));
		nodes.push(ins(Instruction::Sleep));
		nodes.push(line(14));
		nodes.extend(set_local(1, 2));
		nodes.push(ins(Instruction::End));

		let mut asm = AsmEnv(vec![]);
		let bytecode = dmasm::assembler::assemble(&nodes, &mut asm).unwrap();
		let sleep_offset = bytecode.iter().position(|&word| word == Opcode::Sleep.word()).unwrap() as u32;
		let after_sleep = sleep_offset + 1;
		let code = Code::read(&bytecode, &mut Env(asm.0));
		let locals = vec!["twin".to_owned(), "twin".to_owned()];
		let bound = bind(&scopes, &locals, &code).expect("sleep binding should validate");

		assert_eq!(bound.choice("twin", after_sleep.saturating_sub(1)), Some(SlotChoice::Slot(0)));
		assert_eq!(bound.choice("twin", after_sleep), Some(SlotChoice::Slot(1)));
	}

	#[test]
	fn store_preserves_old_versions_shared_bytecode_and_line_only_rebinds() {
		let mut store = ScopeStore::default();
		let proc_a = ProcId::new(1);
		let proc_b = ProcId::new(2);
		let ptr_shared = 0x1000usize;
		let ptr_copied = 0x2000usize;
		let ptr_reloaded = 0x3000usize;

		let v1_a = Arc::new(sibling_scopes("code.dm", 0));
		let v1_b = Arc::new(sibling_scopes("code.dm", 0));
		let v2_a = Arc::new(sibling_scopes("code.dm", 10));
		let locals = vec!["twin".to_owned(), "twin".to_owned()];

		store.current.insert(proc_a, v1_a.clone());
		store.current.insert(proc_b, v1_b.clone());
		store.by_version.insert((proc_a, ptr_shared), Binding::Pending {
			scopes: v1_a.clone(),
			locals: locals.clone()
		});
		store.by_version.insert((proc_b, ptr_shared), Binding::Pending {
			scopes: v1_b.clone(),
			locals: locals.clone()
		});

		assert!(store.by_version.contains_key(&(proc_a, ptr_shared)));
		assert!(store.by_version.contains_key(&(proc_b, ptr_shared)));
		assert_eq!(store.current.get(&proc_b), Some(&v1_b));
		store.by_version.insert((proc_b, ptr_copied), Binding::Pending {
			scopes: store.current[&proc_b].clone(),
			locals: locals.clone()
		});

		store.current.insert(proc_a, v2_a.clone());
		store.by_version.insert((proc_a, ptr_reloaded), Binding::Pending {
			scopes: v2_a.clone(),
			locals
		});

		assert!(matches!(
			store.by_version.get(&(proc_a, ptr_shared)),
			Some(Binding::Pending { scopes, .. }) if *scopes == v1_a
		));
		assert!(matches!(
			store.by_version.get(&(proc_a, ptr_reloaded)),
			Some(Binding::Pending { scopes, .. }) if *scopes == v2_a
		));
		assert!(matches!(
			store.by_version.get(&(proc_b, ptr_copied)),
			Some(Binding::Pending { scopes, .. }) if *scopes == v1_b
		));

		store = ScopeStore::default();
		assert!(store.by_version.is_empty());
		assert!(store.current.is_empty());
	}

	#[test]
	fn removing_proc_from_snapshot_preserves_live_version_binding_until_shutdown() {
		let mut store = ScopeStore::default();
		let removed_proc = ProcId::new(10);
		let kept_proc = ProcId::new(11);
		let removed_ptr = 0x4000usize;
		let kept_ptr = 0x5000usize;
		let removed_scopes = Arc::new(sibling_scopes("code.dm", 0));
		let kept_scopes = Arc::new(sibling_scopes("code.dm", 20));
		let locals = vec!["twin".to_owned(), "twin".to_owned()];

		store.record_resolved(vec![
			(removed_proc, removed_ptr, locals.clone(), removed_scopes.clone()),
			(kept_proc, kept_ptr, locals.clone(), kept_scopes.clone()),
		]);

		store.record_resolved(vec![(kept_proc, kept_ptr, locals, kept_scopes.clone())]);

		assert!(!store.current.contains_key(&removed_proc));
		assert_eq!(store.current.get(&kept_proc), Some(&kept_scopes));
		assert!(matches!(
			store.by_version.get(&(removed_proc, removed_ptr)),
			Some(Binding::Pending { scopes, .. }) if *scopes == removed_scopes
		));

		store = ScopeStore::default();
		assert!(store.by_version.is_empty());
	}

	#[test]
	fn multiline_condition_closing_paren_marker_binds_cleanly() {
		let scopes = ProcLocalScopes {
			proc: ProcKey {
				path: "/multiline".to_owned(),
				override_id: 0
			},
			files: vec!["code.dm".to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 1,
					statement: 0,
					line: 10
				},
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 3,
					statement: 3,
					line: 20
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 4
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 0,
					end_statement: 3
				},
				LocalBlock {
					parent: Some(1),
					first_statement: 2,
					end_statement: 3
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 3,
					end_statement: 4
				},
			],
			statements: vec![
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 11,
					last_line: 14
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 15,
					last_line: 15
				},
				LocalStatement {
					block: 3,
					file: Some(0),
					first_line: 20,
					last_line: 20
				},
			]
		};

		let mut nodes = vec![file("code.dm"), line(10)];
		nodes.extend(set_local(0, 1));
		nodes.push(line(11));
		nodes.push(line(14));
		nodes.push(ins(Instruction::GetVar(Variable::Local(0))));
		nodes.push(ins(Instruction::Pop));
		nodes.push(line(15));
		nodes.push(ins(Instruction::PushInt(0)));
		nodes.push(ins(Instruction::Pop));
		nodes.push(line(20));
		nodes.extend(set_local(1, 2));
		nodes.push(ins(Instruction::End));

		let mut asm = AsmEnv(vec![]);
		let bytecode = dmasm::assembler::assemble(&nodes, &mut asm).unwrap();
		let code = Code::read(&bytecode, &mut Env(asm.0));
		let locals = vec!["twin".to_owned(), "twin".to_owned()];
		let bound = bind(&scopes, &locals, &code).expect("closing-paren condition line should bind");
		let at_closing_paren = code.offset_of(14, None).unwrap();
		assert_eq!(bound.choice("twin", at_closing_paren), Some(SlotChoice::Slot(0)));
	}

	#[test]
	fn partial_disassembly_rejects_binding_instead_of_extending_prefix() {
		let scopes = sibling_scopes("code.dm", 0);
		let mut nodes = vec![file("code.dm"), line(10)];
		nodes.extend(set_local(0, 1));
		nodes.push(line(11));
		let mut asm = AsmEnv(vec![]);
		let mut bytecode = dmasm::assembler::assemble(&nodes, &mut asm).unwrap();
		bytecode.push(0xDEAD_BEEF);
		bytecode.push(0x0000_0000);

		let code = Code::read(&bytecode, &mut Env(asm.0));
		assert!(!code.is_complete());
		let locals = vec!["twin".to_owned(), "twin".to_owned()];
		assert!(bind(&scopes, &locals, &code).is_none());
	}

	#[test]
	fn unreadable_old_frame_declines_to_bind_without_consulting_current_code() {
		let scopes = sibling_scopes("code.dm", 0);
		let mut nodes = vec![file("code.dm"), line(10)];
		nodes.extend(set_local(0, 1));
		nodes.push(line(14));
		nodes.extend(set_local(1, 2));
		nodes.push(ins(Instruction::End));
		let current_code = Arc::new(assemble_code(&nodes));
		let old_code = Arc::new(assemble_code(&nodes));
		let locals = vec!["twin".to_owned(), "twin".to_owned()];
		assert!(bind(&scopes, &locals, &current_code).is_some());

		let current_ptr = 0x1000usize as *const u32;
		let old_ptr = 0x2000usize as *const u32;

		let selected_current = crate::code_index::select_running_code(
			current_ptr,
			current_ptr,
			|| current_code.clone(),
			|| panic!("current pointer must not read old code")
		)
		.expect("current pointer should select current code");
		assert!(bind(&scopes, &locals, &selected_current).is_some());

		let selected_old = crate::code_index::select_running_code(
			old_ptr,
			current_ptr,
			|| panic!("old pointer must not read current code"),
			|| Some(old_code.clone())
		)
		.expect("readable old pointer should select old code");
		assert!(bind(&scopes, &locals, &selected_old).is_some());

		let unreadable_old = crate::code_index::select_running_code(
			old_ptr,
			current_ptr,
			|| panic!("unreadable old pointer must not fall back to current code"),
			|| None::<Arc<Code>>
		);
		assert!(unreadable_old.is_none());
	}
}

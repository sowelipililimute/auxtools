use std::{
	collections::{btree_map::Entry, BTreeMap, BTreeSet, HashMap, HashSet},
	ops::ControlFlow,
	rc::Rc,
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc, Mutex
	}
};

use auxtools::{
	internals::{
		debug,
		procs::{strip_path, ProcInternals},
		raw_types,
		runtime_tables::{self, type_fields, ProcEntryWords, NONE}
	},
	shutdown, Proc, StringRef
};
use auxtools_protocol::{BuiltStatics, HotReloadRequest, LocalReads, ParsedRead, ReadOf, Reloaded, ShadowingProc, SourceGlobals};
use dmasm::{
	encodings::{var_flags, ChoiceSource},
	reload::{
		BuiltinInherited, ConstValue, InList, InitProc, NewProc, NewType, NewVar, Plan, ProcKey, ProcReload, ProcSettings, Redeclared, RemovedProc,
		RemovedVar, Reparented, VarDefault
	},
	Instruction, Node, Opcode, StaticScope
};

use crate::{
	assemble_env::{variable_name_index, AssembleEnv, CodeStrings},
	instruction_hooking::{hook_instruction, hooked_offsets, original_code, unhook_instruction}
};

#[path = "reload_inherit.rs"]
mod inherit;
#[path = "reload_reparent.rs"]
mod reparent;
#[path = "reload_statics.rs"]
mod statics;

#[derive(Default)]
pub struct Prepared {
	new_vars: Vec<PreparedNewVar>,
	new_globals: Vec<(String, u32, u32)>,
	removed_procs: Vec<PreparedRemoval>,
	new_procs: Vec<PreparedNewProc>,
	init_procs: Vec<PreparedInitProc>,
	code: Vec<PreparedCode>,
	entry_words: Vec<(u32, SettingWord)>,
	renames: Vec<Rename>,
	appearances: BTreeSet<u32>,
	builtin_writes: Vec<(u32, Vec<BuiltinWrite>)>,
	type_fields: Vec<(u32, usize, u32)>,
	run_once: Vec<(u32, String, Vec<u32>)>,
	global_values: Vec<(u32, (u32, u32), Option<StringRef>)>,
	global_init_now: Option<Vec<u32>>,
	global_init_at_start: Option<raw_types::procs::ProcId>,
	in_lists: Vec<(u32, ProcEntryWords)>,
	instances: Vec<(u32, runtime_tables::Instance, ProcEntryWords, StringRef)>,
	builtin_inherits: Vec<(u32, String)>,
	reparent: reparent::PreparedReparents,
	new_types: Vec<String>,
	table_strings: Vec<StringRef>,
	statics: Option<statics::ProcStatics>,
	code_strings: CodeStrings,
	source_globals: Option<SourceGlobals>
}

struct PreparedNewVar {
	id: u32,
	name: StringRef,
	value: (u32, u32),
	text: Option<StringRef>
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StaticKey {
	scope: StaticScope,
	name: Vec<u8>
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ProcStaticKey {
	proc_id: u32,
	name: Vec<u8>,
	nth: u32
}

type StaticSlots = HashMap<StaticKey, u32>;
type NewStatics = HashMap<ProcStaticKey, Option<u32>>;

struct PendingInitializer {
	slot: u32,
	name: String,
	init: ProcReload,
	owner_slots: StaticSlots
}

struct AddedVars {
	first: u32,
	vars: Vec<PreparedNewVar>,
	param_names: HashMap<String, u32>,
	run_once: Vec<PendingInitializer>,
	in_lists_before: u32,
	in_lists: Vec<(u32, ProcEntryWords)>,
	instances: StagedInstances,
	statics: StaticSlots,
	owned_statics: NewStatics,
	new_proc_ids: HashMap<ProcKey, u32>,
	const_values: Vec<(u32, (u32, u32), Option<StringRef>)>,
	code_strings: CodeStrings
}

#[derive(Default)]
struct StagedInstances {
	existing: Option<Vec<runtime_tables::Instance>>,
	new: Vec<(runtime_tables::Instance, ProcEntryWords, Vec<u32>, StringRef)>
}

impl StagedInstances {
	fn find_or_add(&mut self, path: &str, (tag, data): (u8, u32), init: &[u32]) -> Result<u32, String> {
		let existing = match &mut self.existing {
			Some(existing) => existing,
			none => none.insert(unsafe { runtime_tables::instances() }?)
		};
		let runs_init = |proc: u32| {
			unsafe { runtime_tables::proc_entry(raw_types::procs::ProcId::new(proc)) }
				.and_then(|entry| unsafe { runtime_tables::misc_words(entry.0[ProcEntryWords::BYTECODE]) })
				.is_some_and(|code| code == init)
		};
		if let Some(id) = existing
			.iter()
			.position(|i| i.tag == tag && i.data == data && i.init != NONE && runs_init(i.init))
		{
			return Ok(id as u32);
		}
		let count = existing.len() as u32;
		if let Some(id) = self.new.iter().position(|(i, _, code, _)| i.tag == tag && i.data == data && code == init) {
			return Ok(count + id as u32);
		}

		let path = new_string(&format!("{}/proc/(map_init)", path))?;
		let empty = empty_table()?;
		let entry = NewEntry {
			path: path.id().index(),
			basename: NONE,
			bytecode: unsafe { runtime_tables::intern_misc(init) }?,
			locals: empty,
			parameters: empty
		}
		.words();
		self.new
			.push((runtime_tables::Instance { tag, data, init: NONE }, entry, init.to_vec(), path));
		Ok(count + self.new.len() as u32 - 1)
	}
}

impl AddedVars {
	const fn next_id(&self) -> u32 {
		self.first + self.vars.len() as u32
	}

	fn param_name(&mut self, name: &str) -> Result<u32, String> {
		if let Some(id) = variable_ids(name.as_bytes()).first().or_else(|| self.param_names.get(name)).copied() {
			return Ok(id);
		}
		let id = self.add(new_string(name)?, ((0, 0), None));
		self.param_names.insert(name.to_owned(), id);
		Ok(id)
	}

	fn add(&mut self, name: StringRef, (value, text): ((u32, u32), Option<StringRef>)) -> u32 {
		let id = self.next_id();
		self.vars.push(PreparedNewVar { id, name, value, text });
		id
	}
}

#[derive(Default)]
struct StagedProcs {
	maps: HashMap<(u32, u32), Vec<u32>>,
	next_override: HashMap<u32, u32>,
	entries: HashMap<u32, ProcEntryWords>,
	own: HashMap<(u32, usize), Vec<u32>>,
	listed_after: HashMap<u32, u32>,
	removed: HashSet<u32>,
	world: HashMap<String, Vec<u32>>,
	strings: Vec<StringRef>
}

impl StagedProcs {
	fn named_procs(&self, type_id: u32, key: u32) -> Result<Vec<u32>, String> {
		match self.maps.get(&(type_id, key)) {
			Some(procs) => Ok(procs.clone()),
			None => unsafe { runtime_tables::named_procs(type_id, key) }
		}
	}

	fn entry(&self, proc: u32) -> Option<ProcEntryWords> {
		if let Some(entry) = self.entries.get(&proc) {
			return Some(*entry);
		}
		let mut entry = unsafe { runtime_tables::proc_entry(raw_types::procs::ProcId::new(proc)) }?;
		if let Some(&next) = self.next_override.get(&proc) {
			entry.0[ProcEntryWords::NEXT_OVERRIDE] = next;
		}
		Some(entry)
	}

	fn world_definitions(&mut self, path: &str) -> &mut Vec<u32> {
		self.world
			.entry(path.to_owned())
			.or_insert_with(|| crate::byond().proc_overrides(path).iter().map(|p| p.id().index()).collect())
	}

	fn own(&self, type_id: u32, field: usize) -> Result<Vec<u32>, String> {
		let mut procs = unsafe { runtime_tables::misc_words(runtime_tables::type_field(type_id, field)?) }.unwrap_or_default();
		procs.retain(|proc| !self.removed.contains(proc));
		for &proc in self.own.get(&(type_id, field)).into_iter().flatten() {
			match self.listed_after.get(&proc).and_then(|after| procs.iter().position(|p| p == after)) {
				Some(at) if !procs.contains(&proc) => procs.insert(at + 1, proc),
				_ => add_to_list(&mut procs, field, proc)
			}
		}
		Ok(procs)
	}
}

#[derive(Default)]
struct Pending {
	procs: Vec<PendingProc>,
	removed: HashSet<(String, u32)>,
	globals: StaticSlots
}

struct PendingProc {
	path: String,
	override_id: u32,
	id: u32
}

enum Named {
	Unchanged,
	Proc(u32),
	Removed
}

impl Pending {
	fn proc_named(&self, path: &str) -> Named {
		let stripped = strip_path(path);
		let mut added: Vec<&PendingProc> = self.procs.iter().filter(|new| strip_path(&new.path) == stripped).collect();
		if added.is_empty() && !self.removed.iter().any(|(removed, _)| *removed == stripped) {
			return Named::Unchanged;
		}
		added.sort_by_key(|new| new.override_id);
		let mut order: Vec<(String, u32)> = crate::byond()
			.proc_overrides(path)
			.iter()
			.enumerate()
			.filter(|(at, _)| !self.removed.contains(&(stripped.clone(), *at as u32)))
			.map(|(_, proc)| (crate::assemble_env::entry_path(proc), proc.id().index()))
			.collect();
		for new in added {
			let at = (new.override_id as usize).min(order.len());
			order.insert(at, (new.path.clone(), new.id));
		}
		match order.into_iter().find(|(own, _)| own == path) {
			Some((_, id)) => Named::Proc(id),
			None => Named::Removed
		}
	}
}

fn removed_proc(path: &str) -> String {
	format!(
		"references {}, which this reload removes. Keep its definition or update the reference",
		path
	)
}

fn removed_path_type(path: &str) -> Option<(u8, u32)> {
	AssembleEnv::type_value(path).filter(|(tag, _)| *tag != raw_types::values::ValueTag::ProcRef.0)
}

fn new_proc_path(new: &NewProc) -> String {
	match (new.type_path.as_str(), new.declared, new.verb) {
		("", true, _) => format!("/proc/{}", new.name),
		(ty, true, false) => format!("{}/proc/{}", ty, new.name),
		(ty, true, true) => format!("{}/verb/{}", ty, new.name),
		(ty, false, _) => format!("{}/{}", ty, new.name)
	}
}

#[derive(Default)]
struct TypeVars {
	tables: BTreeMap<u32, Vec<u32>>,
	declared: BTreeMap<u32, Vec<u32>>,
	new_names: HashMap<u32, u32>,
	parents: Option<Vec<u32>>
}

impl TypeVars {
	fn words(tables: &mut BTreeMap<u32, Vec<u32>>, type_id: u32, field: usize) -> Result<&mut Vec<u32>, String> {
		Ok(match tables.entry(type_id) {
			Entry::Occupied(entry) => entry.into_mut(),
			Entry::Vacant(entry) => {
				let id = unsafe { runtime_tables::type_field(type_id, field) }?;
				entry.insert(unsafe { runtime_tables::misc_words(id) }.ok_or_else(|| format!("could not read variables of type {}", type_id))?)
			}
		})
	}

	fn table(&mut self, type_id: u32) -> Result<&mut Vec<u32>, String> {
		Self::words(&mut self.tables, type_id, type_fields::VAR_TABLE)
	}

	fn declared(&mut self, type_id: u32) -> Result<&mut Vec<u32>, String> {
		Self::words(&mut self.declared, type_id, type_fields::DECLARED_VARS)
	}

	fn name_of(&self, var_id: u32) -> u32 {
		self.new_names
			.get(&var_id)
			.copied()
			.or_else(|| unsafe { runtime_tables::variable_name(var_id) })
			.unwrap_or(u32::MAX)
	}

	fn subtree(&mut self, type_id: u32) -> Result<Vec<u32>, String> {
		if self.parents.is_none() {
			let count = unsafe { runtime_tables::type_count() }?;
			self.parents = Some((0..count).map(|t| reparent::parent_of(t).unwrap_or(NONE)).collect());
		}
		let parents = self.parents.as_ref().unwrap();
		Ok((0..parents.len() as u32)
			.filter(|&t| {
				let mut at = t;
				for _ in 0..parents.len() {
					if at == type_id {
						return true;
					}
					match parents.get(at as usize) {
						Some(&parent) if parent != NONE => at = parent,
						_ => return false
					}
				}
				false
			})
			.collect())
	}

	fn intern(self) -> Result<Vec<(u32, usize, u32)>, String> {
		let mut out = vec![];
		for (field, tables) in [(type_fields::VAR_TABLE, self.tables), (type_fields::DECLARED_VARS, self.declared)] {
			for (type_id, words) in tables {
				let id = if words.is_empty() {
					NONE
				} else {
					unsafe { runtime_tables::intern_misc(&words) }?
				};
				out.push((type_id, field, id));
			}
		}
		Ok(out)
	}
}

struct PreparedCode {
	proc: Proc,
	name: String,
	bytecode: Vec<u32>,
	bytecode_id: u32,
	locals: Option<LocalsTable>,
	params_id: Option<u32>,
	settings: Vec<SettingWord>,
	rename: Option<Rename>,
	local_names: Option<Vec<String>>,
	lines: Option<Vec<(u32, u32)>>
}

enum LocalsTable {
	Made(u32),
	Shared(u32)
}

struct PreparedInitProc {
	type_id: u32,
	proc: Option<InitProcEntry>
}

struct InitProcEntry {
	entry: ProcEntryWords,
	path: StringRef,
	local_names: Vec<String>
}

struct PreparedNewProc {
	entry: ProcEntryWords,
	path: StringRef,
	basename: StringRef,
	settings: Vec<SettingWord>,
	id: u32,
	place: ProcKey,
	local_names: Vec<String>,
	on_type: Option<NewProcOnType>,
	on_world: Option<WorldEdit>
}

struct PreparedRemoval {
	id: u32,
	type_id: u32,
	field: usize,
	map_entries: Vec<(u32, u32, Vec<u32>)>,
	relinked: Vec<u32>,
	next: u32,
	on_world: Option<WorldEdit>
}

struct NewProcOnType {
	type_id: u32,
	field: usize,
	map_entries: Vec<(u32, u32, Vec<u32>)>,
	relinked: Vec<u32>,
	paths: Vec<(u32, StringRef)>,
	after: Option<u32>
}

#[derive(Clone)]
enum WorldEdit {
	Add {
		id: u32,
		keys: Vec<u32>,
		below: u32,
		above: Option<u32>
	},
	Remove {
		id: u32,
		keys: Vec<u32>
	}
}

pub trait Claimant: Ord {
	fn on_entry(&self) -> bool;
}

impl Claimant for () {
	fn on_entry(&self) -> bool {
		false
	}
}

fn describe(proc: &ProcKey) -> String {
	proc.to_string()
}

fn find(proc: &ProcKey) -> Result<Proc, String> {
	crate::byond()
		.proc_override(&proc.path, proc.override_id)
		.ok_or_else(|| format!("{}: proc not found in the running world", describe(proc)))
}

pub fn prepare(
	request: &HotReloadRequest,
	reset_types: &[u32],
	early: bool,
	warnings: &mut Vec<String>,
	skipped: &mut Vec<String>
) -> Result<Prepared, Vec<String>> {
	let HotReloadRequest {
		plan,
		resources: _,
		resource_dirs: _,
		global_init,
		shadowing_procs,
		local_reads,
		source_globals
	} = request;
	let Plan {
		new_types,
		reloads,
		settings,
		new_procs,
		removed_procs,
		new_vars,
		redeclared,
		var_defaults,
		builtin_defaults,
		builtin_inherited,
		init_procs,
		reparented,
		line_moves,
		removed_vars
	} = plan;
	runtime_tables::available().map_err(|e| vec![format!("hot reload is not supported on this BYOND build: {}", e)])?;

	for var in removed_vars {
		warnings.push(if world_lacks(var) {
			format!(
				"{}: variable {} was removed from source and is not in the running world",
				var.type_path, var.var
			)
		} else {
			format!(
				"{}: variable {} was removed from source, but the running world keeps it until a rebuild",
				var.type_path, var.var
			)
		});
	}

	let mut prepared = Prepared {
		new_types: new_types.iter().map(|new| new.path.clone()).collect(),
		appearances: reset_types.iter().copied().collect(),
		source_globals: (!early).then(|| source_globals.clone()),
		..Default::default()
	};
	let mut errors = vec![];
	let mut world_globals = WorldGlobals::with_shadowing(shadowing_procs.clone());
	for reads in local_reads {
		if let Ok(proc) = find(&reads.proc) {
			world_globals.local_reads.entry(proc.id().index()).or_default().push(reads.clone());
		}
	}

	let mut pending = Pending::default();
	let first_id = unsafe { runtime_tables::proc_count() };
	let ids: Vec<u32> = (first_id..).take(new_procs.len()).collect();
	pending.procs = new_procs
		.iter()
		.zip(&ids)
		.map(|(new, &id)| PendingProc {
			path: new_proc_path(new),
			override_id: new.code.proc.override_id,
			id
		})
		.collect();
	pending.removed = removed_procs
		.iter()
		.map(|removed| (strip_path(&removed.proc.path), removed.proc.override_id))
		.collect();
	let mut type_vars = TypeVars::default();
	let mut staged = StagedProcs::default();
	let _staged_parents = reparent::prepare(reparented, &mut type_vars, &mut staged, &mut prepared, &mut errors);

	let mut added = AddedVars {
		first: unsafe { runtime_tables::variable_count() },
		vars: vec![],
		param_names: HashMap::new(),
		run_once: vec![],
		in_lists_before: unsafe { runtime_tables::in_list_count() }.unwrap_or(0),
		in_lists: vec![],
		instances: StagedInstances::default(),
		statics: HashMap::new(),
		owned_statics: HashMap::new(),
		new_proc_ids: HashMap::new(),
		const_values: vec![],
		code_strings: CodeStrings::default()
	};
	for new in new_vars {
		if let Err(e) = prepare_new_var(new, &mut added, &mut type_vars, &mut pending, warnings) {
			errors.push(e);
		}
	}
	for var in redeclared {
		if let Err(e) = prepare_redeclared(
			var,
			&mut added,
			&mut type_vars,
			&mut world_globals,
			&mut pending,
			&mut prepared.global_values
		) {
			errors.push(e);
		}
	}

	for removed in removed_procs {
		if crate::byond().proc_overrides(removed.proc.path.as_str()).is_empty() {
			warnings.push(format!(
				"{}: not found in the running world, so there is nothing to remove",
				removed.proc.path
			));
			if !skipped.contains(&removed.proc.path) {
				skipped.push(removed.proc.path.clone());
			}
			continue;
		}
		if let Ok(proc) = find(&removed.proc) {
			if !world_globals.statics.initialized {
				let own = world_globals.globals_of(&proc).locals;
				world_globals.statics.owned_ids.extend(own.values().flat_map(|own| own.values().copied()));
			}
			world_globals.statics.retire_proc(proc.id().index());
		}
		match prepare_removal(removed, &mut staged) {
			Ok(p) => {
				if removed.verb {
					prepared.appearances.extend(type_vars.subtree(p.type_id).unwrap_or_default());
				}
				prepared.removed_procs.push(p);
			}
			Err(e) => errors.push(e)
		}
	}

	for (new, &id) in new_procs.iter().zip(&ids) {
		added.new_proc_ids.insert(new.code.proc.clone(), id);
		match prepare_new_proc(new, id, &pending, &mut world_globals, &mut added, &mut staged) {
			Ok(p) => {
				if let Some(on_type) = p.on_type.as_ref().filter(|_| new.verb) {
					prepared.appearances.extend(type_vars.subtree(on_type.type_id).unwrap_or_default());
				}
				prepared.new_procs.push(p);
			}
			Err(e) => errors.push(e)
		}
	}

	for init in init_procs {
		match prepare_init_proc(init, &pending, &mut world_globals, &mut added) {
			Ok(p) => prepared.init_procs.push(p),
			Err(e) => errors.push(e)
		}
	}

	for reload in reloads {
		match prepare_code(reload, &pending, &mut world_globals, &mut added, warnings) {
			Ok(p) => prepared.code.push(p),
			Err(e) => errors.push(e)
		}
	}

	let mut restarted = false;
	if let Some(init) = global_init {
		match prepare_global_init(init, &pending, &mut world_globals, &mut added, warnings) {
			Ok(Some(StartingInit::Proc { code, at_start })) => {
				prepared.global_init_at_start = at_start.then_some(code.proc.id());
				prepared.code.push(code);
				restarted = true;
			}
			Ok(Some(StartingInit::Now(bytecode))) => {
				prepared.global_init_now = Some(bytecode);
				restarted = true;
			}
			Ok(None) => {}
			Err(e) => warnings.push(format!("{}: reboot will use the build's global and static initializers", e))
		}
	}
	if restarted {
		added.run_once.clear();
	}

	for change in settings {
		let proc_ref = &change.proc;
		let words = find(proc_ref).and_then(|proc| {
			let entry =
				unsafe { runtime_tables::proc_entry(proc.id()) }.ok_or_else(|| format!("{}: could not read proc table entry", describe(proc_ref)))?;
			let words = settings_words(&entry, &change.settings, &proc_ref.path)?;
			prepared.renames.extend(renamed(&proc, &entry, &words));
			Ok(words.into_iter().map(move |setting| (proc.id().index(), setting)))
		});
		match words {
			Ok(words) => prepared.entry_words.extend(words),
			Err(e) => errors.push(e)
		}
	}

	for moved in line_moves {
		let proc = match find(&moved.proc) {
			Ok(proc) => proc,
			Err(e) => {
				errors.push(e);
				continue;
			}
		};

		if let Some(bytecode) = remap_lines(&original_code(&proc), &moved.lines) {
			match unsafe { runtime_tables::intern_misc(&bytecode) } {
				Ok(bytecode_id) if bytecode.len() >= u16::MAX as usize && moved_names_need_copy(&proc, bytecode_id) => errors.push(format!(
					"{}: cannot update a {}-word proc whose local or parameter names differ. Rebuild to apply the change",
					describe(&moved.proc),
					bytecode.len()
				)),
				Ok(bytecode_id) => prepared.code.push(PreparedCode {
					proc,
					name: describe(&moved.proc),
					bytecode,
					bytecode_id,
					locals: None,
					params_id: None,
					settings: vec![],
					rename: None,
					local_names: None,
					lines: Some(moved.lines.clone())
				}),
				Err(e) => errors.push(format!("{}: {}", describe(&moved.proc), e))
			}
		}
	}

	for default in var_defaults {
		if let Err(e) = prepare_var_default(default, &pending, &mut type_vars, &mut added, &mut prepared.table_strings) {
			errors.push(e);
		}
	}
	for default in builtin_defaults {
		let writes = builtin_writes(&default.var, &default.value).map_err(|e| format!("{}: {}", default.var, e));
		match writes {
			Ok(writes) => {
				for path in &default.types {
					match find_type(path) {
						Ok(type_id) => match mob_writes_fit(type_id, &writes) {
							Ok(()) => {
								prepared.builtin_writes.push((type_id, writes.clone()));
								prepared.appearances.insert(type_id);
							}
							Err(e) => errors.push(format!("{}: {}", path, e))
						},
						Err(e) => errors.push(e)
					}
				}
			}
			Err(e) => errors.push(e)
		}
	}

	inherit::prepare(builtin_inherited, &mut prepared, &mut errors);

	for PendingInitializer {
		slot,
		name,
		init,
		owner_slots
	} in std::mem::take(&mut added.run_once)
	{
		let code = value_code(init);
		if !code.locals.is_empty() {
			errors.push(format!(
				"{}: initializer requires local variables, which hot reload does not support",
				name
			));
			continue;
		}
		match assemble_with(
			&name,
			&code,
			AssembleTarget {
				known: owner_slots,
				..AssembleTarget::default()
			},
			&pending,
			&mut world_globals,
			&mut added
		) {
			Ok(bytecode) => prepared.run_once.push((slot, name, bytecode)),
			Err(e) => errors.push(e)
		}
	}

	if !prepared.appearances.is_empty() {
		warnings.push("verb and built-in variable changes apply only to new instances".to_owned());
	}

	prepared.global_values.append(&mut added.const_values);
	prepared.statics = (!early).then_some(world_globals.statics);
	prepared.code_strings = std::mem::take(&mut added.code_strings);
	prepared.new_vars = added.vars;
	prepared.new_globals = pending
		.globals
		.iter()
		.filter(|(key, _)| key.scope == StaticScope::Global)
		.map(|(key, id)| {
			let name = String::from_utf8_lossy(&key.name).into_owned();
			let flags = request
				.plan
				.new_vars
				.iter()
				.find(|new| new.type_path.is_empty() && new.var == name)
				.map_or(0, |new| new.flags);
			(name, *id, flags)
		})
		.collect();
	prepared.in_lists = added.in_lists;
	let first_instance = added.instances.existing.as_ref().map_or(0, Vec::len) as u32;
	prepared.instances = added
		.instances
		.new
		.into_iter()
		.enumerate()
		.map(|(n, (instance, entry, _, path))| (first_instance + n as u32, instance, entry, path))
		.collect();
	if !prepared.new_globals.is_empty() {
		if let Err(e) = runtime_tables::global_vars_available() {
			errors.push(format!(
				"cannot add new global variables to global.vars on this BYOND build: {}. Rebuild to add them",
				e
			));
		}
	}
	let stub = crate::byond().proc("/proc/auxtools_expr_stub").is_some() || matches!(pending.proc_named("/proc/auxtools_expr_stub"), Named::Proc(_));
	if (prepared.global_init_now.is_some() || !prepared.run_once.is_empty()) && !stub {
		errors.push("cannot evaluate initial values: /proc/auxtools_expr_stub is missing from the world".to_owned());
	}
	if errors.is_empty() {
		match type_vars.intern() {
			Ok(fields) => prepared.type_fields = fields,
			Err(e) => errors.push(format!("could not create updated type variable tables: {}", e))
		}
	}

	if errors.is_empty() {
		Ok(prepared)
	} else {
		Err(errors)
	}
}

#[derive(Default)]
struct AssembleTarget<'a> {
	original: Option<&'a Proc>,
	proc_id: Option<u32>,
	known: StaticSlots
}

fn assemble(
	name: &str,
	code: &ProcReload,
	original: Option<&Proc>,
	target_proc: Option<u32>,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars
) -> Result<Vec<u32>, String> {
	assemble_with(
		name,
		code,
		AssembleTarget {
			original,
			proc_id: target_proc,
			known: HashMap::new()
		},
		pending,
		world_globals,
		added
	)
}

fn assemble_with(
	name: &str,
	code: &ProcReload,
	target: AssembleTarget<'_>,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars
) -> Result<Vec<u32>, String> {
	let AssembleTarget {
		original,
		proc_id: target_proc,
		known
	} = target;
	let nodes = adapt_debug_info(&code.nodes, &original.map(original_code).unwrap_or_default());

	let proc_globals = original.map(|proc| world_globals.globals_of(proc)).unwrap_or_default();
	if let Some(proc) = original {
		let proc_id = proc.id().index();
		if let Some(reads) = world_globals.local_reads.get(&proc_id).cloned() {
			for entry in &reads {
				let name = entry.name.as_bytes();
				world_globals
					.statics
					.apply_kept(proc_id, name, &entry.kept, proc_globals.locals.get(name));
			}
		} else if !world_globals.statics.initialized {
			world_globals
				.statics
				.owned_ids
				.extend(proc_globals.locals.values().flat_map(|own| own.values().copied()));
		}
	}
	let first_run_once = added.run_once.len();
	let new_statics = new_statics(code, target_proc, &mut world_globals.statics, pending, added).map_err(|e| format!("{}: {}", name, e))?;
	let mut env = ReloadEnv {
		proc_globals,
		world_globals,
		pending,
		new_statics,
		known,
		target_proc,
		instances: &mut added.instances,
		strings: CodeStrings::default(),
		error: None
	};
	let bytecode = match dmasm::assembler::assemble(&nodes, &mut env) {
		Ok(bytecode) => bytecode,
		Err(e) => return Err(format!("{}: {}", name, env.error.take().unwrap_or_else(|| describe_assemble_error(&e))))
	};
	added.code_strings.extend(std::mem::take(&mut env.strings));
	for pending_init in &mut added.run_once[first_run_once..] {
		pending_init.owner_slots = env.proc_statics_read(&pending_init.init.nodes);
	}

	if bytecode.len() > u16::MAX as usize {
		return Err(format!(
			"{}: new code is {} words long, exceeding BYOND's limit of {}",
			name,
			bytecode.len(),
			u16::MAX
		));
	}

	Ok(bytecode)
}

fn prepare_code(
	reload: &ProcReload,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars,
	warnings: &mut Vec<String>
) -> Result<PreparedCode, String> {
	let name = describe(&reload.proc);
	let proc = find(&reload.proc)?;
	if proc.is_hooked() {
		warnings.push(format!("{}: hooked by auxtools, so the hook runs instead of the new code", name));
	}
	let bytecode = assemble(&name, reload, Some(&proc), Some(proc.id().index()), pending, world_globals, added)?;
	prepared_code(proc, name, reload, bytecode, pending, world_globals, added)
}

fn prepared_code(
	proc: Proc,
	name: String,
	reload: &ProcReload,
	bytecode: Vec<u32>,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars
) -> Result<PreparedCode, String> {
	let entry = unsafe { runtime_tables::proc_entry(proc.id()) }.ok_or_else(|| format!("{}: could not read proc table entry", name))?;
	let bytecode_id = unsafe { runtime_tables::intern_misc(&bytecode) }.map_err(|e| format!("{}: {}", name, e))?;

	let locals = if reload.locals.len() == proc.locals_count() {
		None
	} else if reload.locals.is_empty() {
		Some(LocalsTable::Shared(empty_table().map_err(|e| {
			format!("{}: {}. Rebuild the .dmb to remove its last local variable", name, e)
		})?))
	} else {
		Some(LocalsTable::Made(
			locals_table(&reload.locals, NONE).map_err(|e| format!("{}: {}", name, e))?
		))
	};

	let params_id =
		params_table(&reload.params, entry.0[ProcEntryWords::PARAMETERS], pending, world_globals, added).map_err(|e| format!("{}: {}", name, e))?;

	let settings = match &reload.settings {
		Some(settings) => settings_words(&entry, settings, &reload.proc.path).map_err(|e| format!("{}: {}", name, e))?,
		None => vec![]
	};
	let rename = renamed(&proc, &entry, &settings);

	let params: Vec<String> = reload.params.iter().map(|param| param.name.clone()).collect();
	if names_need_copy(&proc, entry.0[ProcEntryWords::BYTECODE], bytecode_id, &reload.locals, &params) {
		failing(FailAt::Copy).map_err(|e| format!("{}: {}", name, e))?;
		if bytecode.len() >= u16::MAX as usize {
			return Err(format!(
				"{}: cannot rename locals or parameters in a {}-word proc. Rebuild to rename them",
				name,
				bytecode.len()
			));
		}
	}

	Ok(PreparedCode {
		proc,
		name,
		bytecode,
		bytecode_id,
		locals,
		params_id,
		settings,
		rename,
		local_names: Some(reload.locals.clone()),
		lines: None
	})
}

fn names_need_copy(proc: &Proc, current: u32, bytecode_id: u32, locals: &[String], params: &[String]) -> bool {
	code_address(bytecode_id)
		.filter(|&at| current == bytecode_id || debug::has_local_names(proc, at))
		.is_some_and(|at| debug::local_names_for(proc, at) != locals || debug::parameter_names_for(proc, at) != params)
}

fn moved_names_need_copy(proc: &Proc, bytecode_id: u32) -> bool {
	let current = unsafe { runtime_tables::proc_entry(proc.id()) }.map_or(NONE, |entry| entry.0[ProcEntryWords::BYTECODE]);
	let locals = debug::local_names_for(proc, unsafe { proc.bytecode_mut_ptr() }.0);
	let params: Vec<String> = proc.parameter_names().into_iter().map(String::from).collect();
	names_need_copy(proc, current, bytecode_id, &locals, &params)
}

fn code_address(bytecode_id: u32) -> Option<*const u32> {
	let mut entry = std::ptr::null_mut();
	unsafe {
		if raw_types::funcs::get_misc_by_id(&mut entry, raw_types::misc::MiscId::from_raw(bytecode_id)) != 1 || entry.is_null() {
			return None;
		}
		Some((*(entry as *const raw_types::misc::Misc_V2)).bytecode.bytecode)
	}
}

enum StartingInit {
	Proc { code: PreparedCode, at_start: bool },
	Now(Vec<u32>)
}

fn prepare_global_init(
	init: &dmasm::reload::GlobalInit,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars,
	warnings: &mut Vec<String>
) -> Result<Option<StartingInit>, String> {
	const NAME: &str = auxtools_protocol::GLOBAL_INIT;
	let ran = || {
		format!(
			"{}: global initialization has already run. Rebuild to apply changed global and static initializers",
			NAME
		)
	};
	let Some(start) = crate::launched::starting_call(crate::byond()).filter(|_| !crate::world_resources::is_loaded()) else {
		warnings.push(ran());
		return Ok(None);
	};
	if !init.code.locals.is_empty() {
		return Err(format!(
			"{}: new global init proc requires local variables, which hot reload does not support",
			NAME
		));
	}
	let (owned, _) = owned_slots(init, world_globals, &added.owned_statics, &added.new_proc_ids)?;
	let code = value_code(owned.code);
	let Some(proc) = global_init_proc() else {
		let known = global_slots(&code, init, pending, world_globals, added);
		let bytecode = assemble_with(
			NAME,
			&code,
			AssembleTarget {
				known,
				..AssembleTarget::default()
			},
			pending,
			world_globals,
			added
		)?;
		return Ok(Some(StartingInit::Now(bytecode)));
	};
	if proc.id() != start && debug::CallStacks::active(crate::byond()).iter().any(|frame| frame.proc.id() == proc.id()) {
		warnings.push(ran());
		return Ok(None);
	}
	let known = global_slots(&code, init, pending, world_globals, added);
	let bytecode = assemble_with(
		NAME,
		&code,
		AssembleTarget {
			known,
			..AssembleTarget::default()
		},
		pending,
		world_globals,
		added
	)?;
	let at_start = proc.id() == start;
	prepared_code(proc, NAME.to_owned(), &code, bytecode, pending, world_globals, added).map(|code| Some(StartingInit::Proc { code, at_start }))
}

pub struct EarlyStage(statics::StagedDeferred);

pub fn stage_early_reload(rest: &HotReloadRequest) -> (EarlyStage, Option<Result<(dmasm::reload::GlobalInit, usize), String>>) {
	let mut staged = STAGED_DEFERRED
		.lock()
		.unwrap()
		.clone()
		.unwrap_or_else(|| statics::StagedDeferred::from_live(&PROC_STATICS.lock().unwrap()));
	let live = |path: &str| {
		crate::byond()
			.proc_overrides(path)
			.into_iter()
			.map(|proc| proc.id().index())
			.collect::<Vec<_>>()
	};
	let mut fallback_globals = WorldGlobals::with_shadowing(rest.shadowing_procs.clone());
	let fallback_locals = |proc_id: u32, reads: &[LocalReads]| {
		let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(proc_id)) else {
			return HashMap::new();
		};
		let uses = fallback_globals.of(&proc);
		ProcGlobals::new(&uses, reads).locals
	};
	let pre_overrides = staged.stage_request(rest, live, fallback_locals);
	let Some(init) = &rest.global_init else {
		return (EarlyStage(staged), None);
	};
	let built = build_early_global_init(init, rest, &pre_overrides, &staged);
	(EarlyStage(staged), Some(built))
}

pub fn commit_staged_deferred(staged: EarlyStage) {
	*STAGED_DEFERRED.lock().unwrap() = Some(staged.0);
}

pub fn deferred_reloads_starting() {
	*STAGED_DEFERRED.lock().unwrap() = None;
}

fn build_early_global_init(
	init: &dmasm::reload::GlobalInit,
	rest: &HotReloadRequest,
	pre_overrides: &HashMap<String, Vec<Option<u32>>>,
	staged: &statics::StagedDeferred
) -> Result<(dmasm::reload::GlobalInit, usize), String> {
	let later: HashSet<StaticKey> = rest
		.plan
		.reloads
		.iter()
		.chain(rest.plan.new_procs.iter().map(|new| &new.code))
		.flat_map(|code| {
			code.statics.iter().map(|s| StaticKey {
				scope: s.scope.clone(),
				name: s.name.as_bytes().to_vec()
			})
		})
		.chain(rest.plan.new_vars.iter().filter(|var| !var.type_path.is_empty()).map(|var| StaticKey {
			scope: StaticScope::Type(var.type_path.clone()),
			name: var.var.as_bytes().to_vec()
		}))
		.collect();
	let added = AddedVars {
		first: unsafe { runtime_tables::variable_count() },
		vars: vec![],
		param_names: HashMap::new(),
		run_once: vec![],
		in_lists_before: 0,
		in_lists: vec![],
		instances: StagedInstances::default(),
		statics: HashMap::new(),
		owned_statics: HashMap::new(),
		new_proc_ids: HashMap::new(),
		const_values: vec![],
		code_strings: CodeStrings::default()
	};
	let mut world_globals = WorldGlobals::with_shadowing(rest.shadowing_procs.clone());
	world_globals.statics = staged.statics.clone();
	for reads in &rest.local_reads {
		if let Some(proc_id) = statics::StagedDeferred::resolve_in(pre_overrides, &reads.proc) {
			world_globals.local_reads.entry(proc_id).or_default().push(reads.clone());
		}
	}
	let (init, waits) = early_owned_slots(init, pre_overrides, staged, &mut world_globals)?;
	let code = value_code(init.code.clone());
	let known = global_slots(&code, &init, &Pending::default(), &mut world_globals, &added);
	let (mut left, mut set) = (0, 0);
	let init = init.without(|var| {
		let key = StaticKey {
			scope: var.scope.clone().unwrap_or_default(),
			name: var.name.0.clone()
		};
		let owned = init.owners.get(set).is_some_and(|owner| owner.as_ref().is_some_and(|owner| !owner.new));
		let leave = waits[set] || !owned && var.id.is_none() && later.contains(&key) && !known.contains_key(&key);
		set += 1;
		left += usize::from(leave);
		leave
	});
	Ok((init, left))
}

fn early_owned_slots(
	init: &dmasm::reload::GlobalInit,
	pre_overrides: &HashMap<String, Vec<Option<u32>>>,
	staged: &statics::StagedDeferred,
	world_globals: &mut WorldGlobals
) -> Result<(dmasm::reload::GlobalInit, Vec<bool>), String> {
	let mut init = init.clone();
	let dmasm::reload::GlobalInit { code, owners, .. } = &mut init;
	let mut waits = vec![];
	let mut later = vec![];
	for node in &mut code.nodes {
		let Node::Instruction(ins, _) = node else {
			continue;
		};
		let set = waits.len();
		let sets = match ins {
			dmasm::Instruction::SetVar(dmasm::Variable::Global(global)) => Some(global.name.0.clone()),
			_ => None
		};
		if let Some(Some(owner)) = owners.get(set) {
			let proc_id = (!owner.new)
				.then(|| statics::StagedDeferred::resolve_in(pre_overrides, &owner.proc))
				.flatten();
			for var in ins.variables_mut() {
				for global in var.globals_mut() {
					let (None, Some(StaticScope::Proc { nth, .. })) = (global.id, &global.scope) else {
						continue;
					};
					let name = &global.name.0;
					let Some(proc_id) = proc_id else {
						later.push(name.clone());
						continue;
					};
					if staged.allocated_later.contains(&(proc_id, name.clone(), *nth)) {
						later.push(name.clone());
						continue;
					}
					let resolved = match staged.statics.slot(proc_id, name, *nth) {
						statics::SlotLookup::Resolved(id) => Some(id),
						statics::SlotLookup::Unresolved { .. } => None,
						statics::SlotLookup::Absent if !staged.statics.initialized => {
							let proc = crate::proc_by_id(raw_types::procs::ProcId::new(proc_id));
							proc.and_then(|proc| world_globals.globals_of(&proc).local(name, *nth))
						}
						statics::SlotLookup::Absent => None
					};
					global.id = Some(resolved.ok_or_else(|| {
						format!(
							"static local {} of {}: cannot find its storage in the running world",
							String::from_utf8_lossy(name),
							describe(&owner.proc)
						)
					})?);
				}
			}
		}
		if let Some(name) = sets {
			let wait = later.contains(&name);
			if let (false, Some(read)) = (wait, later.first()) {
				return Err(format!(
					"static local {}: initializer reads new static {}, which the rest of the reload adds",
					String::from_utf8_lossy(&name),
					String::from_utf8_lossy(read)
				));
			}
			waits.push(wait);
			later.clear();
		}
	}
	Ok((init, waits))
}

fn global_slots(
	code: &ProcReload,
	init: &dmasm::reload::GlobalInit,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &AddedVars
) -> StaticSlots {
	let mut known = HashMap::new();
	let mut set = 0;
	for node in &code.nodes {
		let global = match node {
			Node::Instruction(dmasm::Instruction::SetVar(dmasm::Variable::Global(global)), _) => {
				set += 1;
				let owned = init.owners.get(set - 1).is_some_and(Option::is_some);
				if owned || global.id.is_some() {
					continue;
				}
				global
			}
			_ => continue
		};
		let key = StaticKey {
			scope: global.scope.clone().unwrap_or_default(),
			name: global.name.0.clone()
		};
		if known.contains_key(&key) {
			continue;
		}
		let id = pending
			.globals
			.get(&key)
			.or_else(|| added.statics.get(&key))
			.copied()
			.or_else(|| match &key.scope {
				StaticScope::Global => match world_globals.global_slot(&key.name) {
					GlobalSlot::Found(id) => Some(id),
					GlobalSlot::Missing | GlobalSlot::Ambiguous(_) => None
				},
				StaticScope::Proc { .. } => None,
				StaticScope::Type(path) => declared_global(path, &String::from_utf8_lossy(&key.name))
			});
		if let Some(id) = id {
			known.insert(key, id);
		}
	}
	known
}

fn owned_slots(
	init: &dmasm::reload::GlobalInit,
	world_globals: &mut WorldGlobals,
	new: &NewStatics,
	new_proc_ids: &HashMap<ProcKey, u32>
) -> Result<(dmasm::reload::GlobalInit, Vec<bool>), String> {
	let mut init = init.clone();
	let dmasm::reload::GlobalInit { code, owners, .. } = &mut init;
	let mut waits = vec![];
	let mut later = vec![];
	for node in &mut code.nodes {
		let Node::Instruction(ins, _) = node else {
			continue;
		};
		let set = waits.len();
		let sets = match ins {
			dmasm::Instruction::SetVar(dmasm::Variable::Global(global)) => Some(global.name.0.clone()),
			_ => None
		};
		if let Some(Some(owner)) = owners.get(set) {
			if owner.new {
				let proc_id = new_proc_ids.get(&owner.proc).copied();
				for var in ins.variables_mut() {
					for global in var.globals_mut() {
						let (None, Some(StaticScope::Proc { nth, .. })) = (global.id, &global.scope) else {
							continue;
						};
						let name = &global.name.0;
						let Some(proc_id) = proc_id else {
							later.push(name.clone());
							continue;
						};
						global.id = match new.get(&ProcStaticKey {
							proc_id,
							name: name.clone(),
							nth: *nth
						}) {
							Some(Some(id)) => Some(*id),
							Some(None) => {
								later.push(name.clone());
								continue;
							}
							None => {
								return Err(format!(
									"static local {} of {}: cannot find its storage in the running world",
									String::from_utf8_lossy(name),
									describe(&owner.proc)
								));
							}
						};
					}
				}
			} else {
				let proc = find(&owner.proc).ok();
				for var in ins.variables_mut() {
					for global in var.globals_mut() {
						let (None, Some(StaticScope::Proc { nth, .. })) = (global.id, &global.scope) else {
							continue;
						};
						let name = &global.name.0;
						let Some(proc) = proc.as_ref() else {
							return Err(format!(
								"static local {} of {}: cannot find its storage in the running world",
								String::from_utf8_lossy(name),
								describe(&owner.proc)
							));
						};
						global.id = match new.get(&ProcStaticKey {
							proc_id: proc.id().index(),
							name: name.clone(),
							nth: *nth
						}) {
							Some(Some(id)) => Some(*id),
							Some(None) => {
								later.push(name.clone());
								continue;
							}
							None => Some(owned_slot(proc, *nth, name, world_globals).ok_or_else(|| {
								format!(
									"static local {} of {}: cannot find its storage in the running world",
									String::from_utf8_lossy(name),
									describe(&owner.proc)
								)
							})?)
						};
					}
				}
			}
		}
		if let Some(name) = sets {
			let wait = later.contains(&name);
			if let (false, Some(read)) = (wait, later.first()) {
				return Err(format!(
					"static local {}: initializer reads new static {}, which the rest of the reload adds",
					String::from_utf8_lossy(&name),
					String::from_utf8_lossy(read)
				));
			}
			waits.push(wait);
			later.clear();
		}
	}
	Ok((init, waits))
}

fn owned_slot(proc: &Proc, nth: u32, name: &[u8], world_globals: &mut WorldGlobals) -> Option<u32> {
	match world_globals.statics.slot(proc.id().index(), name, nth) {
		statics::SlotLookup::Resolved(id) => Some(id),
		statics::SlotLookup::Unresolved { .. } => None,
		statics::SlotLookup::Absent if !world_globals.statics.initialized => world_globals.globals_of(proc).local(name, nth),
		statics::SlotLookup::Absent => None
	}
}

fn global_init_proc() -> Option<Proc> {
	let proc = crate::unnamed::find(auxtools_protocol::GLOBAL_INIT, 0)?;
	let types = unsafe { runtime_tables::type_count() }.ok()?;
	let a_types = (0..types).any(|type_id| unsafe { runtime_tables::type_field(type_id, type_fields::INIT_PROC) }.ok() == Some(proc.id().index()));
	(!a_types).then_some(proc)
}

#[derive(Clone)]
struct SettingWord {
	word: usize,
	value: u32,
	made: Option<StringRef>
}

impl SettingWord {
	const fn number(word: usize, value: u32) -> Self {
		Self { word, value, made: None }
	}

	fn string(word: usize, text: Option<&str>) -> Result<Self, String> {
		let Some(text) = text else {
			return Ok(Self::number(word, NONE));
		};
		let made = new_string(text)?;
		Ok(Self {
			word,
			value: made.id().index(),
			made: Some(made)
		})
	}
}

fn settings_words(entry: &ProcEntryWords, settings: &ProcSettings, path: &str) -> Result<Vec<SettingWord>, String> {
	let basename = path.rsplit('/').next().unwrap_or(path).replace('_', " ");
	let words = [
		SettingWord::number(
			ProcEntryWords::FLAGS,
			(entry.0[ProcEntryWords::FLAGS] & !ProcSettings::FLAGS) | settings.flags()
		),
		SettingWord::number(ProcEntryWords::SETTINGS, settings.packed()),
		SettingWord::string(ProcEntryWords::NAME, Some(settings.name.as_deref().unwrap_or(&basename)))?,
		SettingWord::string(ProcEntryWords::DESC, settings.desc.as_deref())?,
		SettingWord::string(ProcEntryWords::CATEGORY, settings.category.as_deref())?
	];
	Ok(words.into_iter().filter(|setting| entry.0[setting.word] != setting.value).collect())
}

static PROC_STRINGS: Mutex<BTreeMap<(u32, usize), u32>> = Mutex::new(BTreeMap::new());

fn hold_setting(proc: u32, setting: SettingWord) {
	let mut held = PROC_STRINGS.lock().unwrap();
	let released = match setting.made {
		Some(made) => {
			std::mem::forget(made);
			held.insert((proc, setting.word), setting.value)
		}
		None => held.remove(&(proc, setting.word))
	};
	drop(held);
	if let Some(released) = released {
		release_string(released);
	}
}

fn set_setting(proc: u32, setting: SettingWord) {
	unsafe { runtime_tables::set_proc_entry_word(raw_types::procs::ProcId::new(proc), setting.word, setting.value) };
	hold_setting(proc, setting);
}

#[derive(Clone, Copy)]
struct Rename {
	proc: u32,
	type_id: Option<u32>,
	from: u32,
	to: u32,
	basename: u32
}

fn renamed(proc: &Proc, entry: &ProcEntryWords, words: &[SettingWord]) -> Option<Rename> {
	let to = words.iter().find(|setting| setting.word == ProcEntryWords::NAME)?.value;
	let from = entry.0[ProcEntryWords::NAME];
	if from == NONE || from == to {
		return None;
	}
	let path = strip_path(proc.path());
	let (type_path, _) = path.rsplit_once('/')?;
	let type_id = match type_path {
		"/world" => None,
		_ => Some(find_type(type_path).ok()?)
	};
	let named = match type_id {
		Some(type_id) => unsafe { runtime_tables::named_procs(type_id, from) },
		None => unsafe { runtime_tables::world_named_procs(from) }
	};
	named.is_ok_and(|procs| procs.contains(&proc.id().index())).then_some(Rename {
		proc: proc.id().index(),
		type_id,
		from,
		to,
		basename: entry.0[ProcEntryWords::PATH_BASENAME]
	})
}

fn rename(r: Rename) -> Result<(), String> {
	let Some(type_id) = r.type_id else {
		return rename_world_proc(r);
	};
	let depth = |id: u32| {
		crate::proc_by_id(raw_types::procs::ProcId::new(id))
			.and_then(|p| {
				let path = strip_path(p.path());
				let (type_path, _) = path.rsplit_once('/')?;
				find_type(type_path).ok()
			})
			.map_or(0, |t| type_and_ancestors(t).len())
	};
	let own_depth = depth(r.proc);
	for sub in 0..unsafe { runtime_tables::type_count() }? {
		if !type_and_ancestors(sub).contains(&type_id) {
			continue;
		}
		if r.from != r.basename {
			let mut old = unsafe { runtime_tables::named_procs(sub, r.from) }?;
			if let Some(at) = old.iter().position(|&p| p == r.proc) {
				old.remove(at);
				unsafe { runtime_tables::set_named_procs(sub, r.from, &old) }?;
			}
		}
		let mut new = unsafe { runtime_tables::named_procs(sub, r.to) }?;
		if !new.contains(&r.proc) {
			let at = new.iter().position(|&p| depth(p) < own_depth).unwrap_or(new.len());
			new.insert(at, r.proc);
			unsafe { runtime_tables::set_named_procs(sub, r.to, &new) }?;
		}
	}
	Ok(())
}

fn rename_world_proc(r: Rename) -> Result<(), String> {
	if r.from != r.basename {
		let mut old = unsafe { runtime_tables::world_named_procs(r.from) }?;
		old.retain(|&p| p != r.proc);
		unsafe { runtime_tables::set_world_named_procs(r.from, &old) }?;
	}
	let mut new = unsafe { runtime_tables::world_named_procs(r.to) }?;
	if !new.contains(&r.proc) {
		let pinned = PINNED_WORLD_PROCS.lock().unwrap().clone();
		let definitions = crate::proc_by_id(raw_types::procs::ProcId::new(r.proc))
			.map(|p| crate::byond().proc_overrides(p.path()))
			.unwrap_or_default();
		let later: Vec<u32> = definitions.iter().map(|p| p.id().index()).skip_while(|&p| p != r.proc).skip(1).collect();
		let at = new.iter().position(|p| !pinned.contains(p) && !later.contains(p)).unwrap_or(new.len());
		new.insert(at, r.proc);
		unsafe { runtime_tables::set_world_named_procs(r.to, &new) }?;
	}
	Ok(())
}

pub(crate) fn locals_table(names: &[String], empty: u32) -> Result<u32, String> {
	if names.is_empty() {
		return Ok(empty);
	}
	let null_slot = |id: &u32| unsafe { runtime_tables::global_value(*id) }.is_ok_and(|v| v.tag == raw_types::values::ValueTag::Null);
	let mut words = vec![];
	for name in names {
		let id = match variable_ids(name.as_bytes()).into_iter().find(null_slot) {
			Some(id) => id,
			None => {
				let count = unsafe { *raw_types::funcs::VARIABLE_NAME_COUNT };
				(0..count)
					.find(null_slot)
					.ok_or("no variable ID has a null value to initialize a local")?
			}
		};
		words.push(id);
	}
	unsafe { runtime_tables::intern_misc(&words) }
}

fn empty_table() -> Result<u32, String> {
	(0..)
		.map_while(|id| unsafe { runtime_tables::proc_entry(raw_types::procs::ProcId::new(id)) })
		.map(|entry| entry.0[ProcEntryWords::LOCALS])
		.find(|&id| id != NONE && unsafe { runtime_tables::misc_words(id) }.is_some_and(|names| names.is_empty()))
		.ok_or_else(|| "no proc in the running world has an empty locals table to share".to_owned())
}

fn reference_empty_tables(entry: &ProcEntryWords) {
	for word in [ProcEntryWords::LOCALS, ProcEntryWords::PARAMETERS] {
		let table = entry.0[word];
		if unsafe { runtime_tables::misc_words(table) }.is_some_and(|ids| ids.is_empty()) {
			unsafe { raw_types::misc::add_ref(&raw_types::misc::MiscId::from_raw(table)) };
		}
	}
}

fn new_locals(names: &[String]) -> Result<u32, String> {
	if names.is_empty() {
		empty_table()
	} else {
		locals_table(names, NONE)
	}
}

struct NewEntry {
	path: u32,
	basename: u32,
	bytecode: u32,
	locals: u32,
	parameters: u32
}

impl NewEntry {
	fn words(&self) -> ProcEntryWords {
		let defaults = ProcSettings::default();
		let mut words = [NONE; 11];
		words[ProcEntryWords::PATH] = self.path;
		words[ProcEntryWords::NAME] = NONE;
		words[ProcEntryWords::DESC] = NONE;
		words[ProcEntryWords::CATEGORY] = NONE;
		words[ProcEntryWords::PATH_BASENAME] = self.basename;
		words[ProcEntryWords::FLAGS] = defaults.flags();
		words[ProcEntryWords::SETTINGS] = defaults.packed();
		words[ProcEntryWords::BYTECODE] = self.bytecode;
		words[ProcEntryWords::LOCALS] = self.locals;
		words[ProcEntryWords::PARAMETERS] = self.parameters;
		words[ProcEntryWords::NEXT_OVERRIDE] = NONE;
		ProcEntryWords(words)
	}
}

fn value_code(code: ProcReload) -> ProcReload {
	ProcReload {
		proc: ProcKey {
			path: code.proc.path,
			override_id: 0
		},
		nodes: code.nodes,
		locals: code.locals,
		params: vec![],
		settings: code.settings,
		statics: vec![],
		warnings: vec![]
	}
}

fn in_list_proc(param: &str, code: &ProcReload, pending: &Pending, world_globals: &mut WorldGlobals, added: &mut AddedVars) -> Result<u32, String> {
	let shown = format!("parameter {}'s `in` list", param);
	let code = value_code(code.clone());
	let bytecode = assemble(&shown, &code, None, None, pending, world_globals, added)?;

	let entry = NewEntry {
		path: NONE,
		basename: NONE,
		bytecode: unsafe { runtime_tables::intern_misc(&bytecode) }?,
		locals: new_locals(&code.locals)?,
		parameters: empty_table()?
	}
	.words();

	let index = added.in_lists_before + added.in_lists.len() as u32;
	added.in_lists.push((index, entry));
	Ok((index << 8) | ChoiceSource::List.word())
}

fn params_table(
	params: &[dmasm::reload::Param],
	current: u32,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars
) -> Result<Option<u32>, String> {
	let current_words = unsafe { runtime_tables::misc_words(current) }.unwrap_or_default();
	let name_of = |words: &[u32]| {
		raw_types::strings::variable_name(crate::byond(), raw_types::strings::VariableId(words[2]))
			.map(|name| name.to_bytes())
			.unwrap_or_default()
	};
	let current_in_list = |name: &str| -> Option<u32> {
		current_words
			.chunks(4)
			.find(|words| words.len() == 4 && name_of(words) == name.as_bytes())
			.map(|words| words[1])
	};

	let mut in_lists = vec![];
	for param in params {
		in_lists.push(match &param.in_list {
			InList::Builtin(word) => *word,
			InList::Kept => current_in_list(&param.name)
				.ok_or_else(|| format!("parameter {} has an `in` list that the running proc does not have", param.name))?,
			InList::New(code) => in_list_proc(&param.name, code, pending, world_globals, added)?
		});
	}

	let unchanged = current_words.len() == params.len() * 4
		&& params
			.iter()
			.zip(&in_lists)
			.zip(current_words.chunks(4))
			.all(|((param, &in_list), words)| {
				let (input, input_extra) = param.input_words();
				words[0] == input && words[1] == in_list && words[3] == input_extra && name_of(words) == param.name.as_bytes()
			});
	if unchanged {
		return Ok(None);
	}
	if params.is_empty() {
		return Ok(Some(NONE));
	}

	let mut words = vec![];
	for (param, in_list) in params.iter().zip(in_lists) {
		let id = added.param_name(&param.name).map_err(|e| format!("parameter {}: {}", param.name, e))?;
		let (input, input_extra) = param.input_words();
		words.extend([input, in_list, id, input_extra]);
	}
	unsafe { runtime_tables::intern_misc(&words) }.map(Some)
}

fn world_lacks(var: &RemovedVar) -> bool {
	let Ok(type_id) = find_type(&var.type_path) else {
		return true;
	};
	let Ok(name) = crate::byond().string_ref(&var.var) else {
		return false;
	};
	let name = name.id().index();
	let mut type_vars = TypeVars::default();
	match type_vars.declared(type_id).cloned() {
		Ok(declared) => !declared.chunks(2).any(|pair| type_vars.name_of(pair[0]) == name),
		Err(_) => false
	}
}

fn find_type(path: &str) -> Result<u32, String> {
	let id = crate::byond()
		.string_ref(path)
		.map_err(|_| format!("could not create string {}", path))?
		.id()
		.index();
	(0..unsafe { runtime_tables::type_count() }?)
		.find(|&t| unsafe { runtime_tables::type_field(t, type_fields::PATH) } == Ok(id))
		.ok_or_else(|| format!("type {} not found in the running world", path))
}

pub(crate) fn type_id(path: &str) -> Option<u32> {
	find_type(path).ok()
}

pub(crate) fn image_type(path: &str) -> Option<u32> {
	let id = find_type(path).ok()?;
	let image = find_type("/image").ok()?;
	type_and_ancestors(id).contains(&image).then_some(id)
}

pub(crate) fn ancestry(path: &str) -> Option<Vec<String>> {
	let id = find_type(path).ok()?;
	Some(type_and_ancestors(id).into_iter().map(type_path).collect())
}

pub(crate) enum ReceiverMembers {
	Known { vars: HashSet<String>, procs: HashSet<String> },
	Unknown
}

impl ReceiverMembers {
	pub(crate) fn has_var(&self, name: &str) -> bool {
		match self {
			Self::Known { vars, .. } => vars.contains(name),
			Self::Unknown => true
		}
	}

	pub(crate) fn has_proc(&self, name: &str) -> bool {
		match self {
			Self::Known { procs, .. } => procs.contains(name),
			Self::Unknown => true
		}
	}
}

fn collect_declared_var_names(type_id: u32, vars: &mut HashSet<String>) -> Result<(), String> {
	let field = unsafe { runtime_tables::type_field(type_id, type_fields::DECLARED_VARS) }?;
	if field == NONE {
		return Ok(());
	}
	let words = unsafe { runtime_tables::misc_words(field) }.ok_or_else(|| format!("could not read variables of type {}", type_id))?;
	for pair in words.as_chunks::<2>().0 {
		if let Some(name_id) = unsafe { runtime_tables::variable_name(pair[0]) } {
			vars.insert(String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(name_id)) }));
		}
	}
	Ok(())
}

static RECEIVER_MEMBERS: Mutex<Option<(u32, HashMap<String, Arc<ReceiverMembers>>)>> = Mutex::new(None);

pub(crate) fn receiver_members(owner: &str) -> Arc<ReceiverMembers> {
	let generation = code_generation();
	{
		let mut cache = RECEIVER_MEMBERS.lock().unwrap();
		if let Some((cached_gen, entries)) = cache.as_mut() {
			if *cached_gen == generation {
				if let Some(found) = entries.get(owner) {
					return Arc::clone(found);
				}
			} else {
				entries.clear();
				*cached_gen = generation;
			}
		}
	}

	let built = Arc::new(build_receiver_members(owner));
	if matches!(&*built, ReceiverMembers::Known { .. }) {
		let mut cache = RECEIVER_MEMBERS.lock().unwrap();
		let entries = match &mut *cache {
			Some((cached_gen, entries)) if *cached_gen == generation => entries,
			slot => &mut slot.insert((generation, HashMap::new())).1
		};
		entries.insert(owner.to_owned(), Arc::clone(&built));
	}
	built
}

fn collect_builtin_receiver_members(
	builtins: &dreammaker::objtree::ObjectTree,
	concrete_builtin_bases: &HashSet<String>,
	vars: &mut HashSet<String>,
	procs: &mut HashSet<String>
) {
	for path in concrete_builtin_bases {
		let mut at = builtins.find(path);
		let mut hidden_vars: Vec<&str> = Vec::new();
		let mut hide_procs = false;
		while let Some(ty) = at {
			for name in ty.vars.keys() {
				if !hidden_vars.contains(&name.as_str()) {
					vars.insert(name.as_str().to_owned());
				}
			}
			if !hide_procs {
				procs.extend(ty.procs.keys().map(|name| name.as_str().to_owned()));
			}
			hidden_vars.extend(ty.hidden_builtin_vars());
			hide_procs |= ty.hides_builtin_procs();
			at = ty.parent_type();
		}
	}
}

fn receiver_proc_visible(
	builtins: &dreammaker::objtree::ObjectTree,
	owner_builtin_base: Option<&str>,
	concrete_types: &HashSet<String>,
	ancestor_types: &HashSet<String>,
	proc_owner: &str,
	name: &str
) -> bool {
	if concrete_types.contains(proc_owner) {
		return true;
	}
	if !ancestor_types.contains(proc_owner) {
		return false;
	}
	let hides_procs = owner_builtin_base.and_then(|base| builtins.find(base)).is_some_and(|start| {
		std::iter::successors(Some(start), |ty| ty.parent_type())
			.take_while(|ty| ty.path != proc_owner)
			.any(|ty| ty.hides_builtin_procs())
	});
	if !hides_procs {
		return true;
	}
	!builtins
		.find(proc_owner)
		.and_then(|ty| ty.get_proc_declaration(name))
		.is_some_and(|decl| decl.location.is_builtins())
}

fn build_receiver_members(owner: &str) -> ReceiverMembers {
	if runtime_tables::available().is_err() {
		return ReceiverMembers::Unknown;
	}
	let builtins = dmasm::compiler::builtin_object_tree(crate::world_byond());
	let mut concrete_types = HashSet::new();
	let mut ancestor_types = HashSet::new();
	let mut concrete_builtin_bases = HashSet::new();
	let mut owner_builtin_base = None;
	concrete_types.insert(owner.to_owned());
	let mut vars = HashSet::new();
	let mut procs = HashSet::new();

	match find_type(owner) {
		Ok(type_id) => {
			let mut type_vars = TypeVars::default();
			let Ok(subtypes) = type_vars.subtree(type_id) else {
				return ReceiverMembers::Unknown;
			};
			let ancestors_and_self = type_and_ancestors(type_id);
			for id in &ancestors_and_self {
				let path = type_path(*id);
				if owner_builtin_base.is_none() && builtins.find(&path).is_some() {
					owner_builtin_base = Some(path.clone());
					concrete_builtin_bases.insert(path.clone());
				}
				if *id != type_id {
					ancestor_types.insert(path);
				}
				if collect_declared_var_names(*id, &mut vars).is_err() {
					return ReceiverMembers::Unknown;
				}
			}
			for id in subtypes {
				let path = type_path(id);
				if builtins.find(&path).is_some() {
					concrete_builtin_bases.insert(path.clone());
				}
				concrete_types.insert(path);
				if id != type_id && collect_declared_var_names(id, &mut vars).is_err() {
					return ReceiverMembers::Unknown;
				}
			}
		}
		Err(_) => {
			if builtins.find(owner).is_none() {
				return ReceiverMembers::Unknown;
			}
			owner_builtin_base = Some(owner.to_owned());
			concrete_builtin_bases.insert(owner.to_owned());
			if owner == "/world" {
				if let Ok(world_vars) = crate::byond().world().get("vars").and_then(|v| v.as_list()) {
					for i in 1..=world_vars.len() {
						if let Ok(name) = crate::entry(&world_vars, i).and_then(|v| v.to_string_lossy()) {
							vars.insert(name);
						}
					}
				}
			}
		}
	}

	collect_builtin_receiver_members(builtins, &concrete_builtin_bases, &mut vars, &mut procs);

	for id in 0..unsafe { runtime_tables::proc_count() } {
		let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) else {
			continue;
		};
		let Some((proc_owner, name)) = proc.path().rsplit_once('/') else {
			continue;
		};
		if name.is_empty()
			|| name.ends_with(')')
			|| !receiver_proc_visible(
				builtins,
				owner_builtin_base.as_deref(),
				&concrete_types,
				&ancestor_types,
				proc_owner,
				name
			) {
			continue;
		}
		if !crate::byond().proc_overrides(proc.path()).iter().any(|linked| linked.id() == proc.id()) {
			continue;
		}
		procs.insert(name.to_owned());
	}

	ReceiverMembers::Known { vars, procs }
}

fn type_path(type_id: u32) -> String {
	unsafe { runtime_tables::type_field(type_id, type_fields::PATH) }
		.ok()
		.map(|id| String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) }))
		.unwrap_or_else(|| format!("type {}", type_id))
}

fn type_and_ancestors(type_id: u32) -> Vec<u32> {
	let mut out = vec![type_id];
	let mut at = type_id;
	while let Ok(parent) = reparent::parent_of(at) {
		if parent == NONE || out.contains(&parent) {
			break;
		}
		out.push(parent);
		at = parent;
	}
	out
}

fn prepare_init_proc(
	init: &InitProc,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars
) -> Result<PreparedInitProc, String> {
	let shown = format!("{}'s init proc", init.type_path);
	let fail = |e: String| format!("{}: {}", shown, e);
	let type_id = find_type(&init.type_path).map_err(fail)?;
	let Some(code) = &init.code else {
		return Ok(PreparedInitProc { type_id, proc: None });
	};

	let current = unsafe { runtime_tables::type_field(type_id, type_fields::INIT_PROC) }.map_err(fail)?;
	let current = (current != NONE)
		.then(|| crate::proc_by_id(raw_types::procs::ProcId::new(current)))
		.flatten();
	let bytecode = assemble(&shown, code, current.as_ref(), None, pending, world_globals, added)?;
	let path = new_string(&format!("{}/proc/(init)", init.type_path)).map_err(fail)?;
	let entry = NewEntry {
		path: path.id().index(),
		basename: NONE,
		bytecode: unsafe { runtime_tables::intern_misc(&bytecode) }.map_err(fail)?,
		locals: new_locals(&code.locals).map_err(fail)?,
		parameters: empty_table().map_err(fail)?
	}
	.words();

	Ok(PreparedInitProc {
		type_id,
		proc: Some(InitProcEntry {
			entry,
			path,
			local_names: code.locals.clone()
		})
	})
}

fn prepare_removal(removed: &RemovedProc, staged: &mut StagedProcs) -> Result<PreparedRemoval, String> {
	let shown = describe(&removed.proc);
	let fail = |e: String| format!("{}: {}", shown, e);
	let id = find(&removed.proc)?.id().index();
	let entry = staged.entry(id).ok_or_else(|| fail("could not read proc table entry".to_owned()))?;
	let next = entry.0[ProcEntryWords::NEXT_OVERRIDE];

	if removed.type_path.is_empty() || (removed.type_path == "/world" && !removed.verb) {
		let on_world = if removed.type_path.is_empty() {
			None
		} else {
			staged.world_definitions(&strip_path(&removed.proc.path)).retain(|&p| p != id);
			Some(WorldEdit::Remove {
				id,
				keys: world_keys(&entry)
			})
		};
		return Ok(PreparedRemoval {
			id,
			type_id: NONE,
			field: type_fields::PROCS,
			map_entries: vec![],
			relinked: vec![],
			next,
			on_world
		});
	}

	let type_id = find_type(&removed.type_path).map_err(fail)?;
	let field = if removed.verb { type_fields::VERBS } else { type_fields::PROCS };
	let keys = if removed.verb {
		vec![]
	} else {
		vec![entry.0[ProcEntryWords::NAME], entry.0[ProcEntryWords::PATH_BASENAME]]
	};

	let mut map_entries = vec![];
	let mut relinked = vec![];
	for sub in 0..unsafe { runtime_tables::type_count() }.map_err(fail)? {
		if !type_and_ancestors(sub).contains(&type_id) {
			continue;
		}
		for (k, &key) in keys.iter().enumerate() {
			if k == 1 && key == keys[0] {
				continue;
			}
			let mut procs = staged.named_procs(sub, key).map_err(fail)?;
			let before = procs.len();
			procs.retain(|&p| p != id);
			if procs.len() != before {
				staged.maps.insert((sub, key), procs.clone());
				map_entries.push((sub, key, procs));
			}
		}
		for proc in staged.own(sub, field).map_err(fail)? {
			if proc != id && staged.entry(proc).is_some_and(|e| e.0[ProcEntryWords::NEXT_OVERRIDE] == id) && !relinked.contains(&proc) {
				relinked.push(proc);
			}
		}
	}

	for &proc in &relinked {
		if let Some(e) = staged.entries.get_mut(&proc) {
			e.0[ProcEntryWords::NEXT_OVERRIDE] = next;
		} else {
			staged.next_override.insert(proc, next);
		}
	}
	staged.removed.insert(id);

	Ok(PreparedRemoval {
		id,
		type_id,
		field,
		map_entries,
		relinked,
		next,
		on_world: None
	})
}

fn prepare_new_proc(
	new: &NewProc,
	id: u32,
	pending: &Pending,
	world_globals: &mut WorldGlobals,
	added: &mut AddedVars,
	staged: &mut StagedProcs
) -> Result<PreparedNewProc, String> {
	let shown = describe(&new.code.proc);
	let fail = |e: String| format!("{}: {}", shown, e);

	let bytecode = assemble(&shown, &new.code, None, Some(id), pending, world_globals, added)?;

	let string = |text: &str| {
		crate::byond()
			.string_ref(text)
			.map_err(|_| fail(format!("could not create string {}", text)))
	};

	let path = new_proc_path(new);

	let (path, basename) = (string(&path)?, string(&new.name)?);
	let parameters = if new.code.params.is_empty() {
		empty_table().map_err(fail)?
	} else {
		params_table(&new.code.params, NONE, pending, world_globals, added)
			.map_err(fail)?
			.unwrap()
	};
	let mut entry = NewEntry {
		path: path.id().index(),
		basename: basename.id().index(),
		bytecode: unsafe { runtime_tables::intern_misc(&bytecode) }.map_err(fail)?,
		locals: new_locals(&new.code.locals).map_err(fail)?,
		parameters
	}
	.words();
	let settings = new.code.settings.clone().unwrap_or_default();
	let settings = settings_words(&entry, &settings, &new.name).map_err(fail)?;
	for setting in &settings {
		entry.0[setting.word] = setting.value;
	}

	let at = new.code.proc.override_id as usize;
	let mut on_world = None;
	if new.type_path == "/world" && !new.verb {
		let definitions = staged.world_definitions(&strip_path(&new.code.proc.path));
		let at = at.min(definitions.len());
		let below = at.checked_sub(1).map_or(NONE, |below| definitions[below]);
		let new_ids: Vec<u32> = staged.entries.keys().copied().collect();
		let definitions = staged.world_definitions(&strip_path(&new.code.proc.path));
		let above = definitions[at..].iter().copied().find(|p| !new_ids.contains(p));
		definitions.insert(at, id);
		entry.0[ProcEntryWords::NEXT_OVERRIDE] = below;
		staged.entries.insert(id, entry);
		on_world = Some(WorldEdit::Add {
			id,
			keys: world_keys(&entry),
			below,
			above
		});
	}

	let on_type = if new.type_path.is_empty() || on_world.is_some() {
		None
	} else if new.verb {
		Some(new_verb_on_type(&new.type_path, id, at, &mut entry, staged).map_err(fail)?)
	} else {
		let type_id = find_type(&new.type_path).map_err(fail)?;
		let keys = [entry.0[ProcEntryWords::NAME], entry.0[ProcEntryWords::PATH_BASENAME]];

		let own = own_definitions(staged, type_id, type_fields::PROCS, ProcEntryWords::NAME, keys[0]).map_err(fail)?;
		let overridden = match (own.get(at), at.checked_sub(1).and_then(|below| own.get(below))) {
			(Some(_), Some(&below)) => below,
			(Some(&first), None) => staged.entry(first).map_or(NONE, |e| e.0[ProcEntryWords::NEXT_OVERRIDE]),
			(None, _) => staged.named_procs(type_id, keys[0]).map_err(fail)?.first().copied().unwrap_or(NONE)
		};
		entry.0[ProcEntryWords::NEXT_OVERRIDE] = overridden;

		let mut map_entries = vec![];
		let mut relinked = vec![];
		for sub in 0..unsafe { runtime_tables::type_count() }.map_err(fail)? {
			let line = type_and_ancestors(sub);
			if !line.contains(&type_id) {
				continue;
			}

			for (k, &key) in keys.iter().enumerate() {
				if k == 1 && key == keys[0] {
					continue;
				}
				let mut procs = staged.named_procs(sub, key).map_err(fail)?;
				let at = procs.iter().position(|&p| p == overridden).unwrap_or(procs.len());
				procs.insert(at, id);
				map_entries.push((sub, key, procs));
			}

			for proc in staged.own(sub, type_fields::PROCS).map_err(fail)? {
				if let Some(e) = staged.entry(proc) {
					if e.0[ProcEntryWords::NAME] == keys[0] && e.0[ProcEntryWords::NEXT_OVERRIDE] == overridden && !relinked.contains(&proc) {
						relinked.push(proc);
					}
				}
			}
		}

		for (sub, key, procs) in &map_entries {
			staged.maps.insert((*sub, *key), procs.clone());
		}
		for &proc in &relinked {
			if let Some(e) = staged.entries.get_mut(&proc) {
				e.0[ProcEntryWords::NEXT_OVERRIDE] = id;
			} else {
				staged.next_override.insert(proc, id);
			}
		}
		staged.entries.insert(id, entry);
		staged.own.entry((type_id, type_fields::PROCS)).or_default().push(id);

		let mut paths = vec![];
		for &proc in relinked.iter().filter(|_| new.declared) {
			let Some(path) = staged.entry(proc).map(|e| e.0[ProcEntryWords::PATH]) else {
				continue;
			};
			let path = String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(path)) });
			if let Some(at) = path.rfind("/proc/") {
				let renamed = new_string(&format!("{}/{}", &path[..at], &path[at + "/proc/".len()..])).map_err(fail)?;
				match staged.entries.get_mut(&proc) {
					Some(e) => {
						e.0[ProcEntryWords::PATH] = renamed.id().index();
						staged.strings.push(renamed);
					}
					None => paths.push((proc, renamed))
				}
			}
		}

		Some(NewProcOnType {
			type_id,
			field: type_fields::PROCS,
			map_entries,
			relinked,
			paths,
			after: None
		})
	};

	Ok(PreparedNewProc {
		entry,
		path,
		basename,
		settings,
		id,
		place: new.code.proc.clone(),
		local_names: new.code.locals.clone(),
		on_type,
		on_world
	})
}

fn add_to_list(list: &mut Vec<u32>, field: usize, proc: u32) {
	if list.contains(&proc) {
		return;
	}
	if field == type_fields::VERBS {
		list.insert(0, proc);
	} else {
		list.push(proc);
	}
}

fn new_verb_on_type(type_path: &str, id: u32, at: usize, entry: &mut ProcEntryWords, staged: &mut StagedProcs) -> Result<NewProcOnType, String> {
	let type_id = find_type(type_path)?;
	let name = entry.0[ProcEntryWords::PATH_BASENAME];

	let own = own_definitions(staged, type_id, type_fields::VERBS, ProcEntryWords::PATH_BASENAME, name)?;
	let below = match at.checked_sub(1).and_then(|below| own.get(below)) {
		Some(&below) => below,
		None => {
			let mut overridden = NONE;
			for t in type_and_ancestors(type_id).into_iter().skip(1) {
				if let Some(&newest) = own_definitions(staged, t, type_fields::VERBS, ProcEntryWords::PATH_BASENAME, name)?.last() {
					overridden = newest;
					break;
				}
			}
			overridden
		}
	};
	entry.0[ProcEntryWords::NEXT_OVERRIDE] = below;

	let mut relinked = vec![];
	let after = own.get(at).copied();
	match after {
		Some(above) => relinked.push(above),
		None => {
			for sub in 0..unsafe { runtime_tables::type_count() }? {
				if sub == type_id || !type_and_ancestors(sub).contains(&type_id) {
					continue;
				}
				for proc in staged.own(sub, type_fields::VERBS)? {
					let calls_below = staged
						.entry(proc)
						.is_some_and(|e| e.0[ProcEntryWords::PATH_BASENAME] == name && e.0[ProcEntryWords::NEXT_OVERRIDE] == below);
					if below != NONE && calls_below && !relinked.contains(&proc) {
						relinked.push(proc);
					}
				}
			}
		}
	}

	for &proc in &relinked {
		if let Some(e) = staged.entries.get_mut(&proc) {
			e.0[ProcEntryWords::NEXT_OVERRIDE] = id;
		} else {
			staged.next_override.insert(proc, id);
		}
	}
	staged.entries.insert(id, *entry);
	staged.own.entry((type_id, type_fields::VERBS)).or_default().push(id);
	if let Some(after) = after {
		staged.listed_after.insert(id, after);
	}

	Ok(NewProcOnType {
		type_id,
		field: type_fields::VERBS,
		map_entries: vec![],
		relinked,
		paths: vec![],
		after
	})
}

fn world_keys(entry: &ProcEntryWords) -> Vec<u32> {
	let mut keys = vec![entry.0[ProcEntryWords::NAME]];
	if entry.0[ProcEntryWords::PATH_BASENAME] != keys[0] {
		keys.push(entry.0[ProcEntryWords::PATH_BASENAME]);
	}
	keys
}

fn new_statics(
	code: &ProcReload,
	target_proc: Option<u32>,
	proc_statics: &mut statics::ProcStatics,
	pending: &Pending,
	added: &mut AddedVars
) -> Result<StaticSlots, String> {
	let mut out = HashMap::new();
	for local in &code.statics {
		let name = local.name.as_bytes().to_vec();
		let nth = match &local.scope {
			StaticScope::Proc { nth, .. } => *nth,
			_ => 0
		};
		let existing = target_proc.map_or(statics::SlotLookup::Absent, |proc_id| proc_statics.slot(proc_id, &name, nth));
		match existing {
			statics::SlotLookup::Unresolved { replaceable } if statics::unresolved_needs_refusal(replaceable, local) => {
				return Err(format!("static local {}: cannot find its storage in the running world", local.name));
			}
			statics::SlotLookup::Unresolved { .. } => {}
			statics::SlotLookup::Resolved(id) => {
				if local.constant {
					if let Some(value) = &local.value {
						let (value, text) = owned_value(value, pending).map_err(|e| format!("local const {}: {}", local.name, e))?;
						added.const_values.push((id, value, text));
					}
				}
				out.insert(
					StaticKey {
						scope: local.scope.clone(),
						name
					},
					id
				);
				continue;
			}
			statics::SlotLookup::Absent => {}
		}
		let value = match (&local.value, &local.init) {
			(Some(value), _) => owned_value(value, pending).map_err(|e| format!("static local {}: {}", local.name, e))?,
			(None, Some(_)) => ((0, 0), None),
			(None, None) => return Err(format!("static local {} has no initial value", local.name))
		};
		let id = added.add(new_string(&local.name)?, value);
		if let (None, Some(init)) = (&local.value, &local.init) {
			added.run_once.push(PendingInitializer {
				slot: id,
				name: format!("static local {}", local.name),
				init: (**init).clone(),
				owner_slots: HashMap::new()
			});
		}
		let key = StaticKey {
			scope: local.scope.clone(),
			name: name.clone()
		};
		if let StaticScope::Proc { nth, .. } = local.scope {
			if let Some(proc_id) = target_proc {
				proc_statics.record_owned(proc_id, name.clone(), nth, id);
				added.owned_statics.insert(ProcStaticKey { proc_id, name, nth }, Some(id));
			} else {
				proc_statics.owned_ids.insert(id);
			}
		} else {
			added.statics.insert(key.clone(), id);
		}
		out.insert(key, id);
	}
	Ok(out)
}

pub struct AddedTypes {
	pub allocated: usize,
	pub reset: Vec<u32>
}

pub fn add_types(new_types: &[NewType]) -> Result<AddedTypes, Vec<String>> {
	let mut added = AddedTypes { allocated: 0, reset: vec![] };
	if new_types.is_empty() {
		return Ok(added);
	}
	runtime_tables::available().map_err(|e| vec![format!("hot reload is not supported on this BYOND build: {}", e)])?;
	runtime_tables::types_available().map_err(|e| vec![format!("adding types is not supported on this BYOND build: {}", e)])?;
	code_changed();

	let refused: Vec<String> = {
		let unsettled = UNSETTLED_TYPES.lock().unwrap();
		new_types
			.iter()
			.filter_map(|new| {
				let parent = unsettled.get(&new.path)?;
				(*parent != new.parent).then(|| {
					format!(
						"{}: cannot change the parent of a type added by an earlier failed reload. Revert the parent change, or rebuild the .dmb \
						 and restart the world",
						new.path
					)
				})
			})
			.collect()
	};
	if !refused.is_empty() {
		return Err(refused);
	}

	for new in new_types {
		let unsettled = UNSETTLED_TYPES.lock().unwrap().contains_key(&new.path);
		let done = if unsettled {
			add_type_again(new).map(|id| added.reset.push(id))
		} else if find_type(&new.path).is_ok() {
			continue;
		} else {
			added.allocated += 1;
			add_type(new)
		};
		done.map_err(|e| vec![format!("{}: {}", new.path, e)])?;
		UNSETTLED_TYPES.lock().unwrap().insert(new.path.clone(), new.parent.clone());
	}
	Ok(added)
}

static UNSETTLED_TYPES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

static TEXT2PATH_STALE_REPORTED: AtomicBool = AtomicBool::new(false);

fn is_mob_type(type_id: u32) -> bool {
	unsafe { runtime_tables::set_mob_type(type_id, |_| ()) }.is_ok()
}

fn mob_writes_fit(type_id: u32, writes: &[BuiltinWrite]) -> Result<(), String> {
	let mob_only = writes.iter().find_map(|write| match write {
		BuiltinWrite::Mob { var, .. } => Some(*var),
		BuiltinWrite::Text {
			place: TextPlace::MobKey, ..
		} => Some("key"),
		_ => None
	});
	match mob_only {
		Some(var) if !is_mob_type(type_id) => Err(format!("{}: built-in variable exists only on mob types", var)),
		_ => Ok(())
	}
}

fn new_type_writes(new: &NewType) -> Result<Vec<BuiltinWrite>, String> {
	let mut writes = vec![];
	for (field, value) in &new.fields {
		writes.extend(builtin_writes(field, value).map_err(|e| format!("{}: {}", field, e))?);
	}
	Ok(writes)
}

fn add_type(new: &NewType) -> Result<(), String> {
	let parent = find_type(&new.parent)?;
	let writes = new_type_writes(new)?;
	mob_writes_fit(parent, &writes)?;
	let id = unsafe { runtime_tables::add_type(parent, leaked_string(&new.path)?) }?;
	let table = unsafe { runtime_tables::misc_words(runtime_tables::type_field(id, type_fields::VAR_TABLE)?) }.unwrap_or_default();
	hold_table_strings(&[(id, table)], &[]);
	for place in TEXT_PLACES {
		if let Ok(TypeString::Made(text)) = type_string(parent, place) {
			set_type_string(id, place, TypeString::Made(text))?;
		}
	}
	for name in listed_held_by(parent) {
		inherit_listed(id, parent, name);
	}
	write_builtins(id, writes)
}

fn add_type_again(new: &NewType) -> Result<u32, String> {
	use runtime_tables::{set_type_field, type_field};
	let (type_id, parent) = (find_type(&new.path)?, find_type(&new.parent)?);
	let writes = new_type_writes(new)?;
	mob_writes_fit(type_id, &writes)?;
	reparent::inherit_all_builtins(type_id, parent)?;
	for field in [type_fields::VAR_TABLE, type_fields::DECLARED_VARS] {
		let shared = unsafe { type_field(parent, field) }?;
		if shared != NONE {
			unsafe { raw_types::misc::add_ref(&raw_types::misc::MiscId::from_raw(shared)) };
		}
		unsafe { set_type_field(type_id, field, shared) }?;
	}
	unsafe { set_type_field(type_id, type_fields::INIT_PROC, type_field(parent, type_fields::INIT_PROC)?) }?;
	let table = unsafe { runtime_tables::misc_words(type_field(type_id, type_fields::VAR_TABLE)?) }.unwrap_or_default();
	hold_table_strings(&[(type_id, table)], &[]);
	write_builtins(type_id, writes)?;
	unsafe { runtime_tables::forget_type_appearance(type_id) }?;
	Ok(type_id)
}

static TYPE_STRINGS: Mutex<BTreeMap<(u32, TextPlace), u32>> = Mutex::new(BTreeMap::new());

static TABLE_STRINGS: Mutex<BTreeMap<(u32, u32), u32>> = Mutex::new(BTreeMap::new());

fn hold_table_strings(tables: &[(u32, Vec<u32>)], made: &[StringRef]) {
	let string = raw_types::values::ValueTag::String.0 as u32;
	let mut held = TABLE_STRINGS.lock().unwrap();
	let known: HashSet<u32> = held.values().copied().chain(made.iter().map(|text| text.id().index())).collect();
	let mut released = vec![];
	for (type_id, table) in tables {
		let now: BTreeMap<u32, u32> = (table.as_chunks::<4>().0.iter())
			.filter(|&&[_, _, tag, id]| tag == string && known.contains(&id))
			.map(|&[name, _, _, id]| (name, id))
			.collect();
		let before: Vec<(u32, u32)> = (held.range((*type_id, 0)..=(*type_id, u32::MAX)))
			.map(|(&(_, name), &id)| (name, id))
			.collect();
		for (name, id) in before {
			if now.get(&name) != Some(&id) {
				held.remove(&(*type_id, name));
				released.push(id);
			}
		}
		for (name, id) in now {
			if held.insert((*type_id, name), id).is_none() {
				std::mem::forget(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) });
			}
		}
	}
	drop(held);
	released.into_iter().for_each(release_string);
}

static LISTED_STRINGS: Mutex<BTreeMap<(u32, u32), Option<u32>>> = Mutex::new(BTreeMap::new());

fn hold_listed(type_id: u32, name: u32, text: Option<Option<u32>>) {
	let mut held = LISTED_STRINGS.lock().unwrap();
	let released = match text {
		Some(text) => held.insert((type_id, name), text),
		None => held.remove(&(type_id, name))
	};
	drop(held);
	if let Some(text) = released {
		std::iter::once(name).chain(text).for_each(release_string);
	}
}

fn inherit_listed(type_id: u32, from: u32, name: u32) {
	let text = LISTED_STRINGS.lock().unwrap().get(&(from, name)).copied();
	if let Some(text) = text {
		for id in std::iter::once(name).chain(text) {
			std::mem::forget(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) });
		}
	}
	hold_listed(type_id, name, text);
}

fn listed_held_by(type_id: u32) -> Vec<u32> {
	(LISTED_STRINGS.lock().unwrap().range((type_id, 0)..=(type_id, u32::MAX)))
		.map(|(&(_, name), _)| name)
		.collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum TextPlace {
	Field(usize),
	MobKey
}

const TEXT_PLACES: [TextPlace; 7] = [
	TextPlace::Field(type_fields::NAME),
	TextPlace::Field(type_fields::DESC),
	TextPlace::Field(type_fields::ICON_STATE),
	TextPlace::Field(type_fields::TEXT),
	TextPlace::Field(type_fields::MAPTEXT),
	TextPlace::Field(type_fields::SUFFIX),
	TextPlace::MobKey
];

#[derive(Clone, Debug)]
enum TypeString {
	Built(u32),
	Made(StringRef)
}

fn made_string(text: &str) -> Result<TypeString, String> {
	crate::byond()
		.string_ref(text)
		.map(TypeString::Made)
		.map_err(|_| format!("could not create string {}", text))
}

fn type_string(type_id: u32, place: TextPlace) -> Result<TypeString, String> {
	let id = match place {
		TextPlace::Field(offset) => unsafe { runtime_tables::type_field(type_id, offset) }?,
		TextPlace::MobKey => {
			let mut key = NONE;
			unsafe { runtime_tables::set_mob_type(type_id, |mob| key = mob.key) }?;
			key
		}
	};
	if TYPE_STRINGS.lock().unwrap().get(&(type_id, place)) == Some(&id) {
		Ok(TypeString::Made(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) }))
	} else {
		Ok(TypeString::Built(id))
	}
}

fn set_type_string(type_id: u32, place: TextPlace, string: TypeString) -> Result<(), String> {
	let id = match &string {
		TypeString::Built(id) => *id,
		TypeString::Made(text) => text.id().index()
	};
	match place {
		TextPlace::Field(offset) => unsafe { runtime_tables::set_type_field(type_id, offset, id) }?,
		TextPlace::MobKey => unsafe { runtime_tables::set_mob_type(type_id, |mob| mob.key = id) }?
	}
	let mut held = TYPE_STRINGS.lock().unwrap();
	let released = match string {
		TypeString::Built(_) => held.remove(&(type_id, place)),
		TypeString::Made(text) => {
			std::mem::forget(text);
			held.insert((type_id, place), id)
		}
	};
	drop(held);
	if let Some(released) = released {
		release_string(released);
	}
	Ok(())
}

#[derive(Clone, Debug)]
enum BuiltinWrite {
	Word {
		offset: usize,
		word: u32
	},
	Text {
		place: TextPlace,
		text: TypeString
	},
	Half {
		offset: usize,
		half: u16
	},
	Byte {
		offset: usize,
		byte: u8
	},
	Bits {
		offset: usize,
		mask: u32,
		bits: u32
	},
	Listed {
		name: StringRef,
		words: Vec<u32>,
		text: Option<StringRef>
	},
	Mob {
		var: &'static str,
		value: u32
	}
}

fn builtin_writes(var: &str, value: &ConstValue) -> Result<Vec<BuiltinWrite>, String> {
	use BuiltinWrite::*;
	let number = || match value {
		ConstValue::Number(n) => Ok(*n),
		ConstValue::Null => Ok(0.0),
		_ => Err("expected a number".to_owned())
	};
	let string = || match value {
		ConstValue::Null => Ok(TypeString::Built(NONE)),
		ConstValue::String(text) => made_string(text),
		_ => Err("expected text".to_owned())
	};
	let bits = |offset: usize, mask: u32, on: bool| Bits {
		offset,
		mask,
		bits: if on { mask } else { 0 }
	};
	Ok(match var {
		"name" => vec![Text {
			place: TextPlace::Field(type_fields::NAME),
			text: string()?
		}],
		"desc" => vec![Text {
			place: TextPlace::Field(type_fields::DESC),
			text: string()?
		}],
		"icon_state" => vec![Text {
			place: TextPlace::Field(type_fields::ICON_STATE),
			text: string()?
		}],
		"text" => vec![Text {
			place: TextPlace::Field(type_fields::TEXT),
			text: string()?
		}],
		"suffix" => vec![Text {
			place: TextPlace::Field(type_fields::SUFFIX),
			text: string()?
		}],
		"maptext" => vec![Text {
			place: TextPlace::Field(type_fields::MAPTEXT),
			text: string()?
		}],
		"icon" => vec![Word {
			offset: type_fields::ICON,
			word: match value {
				ConstValue::Null => NONE,
				ConstValue::Resource(file) => AssembleEnv::resource_index(file).ok_or_else(|| format!("could not find file {}", file))?,
				_ => return Err("expected a resource file".to_owned())
			}
		}],
		"layer" => vec![Word {
			offset: type_fields::LAYER,
			word: number()?.to_bits()
		}],
		"dir" => vec![Byte {
			offset: type_fields::DIR,
			byte: number()? as u8
		}],
		"maptext_x" => vec![Half {
			offset: type_fields::MAPTEXT_X,
			half: number()? as i16 as u16
		}],
		"maptext_y" => vec![Half {
			offset: type_fields::MAPTEXT_Y,
			half: number()? as i16 as u16
		}],
		"maptext_width" => vec![Half {
			offset: type_fields::MAPTEXT_WIDTH,
			half: number()? as u16
		}],
		"maptext_height" => vec![Half {
			offset: type_fields::MAPTEXT_HEIGHT,
			half: number()? as u16
		}],
		"opacity" => vec![bits(type_fields::FLAGS, 0x1, number()? != 0.0)],
		"density" => vec![bits(type_fields::FLAGS, 0x2, number()? != 0.0)],
		"mouse_drop_zone" => vec![bits(type_fields::FLAGS, 0x100, number()? != 0.0)],
		"gender" => {
			let gender = match value {
				ConstValue::String(g) if g == "neuter" => 0,
				ConstValue::String(g) if g == "male" => 1,
				ConstValue::String(g) if g == "female" => 2,
				ConstValue::String(g) if g == "plural" => 3,
				_ => return Err("must be \"neuter\", \"male\", \"female\", or \"plural\"".to_owned())
			};
			vec![Bits {
				offset: type_fields::FLAGS,
				mask: 0xC0,
				bits: gender << 6
			}]
		}
		"mouse_opacity" => vec![Bits {
			offset: type_fields::FLAGS,
			mask: 0x3000,
			bits: ((number()? as i32 - 1) as u32 & 3) << 12
		}],
		"animate_movement" => {
			let bits = match number()? as i32 {
				0 => 0xC400,
				1 => 0,
				2 => 0x4000,
				3 | -1 => 0x8000,
				_ => return Err("must be -1, 0, 1, 2, or 3".to_owned())
			};
			vec![Bits {
				offset: type_fields::FLAGS,
				mask: 0xC400,
				bits
			}]
		}
		"appearance_flags" => {
			let flags = number()? as u32;
			if flags >= 1 << 12 {
				return Err("exceeds BYOND's maximum of 4095".to_owned());
			}
			vec![
				Bits {
					offset: type_fields::FLAGS,
					mask: 0x7FF << 21,
					bits: (flags & 0x7FF) << 21
				},
				Bits {
					offset: type_fields::FLAGS_HIGH,
					mask: 1,
					bits: flags >> 11
				},
			]
		}
		"alpha"
		| "blend_mode"
		| "color"
		| "invisibility"
		| "infra_luminosity"
		| "luminosity"
		| "pixel_x"
		| "pixel_y"
		| "pixel_w"
		| "pixel_z"
		| "plane"
		| "render_source"
		| "render_target"
		| "bound_x"
		| "bound_y"
		| "bound_width"
		| "bound_height"
		| "step_size"
		| "step_x"
		| "step_y"
		| "glide_size"
		| "screen_loc"
		| "vis_flags"
		| "mouse_drag_pointer"
		| "mouse_drop_pointer"
		| "mouse_over_pointer"
		| "override"
		| "icon_w"
		| "icon_z"
		| "bounds"
		| "fps"
		| "view"
		| "perspective"
		| "tick_lag"
		| "default_verb_category"
		| "edge_limit"
		| "mouse_pointer_icon" => {
			let text = match value {
				ConstValue::String(text) => Some(crate::byond().string_ref(text).map_err(|_| format!("could not create string {}", text))?),
				_ => None
			};
			let (tag, data) = match &text {
				Some(text) => (u32::from(raw_types::values::ValueTag::String.0), text.id().index()),
				None => const_value(value, &Pending::default())?
			};
			let words = if tag == raw_types::values::ValueTag::Number {
				vec![tag, data >> 16, data & 0xFFFF]
			} else {
				vec![tag | ((data & 0xFF_0000) >> 8), data & 0xFFFF]
			};
			let name = crate::byond().string_ref(var).map_err(|_| format!("could not create string {}", var))?;
			vec![Listed { name, words, text }]
		}
		"key" => vec![Text {
			place: TextPlace::MobKey,
			text: string()?
		}],
		"sight" => vec![Mob {
			var: "sight",
			value: number()? as u32
		}],
		"see_in_dark" => vec![Mob {
			var: "see_in_dark",
			value: number()? as u32
		}],
		"see_invisible" => vec![Mob {
			var: "see_invisible",
			value: number()? as u32
		}],
		_ => return Err("built-in variable cannot be changed by hot reload".to_owned())
	})
}

fn listed_entry_len(list: &[u32], at: usize) -> usize {
	if list.get(at + 1).is_some_and(|tag| tag & 0xFF == raw_types::values::ValueTag::Number) {
		4
	} else {
		3
	}
}

fn write_builtins(type_id: u32, writes: Vec<BuiltinWrite>) -> Result<(), String> {
	use runtime_tables::{set_type_byte, set_type_field, set_type_half, type_field};
	for write in writes {
		match write {
			BuiltinWrite::Word { offset, word } => unsafe { set_type_field(type_id, offset, word) }?,
			BuiltinWrite::Text { place, text } => set_type_string(type_id, place, text)?,
			BuiltinWrite::Half { offset, half } => unsafe { set_type_half(type_id, offset, half) }?,
			BuiltinWrite::Byte { offset, byte } => unsafe { set_type_byte(type_id, offset, byte) }?,
			BuiltinWrite::Bits { offset, mask, bits } => {
				let word = unsafe { type_field(type_id, offset) }?;
				unsafe { set_type_field(type_id, offset, (word & !mask) | bits) }?;
			}
			BuiltinWrite::Listed { name, words: value, text } => {
				let name_id = name.id().index();
				let list = unsafe { runtime_tables::misc_words(type_field(type_id, type_fields::BUILTIN_VALUES)?) }.unwrap_or_default();
				let mut words = vec![];
				let mut at = 0;
				while at < list.len() {
					let len = listed_entry_len(&list, at);
					let entry = &list[at..(at + len).min(list.len())];
					if entry[0] != name_id {
						words.extend_from_slice(entry);
					}
					at += len;
				}
				words.push(name_id);
				words.extend_from_slice(&value);
				unsafe { set_type_field(type_id, type_fields::BUILTIN_VALUES, runtime_tables::intern_misc(&words)?) }?;
				let text_id = text.as_ref().map(|text| text.id().index());
				std::mem::forget(name);
				std::mem::forget(text);
				hold_listed(type_id, name_id, Some(text_id));
			}
			BuiltinWrite::Mob { var, value } => unsafe {
				runtime_tables::set_mob_type(type_id, |mob| match var {
					"sight" => mob.sight = value,
					"see_in_dark" => mob.see_in_dark = value as u8,
					_ => mob.see_invisible = value as u8
				})
			}?
		}
	}
	Ok(())
}

fn const_value(value: &ConstValue, pending: &Pending) -> Result<(u32, u32), String> {
	use raw_types::values::ValueTag;
	Ok(match value {
		ConstValue::Null => (0, 0),
		ConstValue::Number(n) => (u32::from(ValueTag::Number.0), n.to_bits()),
		ConstValue::String(text) => (u32::from(ValueTag::String.0), leaked_string(text)?),
		ConstValue::Path(path) => match pending.proc_named(path) {
			Named::Proc(id) => (u32::from(ValueTag::ProcRef.0), id),
			Named::Unchanged => {
				let (tag, data) = AssembleEnv::type_of(path).ok_or_else(|| format!("type {} not found in the running world", path))?;
				(u32::from(tag), data)
			}
			Named::Removed => {
				let (tag, data) = removed_path_type(path).ok_or_else(|| removed_proc(path))?;
				(u32::from(tag), data)
			}
		},
		ConstValue::Resource(file) => (
			u32::from(ValueTag::Resource.0),
			AssembleEnv::resource_index(file).ok_or_else(|| format!("could not find file {}", file))?
		)
	})
}

fn owned_value(value: &ConstValue, pending: &Pending) -> Result<((u32, u32), Option<StringRef>), String> {
	match value {
		ConstValue::String(text) => {
			let text = new_string(text)?;
			Ok(((raw_types::values::ValueTag::String.0 as u32, text.id().index()), Some(text)))
		}
		value => Ok((const_value(value, pending)?, None))
	}
}

fn release_string(id: u32) {
	unsafe {
		raw_types::funcs::dec_ref_count(raw_types::values::Value {
			tag: raw_types::values::ValueTag::String,
			data: raw_types::values::ValueData { id }
		});
	}
}

#[cfg(feature = "test-commands")]
pub fn string_references(text: &str) -> Result<u32, String> {
	let string = crate::byond().string_ref(text).map_err(|e| e.message().to_owned())?;
	let mut entry = std::ptr::null_mut();
	unsafe {
		if raw_types::funcs::get_string_table_entry(&mut entry, string.id()) != 1 || entry.is_null() {
			return Err(format!("no string table entry for {}", text));
		}
		Ok((*entry).ref_count - 1)
	}
}

#[cfg(feature = "test-commands")]
pub fn locals_references(path: &str) -> Result<(u32, u16, u32), String> {
	let proc = crate::byond().proc(path).ok_or_else(|| format!("proc not found: {}", path))?;
	let id = unsafe { runtime_tables::proc_entry(proc.id()) }
		.ok_or_else(|| format!("could not read proc table entry for {}", path))?
		.0[ProcEntryWords::LOCALS];
	let (count, references) = misc_references(id).ok_or_else(|| format!("{} has no locals table", path))?;
	Ok((id, count, references))
}

#[cfg(feature = "test-commands")]
pub fn proc_entry_words(path: &str) -> Result<String, String> {
	const SETTINGS_BYTES: u32 = 0x00FF_FFFF;
	let proc = crate::byond().proc(path).ok_or_else(|| format!("proc not found: {}", path))?;
	let words = unsafe { runtime_tables::proc_entry(proc.id()) }
		.ok_or_else(|| format!("could not read proc table entry for {}", path))?
		.0;
	let text = |word: usize| match words[word] {
		NONE => "-".to_owned(),
		id => format!("{:?}", String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) }))
	};
	Ok(format!(
		"flags={:#x} settings={:#x} locals={} params={} next={} name={} desc={} category={} basename={}",
		words[ProcEntryWords::FLAGS],
		words[ProcEntryWords::SETTINGS] & SETTINGS_BYTES,
		words[ProcEntryWords::LOCALS],
		words[ProcEntryWords::PARAMETERS],
		words[ProcEntryWords::NEXT_OVERRIDE],
		text(ProcEntryWords::NAME),
		text(ProcEntryWords::DESC),
		text(ProcEntryWords::CATEGORY),
		text(ProcEntryWords::PATH_BASENAME)
	))
}

#[cfg(feature = "test-commands")]
pub fn bounds_block_words(path: &str) -> Result<[u32; 5], String> {
	let type_id = find_type(path)?;
	let mut words = [0u32; 5];
	for (i, word) in words.iter_mut().enumerate() {
		*word = unsafe { runtime_tables::type_field(type_id, 0x40 + i * 4) }?;
	}
	Ok(words)
}

#[cfg(feature = "test-commands")]
pub fn in_list_values(path: &str, param: &str) -> Result<Vec<String>, String> {
	let proc = crate::byond().proc(path).ok_or_else(|| format!("proc not found: {}", path))?;
	let entry = unsafe { runtime_tables::proc_entry(proc.id()) }.ok_or_else(|| format!("could not read proc table entry for {}", path))?;
	let words = unsafe { runtime_tables::misc_words(entry.0[ProcEntryWords::PARAMETERS]) }.ok_or_else(|| format!("{} has no parameters", path))?;
	let in_list = words
		.chunks(4)
		.find(|words| {
			words.len() == 4
				&& raw_types::strings::variable_name(crate::byond(), raw_types::strings::VariableId(words[2]))
					.is_some_and(|name| unsafe { name.as_bytes() } == param.as_bytes())
		})
		.map(|words| words[1])
		.ok_or_else(|| format!("{} has no parameter {}", path, param))?;
	if in_list & 0xFF != ChoiceSource::List.word() {
		return Err(format!("parameter {}'s `in` list is built-in", param));
	}
	let id = *unsafe { runtime_tables::in_list_procs() }?
		.get((in_list >> 8) as usize)
		.ok_or_else(|| format!("parameter {}'s `in` list is not in the table", param))?;
	let mut returned = crate::byond().null().raw();
	let world = crate::WorldWatch::start();
	let value = unsafe {
		let null = crate::byond().null().raw();
		if raw_types::funcs::call_proc_by_id(
			&mut returned,
			null,
			raw_types::funcs::PROC_TYPE_DIRECT_CALL,
			raw_types::procs::ProcId::new(id),
			0,
			null,
			std::ptr::null(),
			0,
			0,
			0
		) != 1
		{
			return Err(format!("parameter {}'s `in` list failed", param));
		}
		world.stop_if_ended();
		auxtools::Value::from_raw_owned(returned)
	};
	let list = auxtools::List::from_value(&value).map_err(|e| e.message().to_owned())?;
	list.iter()
		.map(|item| item.to_string_lossy().map_err(|e| e.message().to_owned()))
		.collect()
}

#[cfg(feature = "test-commands")]
pub fn declared_references(path: &str) -> Result<(u32, u32), String> {
	let id = unsafe { runtime_tables::type_field(find_type(path)?, type_fields::DECLARED_VARS) }?;
	let (_, references) = misc_references(id).ok_or_else(|| format!("{} has no declared variables", path))?;
	Ok((id, references))
}

#[cfg(feature = "test-commands")]
fn misc_references(id: u32) -> Option<(u16, u32)> {
	let mut entry = std::ptr::null_mut();
	unsafe {
		if raw_types::funcs::get_misc_by_id(&mut entry, raw_types::misc::MiscId::from_raw(id)) != 1 || entry.is_null() {
			return None;
		}
		Some((*(entry as *const u16), *((entry as *const u8).add(4) as *const u32)))
	}
}

fn new_string(text: &str) -> Result<StringRef, String> {
	crate::byond().string_ref(text).map_err(|_| format!("could not create string {}", text))
}

fn leaked_string(text: &str) -> Result<u32, String> {
	let string = new_string(text)?;
	let id = string.id().index();
	std::mem::forget(string);
	Ok(id)
}

fn prepare_new_var(
	new: &NewVar,
	added: &mut AddedVars,
	type_vars: &mut TypeVars,
	pending: &mut Pending,
	warnings: &mut Vec<String>
) -> Result<(), String> {
	let fail = |e: String| format!("{}/var/{}: {}", new.type_path, new.var, e);

	if !new.type_path.is_empty() {
		let type_id = find_type(&new.type_path).map_err(fail)?;
		let name = new_string(&new.var).map_err(fail)?;
		let declared = type_vars.declared(type_id).map_err(fail)?.clone();
		if let Some(pair) = declared.chunks(2).find(|pair| type_vars.name_of(pair[0]) == name.id().index()) {
			if pair[1] != new.flags {
				return Err(fail(
					"the running world already declares this variable with different static, const, or tmp modifiers. Rebuild to change them"
						.to_owned()
				));
			}
			if new.flags & var_flags::STATIC != 0 {
				pending.globals.insert(
					StaticKey {
						scope: StaticScope::of_type(&new.type_path),
						name: new.var.as_bytes().to_vec()
					},
					pair[0]
				);
			}
			warnings.push(format!(
				"{}: variable {} keeps its existing declaration in the running world. Existing static values do not change",
				new.type_path, new.var
			));
			return Ok(());
		}
	}

	let id = added.next_id();
	let (value, text) = owned_value(&new.value, pending).map_err(fail)?;
	let name_ref = new_string(&new.var).map_err(fail)?;
	let name = name_ref.id().index();
	type_vars.new_names.insert(id, name);
	if let Some(init) = &new.init {
		added.run_once.push(PendingInitializer {
			slot: id,
			name: format!("{}/var/{}", new.type_path, new.var),
			init: (**init).clone(),
			owner_slots: HashMap::new()
		});
	}

	if !new.type_path.is_empty() {
		let type_id = find_type(&new.type_path).map_err(fail)?;
		let moved_from = new
			.moved_from
			.iter()
			.map(|path| find_type(path))
			.collect::<Result<Vec<u32>, String>>()
			.map_err(fail)?;
		let mut kept = vec![];
		for sub in type_vars.subtree(type_id).map_err(fail)? {
			let declared = type_vars.declared(sub).map_err(fail)?.clone();
			let names: Vec<u32> = declared.chunks(2).map(|pair| type_vars.name_of(pair[0])).collect();
			match names.binary_search(&name) {
				Ok(_) if type_and_ancestors(sub).iter().any(|t| moved_from.contains(t)) => {
					kept.push(sub);
					continue;
				}
				Ok(_) => return Err(fail(format!("{} already has a variable with this name", type_path(sub)))),
				Err(at) => {
					type_vars.declared(sub).map_err(fail)?.splice(at * 2..at * 2, [id, new.flags]);
				}
			}

			if new.flags & var_flags::STATIC == 0 {
				let table = type_vars.table(sub).map_err(fail)?;
				let at = table.chunks(4).position(|entry| entry[0] >= name).unwrap_or(table.len() / 4);
				if table.get(at * 4) == Some(&name) {
					return Err(fail(format!("{} already has a variable with this name", type_path(sub))));
				}
				table.splice(at * 4..at * 4, [name, id, value.0, value.1]);
			}
		}
		if let Some(warning) = moved_var_warning(&new.type_path, &new.var, &kept) {
			warnings.push(warning);
		}
	}

	if new.type_path.is_empty() || new.flags & var_flags::STATIC != 0 {
		pending.globals.insert(
			StaticKey {
				scope: StaticScope::of_type(&new.type_path),
				name: new.var.as_bytes().to_vec()
			},
			id
		);
	}

	added.vars.push(PreparedNewVar {
		id,
		name: name_ref,
		value,
		text
	});
	Ok(())
}

fn moved_var_warning(declaring: &str, var: &str, kept: &[u32]) -> Option<String> {
	let tops: Vec<String> = kept
		.iter()
		.filter(|&&t| !type_and_ancestors(t).iter().skip(1).any(|a| kept.contains(a)))
		.map(|&t| type_path(t))
		.collect();
	if tops.is_empty() {
		return None;
	}
	let (they, them) = if tops.len() == 1 { ("its", "it") } else { ("their", "them") };
	Some(format!(
		"{}: variable {} moved here. In the running world, {} and {} subtypes keep their declarations and values. Rebuild to give {} the new \
		 declaration",
		declaring,
		var,
		tops.join(", "),
		they,
		them
	))
}

fn prepare_redeclared(
	var: &Redeclared,
	added: &mut AddedVars,
	type_vars: &mut TypeVars,
	world_globals: &mut WorldGlobals,
	pending: &mut Pending,
	global_values: &mut Vec<(u32, (u32, u32), Option<StringRef>)>
) -> Result<(), String> {
	let fail = |e: String| format!("{}/var/{}: {}", var.type_path, var.var, e);

	if var.type_path.is_empty() {
		let id = match world_globals.global_slot(var.var.as_bytes()) {
			GlobalSlot::Found(id) => id,
			GlobalSlot::Missing => return Err(fail("expected one matching runtime variable, found 0".to_owned())),
			GlobalSlot::Ambiguous(slots) => return Err(fail(format!("expected one matching runtime variable, found {}", slots)))
		};
		if let Some(init) = &var.init {
			added.run_once.push(PendingInitializer {
				slot: id,
				name: format!("/var/{}", var.var),
				init: (**init).clone(),
				owner_slots: HashMap::new()
			});
		} else if let Some(value) = &var.value {
			let (value, text) = owned_value(value, pending).map_err(fail)?;
			global_values.push((id, value, text));
		}
		return Ok(());
	}

	let type_id = find_type(&var.type_path).map_err(fail)?;
	let name_string = new_string(&var.var).map_err(fail)?;
	let name = name_string.id().index();
	let declared = type_vars.declared(type_id).map_err(fail)?.clone();
	let id = declared
		.chunks(2)
		.map(|pair| pair[0])
		.find(|&id| type_vars.name_of(id) == name)
		.ok_or_else(|| fail("variable not found in the running world".to_owned()))?;

	for sub in type_vars.subtree(type_id).map_err(fail)? {
		if let Some(pair) = type_vars.declared(sub).map_err(fail)?.chunks_mut(2).find(|pair| pair[0] == id) {
			pair[1] = var.flags;
		}
		let table = type_vars.table(sub).map_err(fail)?;
		let at = table.chunks(4).position(|entry| entry[0] >= name).unwrap_or(table.len() / 4);
		let there = table.get(at * 4) == Some(&name);
		if var.flags & var_flags::STATIC != 0 {
			if there {
				table.drain(at * 4..at * 4 + 4);
			}
		} else if !there {
			table.splice(at * 4..at * 4, [name, id, 0, 0]);
		}
	}

	if var.flags & var_flags::STATIC != 0 {
		pending.globals.insert(
			StaticKey {
				scope: StaticScope::of_type(&var.type_path),
				name: var.var.as_bytes().to_vec()
			},
			id
		);
		if let Some(init) = &var.init {
			added.run_once.push(PendingInitializer {
				slot: id,
				name: format!("{}/var/{}", var.type_path, var.var),
				init: (**init).clone(),
				owner_slots: HashMap::new()
			});
		} else if let Some(value) = &var.value {
			let (value, text) = owned_value(value, pending).map_err(fail)?;
			global_values.push((id, value, text));
		}
	}
	Ok(())
}

fn prepare_var_default(
	default: &VarDefault,
	pending: &Pending,
	type_vars: &mut TypeVars,
	added: &mut AddedVars,
	strings: &mut Vec<StringRef>
) -> Result<(), String> {
	let fail = |e: String| format!("variable {}: {}", default.var, e);

	let value = match &default.value {
		ConstValue::String(text) => {
			let string = crate::byond()
				.string_ref(text)
				.map_err(|_| fail(format!("could not create string {}", text)))?;
			let id = string.id().index();
			strings.push(string);
			(raw_types::values::ValueTag::String.0 as u32, id)
		}
		value => const_value(value, pending).map_err(fail)?
	};
	let key = crate::byond()
		.string_ref(&default.var)
		.map_err(|_| fail("could not create name string".to_owned()))?
		.id()
		.index();

	for path in &default.types {
		let type_id = find_type(path).map_err(fail)?;
		let table = type_vars.table(type_id).map_err(fail)?;
		match table.chunks_mut(4).find(|entry| entry[0] == key) {
			Some(entry) => {
				entry[2] = value.0;
				entry[3] = value.1;
			}
			None if inherit::builtin_in_table(type_id, &default.var) => {
				let id = match variable_ids(default.var.as_bytes()).first() {
					Some(&id) => id,
					None => added.add(new_string(&default.var).map_err(fail)?, ((0, 0), None))
				};
				let at = table.chunks(4).position(|entry| entry[0] > key).unwrap_or(table.len() / 4);
				table.splice(at * 4..at * 4, [key, id, value.0, value.1]);
			}
			None => return Err(fail(format!("variable not found on runtime type {}", path)))
		}
	}
	Ok(())
}

pub struct Appended {
	prepared: Prepared,
	procs_before: u32,
	init_procs: Vec<u32>,
	added: Added
}

#[derive(Default)]
struct Added {
	vars: usize,
	procs: usize,
	prefabs: usize,
	in_lists: usize
}

impl Added {
	fn unused(&self) -> Option<String> {
		let counted = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{} {}", n, if n == 1 { one } else { many }));
		let parts: Vec<String> = [
			counted(self.vars, "variable", "variables"),
			counted(self.procs, "proc", "procs"),
			counted(self.prefabs, "prefab", "prefabs"),
			counted(self.in_lists, "`in` list", "`in` lists")
		]
		.into_iter()
		.flatten()
		.collect();
		(!parts.is_empty()).then(|| format!("new entries remain allocated but unused: {}", parts.join(", ")))
	}
}

impl Appended {
	pub fn unused(&self) -> Option<String> {
		self.added.unused()
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "test-commands"), allow(dead_code))]
pub enum FailAt {
	Append,
	Change,
	Copy
}

#[cfg(feature = "test-commands")]
static FAIL_NEXT: Mutex<Option<FailAt>> = Mutex::new(None);

#[cfg(feature = "test-commands")]
pub fn fail_next(at: FailAt) {
	*FAIL_NEXT.lock().unwrap() = Some(at);
}

#[cfg_attr(not(feature = "test-commands"), allow(clippy::missing_const_for_fn))]
fn failing(at: FailAt) -> Result<(), String> {
	#[cfg(feature = "test-commands")]
	if FAIL_NEXT.lock().unwrap().take_if(|next| *next == at).is_some() {
		return Err("requested by #fail-reload".to_owned());
	}
	let _ = at;
	Ok(())
}

pub fn append(mut prepared: Prepared) -> Result<Appended, Vec<String>> {
	let mut added = Added::default();
	let procs_before = unsafe { runtime_tables::proc_count() };
	let appended = append_entries(&prepared, &mut added);
	added.procs = (unsafe { runtime_tables::proc_count() } - procs_before) as usize;
	if appended.is_ok() || added.procs > 0 {
		std::mem::take(&mut prepared.code_strings).keep_for_world();
	}
	match appended {
		Ok(init_procs) => Ok(Appended {
			prepared,
			procs_before,
			init_procs,
			added
		}),
		Err(e) => Err(std::iter::once(e).chain(added.unused()).collect())
	}
}

fn append_entries(prepared: &Prepared, added: &mut Added) -> Result<Vec<u32>, String> {
	for new in &prepared.new_vars {
		let id = unsafe { runtime_tables::add_variable(new.name.id().index(), new.value.0 as u8, new.value.1) }
			.map_err(|e| format!("could not add variable: {}", e))?;
		std::mem::forget(new.name.clone());
		std::mem::forget(new.text.clone());
		added.vars += 1;
		if id != new.id {
			return Err(format!("new variable ID mismatch: got {}, expected {}", id, new.id));
		}
	}
	for new in &prepared.new_procs {
		let id = failing(FailAt::Append)
			.and_then(|()| unsafe { runtime_tables::append_proc(&new.entry) })
			.map_err(|e| format!("could not add proc: {}", e))?;
		reference_empty_tables(&new.entry);
		let mut held = PROC_STRINGS.lock().unwrap();
		held.insert((id.index(), ProcEntryWords::PATH), new.path.id().index());
		for setting in new.settings.iter().filter(|setting| setting.made.is_some()) {
			held.insert((id.index(), setting.word), setting.value);
		}
		drop(held);
		std::mem::forget(new.basename.clone());
		if id.index() != new.id {
			return Err(format!("new proc ID mismatch: got {}, expected {}", id.index(), new.id));
		}
	}
	for (expected, instance, entry, path) in &prepared.instances {
		let fail = |e: String| format!("could not add prefab: {}", e);
		let init = unsafe { runtime_tables::add_proc(entry) }.map_err(fail)?;
		reference_empty_tables(entry);
		std::mem::forget(path.clone());
		let id = unsafe {
			runtime_tables::add_instance(runtime_tables::Instance {
				init: init.index(),
				..*instance
			})
		}
		.map_err(fail)?;
		added.prefabs += 1;
		if id != *expected {
			return Err(format!("prefab ID mismatch: got {}, expected {}", id, expected));
		}
	}
	for (expected, entry) in &prepared.in_lists {
		let index = unsafe { runtime_tables::add_proc(entry) }
			.inspect(|_| reference_empty_tables(entry))
			.and_then(|id| unsafe { runtime_tables::add_in_list(id) })
			.map_err(|e| format!("could not add `in` list: {}", e))?;
		added.in_lists += 1;
		if index != *expected {
			return Err(format!("`in` list index mismatch: got {}, expected {}", index, expected));
		}
	}
	let mut init_procs = vec![];
	for init in &prepared.init_procs {
		init_procs.push(match &init.proc {
			None => NONE,
			Some(init) => {
				let id = unsafe { runtime_tables::add_proc(&init.entry) }.map_err(|e| format!("could not add init proc: {}", e))?;
				reference_empty_tables(&init.entry);
				std::mem::forget(init.path.clone());
				id.index()
			}
		});
	}
	if !prepared.new_globals.is_empty() {
		let pairs: Vec<(u32, u32)> = prepared.new_globals.iter().map(|&(_, id, flags)| (id, flags)).collect();
		unsafe { runtime_tables::add_global_vars(&pairs) }.map_err(|e| format!("could not add new global variables to global.vars: {}", e))?;
	}
	Ok(init_procs)
}

pub fn stale_text2path_warning(appended: &Appended) -> Option<String> {
	let adds_paths = !(appended.prepared.new_types.is_empty() && appended.prepared.new_procs.is_empty());
	let stale = adds_paths && !runtime_tables::recaches_paths();
	(stale && !TEXT2PATH_STALE_REPORTED.swap(true, Ordering::Relaxed)).then(|| {
		"cannot update BYOND's text2path() cache on this build: text2path() will keep returning null for new types or procs looked up before hot \
		 reload added them, until you restart from a rebuilt .dmb"
			.to_owned()
	})
}

pub fn apply<K: Claimant, T>(
	appended: Appended,
	breakpoints: &mut HashMap<(raw_types::procs::ProcId, u16), BTreeMap<K, T>>,
	warnings: &mut Vec<String>,
	failures: &mut Vec<String>
) {
	let Appended {
		mut prepared,
		procs_before,
		init_procs,
		added: _
	} = appended;
	code_changed();
	let local_scopes = prepared.source_globals.take().map(store_source_globals);
	let mut unsettled = UNSETTLED_TYPES.lock().unwrap();
	for path in &prepared.new_types {
		unsettled.remove(path);
	}
	drop(unsettled);
	reparent::apply_tree(&mut prepared.reparent);
	if let Some(statics) = prepared.statics.take() {
		*PROC_STATICS.lock().unwrap() = statics;
	}
	ADDED_GLOBALS
		.lock()
		.unwrap()
		.extend(prepared.new_globals.iter().map(|(name, id, _)| (name.clone(), *id)));

	for removal in &prepared.removed_procs {
		if let Some(edit) = &removal.on_world {
			if let Err(e) = edit_world_names(edit.clone()) {
				failures.push(format!("could not unlink world proc: {}", e));
			}
		}
		if removal.type_id == NONE {
			continue;
		}
		let procs = unsafe { runtime_tables::type_field(removal.type_id, removal.field) }.unwrap_or(NONE);
		let mut list = unsafe { runtime_tables::misc_words(procs) }.unwrap_or_default();
		list.retain(|&proc| proc != removal.id);
		let list = if list.is_empty() {
			Ok(NONE)
		} else {
			unsafe { runtime_tables::intern_misc(&list) }
		};
		match list {
			Ok(list) => {
				let _ = unsafe { runtime_tables::set_type_field(removal.type_id, removal.field, list) };
			}
			Err(e) => failures.push(format!("could not unlink proc from type list: {}", e))
		}
		for (sub, key, procs) in &removal.map_entries {
			if let Err(e) = unsafe { runtime_tables::set_named_procs(*sub, *key, procs) } {
				failures.push(format!("could not unlink proc from type name map: {}", e));
			}
		}
		for &proc in &removal.relinked {
			unsafe { runtime_tables::set_proc_entry_word(raw_types::procs::ProcId::new(proc), ProcEntryWords::NEXT_OVERRIDE, removal.next) };
		}
	}

	for new in &prepared.new_procs {
		let id = new.id;
		mark_reloaded(id, Reloaded::Added);
		if let Some(on_type) = &new.on_type {
			let procs = unsafe { runtime_tables::type_field(on_type.type_id, on_type.field) }.unwrap_or(NONE);
			let mut list = unsafe { runtime_tables::misc_words(procs) }.unwrap_or_default();
			match on_type.after.and_then(|after| list.iter().position(|&p| p == after)) {
				Some(at) if !list.contains(&id) => list.insert(at + 1, id),
				_ => add_to_list(&mut list, on_type.field, id)
			}
			match unsafe { runtime_tables::intern_misc(&list) } {
				Ok(list) => {
					let _ = unsafe { runtime_tables::set_type_field(on_type.type_id, on_type.field, list) };
				}
				Err(e) => failures.push(format!("could not add proc to type list: {}", e))
			}

			for (sub, key, procs) in &on_type.map_entries {
				if let Err(e) = unsafe { runtime_tables::set_named_procs(*sub, *key, procs) } {
					failures.push(format!("could not add proc to type name map: {}", e));
				}
			}

			for &proc in &on_type.relinked {
				unsafe { runtime_tables::set_proc_entry_word(raw_types::procs::ProcId::new(proc), ProcEntryWords::NEXT_OVERRIDE, id) };
			}
			for (proc, path) in &on_type.paths {
				set_setting(*proc, SettingWord {
					word: ProcEntryWords::PATH,
					value: path.id().index(),
					made: Some(path.clone())
				});
			}
		}

		if let Some(edit) = &new.on_world {
			if let Err(e) = edit_world_names(edit.clone()) {
				failures.push(format!("could not add proc to world procs: {}", e));
			}
		}

		if let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) {
			let (ptr, _) = unsafe { proc.bytecode_mut_ptr() };
			auxtools::internals::debug::set_local_names(&proc, ptr, new.local_names.clone());
		}
	}
	for (init, id) in prepared.init_procs.iter().zip(init_procs) {
		if let Some(InitProcEntry { local_names, .. }) = &init.proc {
			if let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) {
				let (ptr, _) = unsafe { proc.bytecode_mut_ptr() };
				auxtools::internals::debug::set_local_names(&proc, ptr, local_names.clone());
			}
		}
		let _ = unsafe { runtime_tables::set_type_field(init.type_id, type_fields::INIT_PROC, id) };
	}

	if unsafe { runtime_tables::proc_count() } > procs_before {
		auxtools::internals::procs::add_to_table(crate::byond(), raw_types::procs::ProcId::new(procs_before));
	}
	renumber(&prepared.removed_procs, &prepared.new_procs);

	let mut renames = prepared.renames;
	let mut unhooked = vec![];
	for p in prepared.code {
		renames.extend(p.rename);
		unhooked.extend(apply_code(p, breakpoints, failures));
	}
	if let Some(local_scopes) = local_scopes {
		crate::local_scopes::record_source_scopes(&local_scopes);
	}
	for code in unhooked {
		restore_breakpoints(code, breakpoints, warnings);
	}
	for r in renames {
		if let Err(e) = rename(r) {
			failures.push(format!("could not update dynamic lookup for renamed proc: {}", e));
		}
	}
	for (proc, setting) in prepared.entry_words {
		set_setting(proc, setting);
	}
	let mut var_tables = vec![];
	for (type_id, field, words) in prepared.type_fields {
		let _ = unsafe { runtime_tables::set_type_field(type_id, field, words) };
		if field == type_fields::VAR_TABLE {
			var_tables.push((type_id, unsafe { runtime_tables::misc_words(words) }.unwrap_or_default()));
		}
	}
	hold_table_strings(&var_tables, &prepared.table_strings);
	reparent::apply_builtins(&prepared.reparent, warnings, failures);
	for (type_id, writes) in std::mem::take(&mut prepared.builtin_writes) {
		if let Err(e) = failing(FailAt::Change).and_then(|()| write_builtins(type_id, writes)) {
			failures.push(format!("could not set built-in variable: {}", e));
		}
	}
	inherit::apply(&prepared.builtin_inherits, failures);
	for &type_id in &prepared.appearances {
		if let Err(e) = unsafe { runtime_tables::forget_type_appearance(type_id) } {
			let msg = format!("could not clear cached type appearance: {}", e);
			if !failures.contains(&msg) {
				failures.push(msg);
			}
		}
	}

	for (id, (tag, data), text) in prepared.global_values {
		match unsafe { runtime_tables::set_global_words(id, tag as u8, data) } {
			Ok(()) => std::mem::forget(text),
			Err(e) => failures.push(format!("could not set static variable value: {}", e))
		}
	}

	if let Some(proc) = prepared.global_init_at_start {
		crate::launched::start_runs_new_code(crate::byond(), proc);
	}
	if let Some(bytecode) = prepared.global_init_now {
		match crate::byond().proc("/proc/auxtools_expr_stub") {
			Some(stub) => match unsafe { stub.set_bytecode(bytecode) } {
				Ok(()) => {
					let world = crate::WorldWatch::start();
					let called = stub.call(());
					world.stop_if_ended();
					if let Err(e) = called {
						warnings.push(format!("(global init): {}", e.message()));
					}
				}
				Err(e) => failures.push(format!("(global init): {}", e))
			},
			None => failures.push("(global init): missing /proc/auxtools_expr_stub to run global initializers".to_owned())
		}
	}
	for (id, name, bytecode) in prepared.run_once {
		let Some(stub) = crate::byond().proc("/proc/auxtools_expr_stub") else {
			failures.push(format!("{}: missing /proc/auxtools_expr_stub for initializer evaluation", name));
			continue;
		};
		if let Err(e) = unsafe { stub.set_bytecode(bytecode) } {
			failures.push(format!("{}: {}", name, e));
			continue;
		}
		let world = crate::WorldWatch::start();
		let tries = crate::server::Evaluation::hide_tries();
		let result = stub.call(());
		world.stop_if_ended();
		crate::server::Evaluation::show_tries(tries);
		match result {
			Ok(value) => {
				if let Err(e) = unsafe { runtime_tables::set_global_value(id, value) } {
					failures.push(format!("{}: {}", name, e));
				}
			}
			Err(e) => warnings.push(format!("{}: initializer evaluation failed: {}", name, e.message()))
		}
	}
}

struct UnhookedCode<K, T> {
	code: PreparedCode,
	old_code: std::sync::Arc<crate::code_index::Code>,
	old_bytecode: Vec<u32>,
	old_file: Option<u32>,
	old_locals: Vec<String>,
	new_locals: Vec<String>,
	lines: Option<Vec<(u32, u32)>>,
	hooked: Vec<(u32, Option<u32>, Option<String>, Option<BTreeMap<K, T>>)>
}

fn apply_code<K: Claimant, T>(
	mut p: PreparedCode,
	breakpoints: &mut HashMap<(raw_types::procs::ProcId, u16), BTreeMap<K, T>>,
	failures: &mut Vec<String>
) -> Option<UnhookedCode<K, T>> {
	let (old_ptr, _) = unsafe { p.proc.bytecode_mut_ptr() };
	let old_bytecode = original_code(&p.proc).into_owned();
	if let Err(e) = auxtools::internals::bytecode::remember_bytecode(p.proc.byond(), old_ptr, &old_bytecode) {
		failures.push(format!("{}: {}", p.proc.path(), e));
		return None;
	}
	mark_reloaded(p.proc.id().index(), if p.lines.is_some() { Reloaded::Lines } else { Reloaded::Code });

	if !auxtools::internals::debug::has_local_names(&p.proc, old_ptr) {
		let names = auxtools::internals::debug::local_names_for(&p.proc, old_ptr);
		auxtools::internals::debug::set_local_names(&p.proc, old_ptr, names);
	}
	crate::local_scopes::pin_version(&p.proc, old_ptr);

	let hooked_at = hooked_offsets(&p.proc);
	let old_code = (!hooked_at.is_empty()).then(|| crate::code_index::of(&p.proc));
	let hooked: Vec<(u32, Option<u32>, Option<String>, Option<BTreeMap<K, T>>)> = match &old_code {
		Some(code) => hooked_at
			.into_iter()
			.map(|offset| {
				let other_file = (code.place(offset, false).and_then(|(file, _)| file))
					.filter(|&file| code.file().is_some_and(|own| own != file))
					.map(str::to_owned);
				let known = breakpoints.remove(&(p.proc.id(), offset as u16));
				let _ = unhook_instruction(&p.proc, offset);
				(offset, code.line_at(offset), other_file, known)
			})
			.collect(),
		None => vec![]
	};

	let local_names = p
		.local_names
		.clone()
		.unwrap_or_else(|| auxtools::internals::debug::local_names_for(&p.proc, old_ptr));
	let old_file = debug_file(&old_bytecode);
	let old_locals = auxtools::internals::debug::local_names_for(&p.proc, old_ptr);
	let lines = match &p.lines {
		Some(lines) => Some(lines.clone()),
		None if !hooked.is_empty() && old_file == debug_file(&p.bytecode) => Some(kept_lines(&old_bytecode, &old_locals, &p.bytecode, &local_names)),
		None => None
	};

	unsafe { runtime_tables::set_proc_entry_word(p.proc.id(), ProcEntryWords::BYTECODE, p.bytecode_id) };
	match p.locals {
		Some(LocalsTable::Made(locals)) => unsafe { runtime_tables::set_proc_entry_word(p.proc.id(), ProcEntryWords::LOCALS, locals) },
		Some(LocalsTable::Shared(locals)) => {
			unsafe { raw_types::misc::add_ref(&raw_types::misc::MiscId::from_raw(locals)) };
			unsafe { runtime_tables::set_proc_entry_word(p.proc.id(), ProcEntryWords::LOCALS, locals) };
		}
		None => {}
	}
	if let Some(params) = p.params_id {
		unsafe { runtime_tables::set_proc_entry_word(p.proc.id(), ProcEntryWords::PARAMETERS, params) };
	}
	for setting in std::mem::take(&mut p.settings) {
		set_setting(p.proc.id().index(), setting);
	}

	let (new_ptr, _) = unsafe { p.proc.bytecode_mut_ptr() };
	let params: Vec<String> = p.proc.parameter_names().into_iter().map(String::from).collect();
	let names_at = if auxtools::internals::debug::has_local_names(&p.proc, new_ptr)
		&& (auxtools::internals::debug::local_names_for(&p.proc, new_ptr) != local_names
			|| auxtools::internals::debug::parameter_names_for(&p.proc, new_ptr) != params)
	{
		unsafe { auxtools::internals::bytecode::copy_code(&p.proc) }.map(|()| unsafe { p.proc.bytecode_mut_ptr() }.0)
	} else {
		Ok(new_ptr)
	};
	let new_locals = local_names.clone();
	match names_at {
		Ok(at) => auxtools::internals::debug::set_local_names(&p.proc, at, local_names),
		Err(e) => failures.push(format!("{}: new calls will still show the old local variable names: {}", p.name, e))
	}
	crate::code_index::proc_changed(p.proc.id());

	let old_code = old_code.filter(|_| !hooked.is_empty())?;
	Some(UnhookedCode {
		code: p,
		old_code,
		old_bytecode,
		old_file,
		old_locals,
		new_locals,
		lines,
		hooked
	})
}

fn restore_breakpoints<K: Claimant, T>(
	unhooked: UnhookedCode<K, T>,
	breakpoints: &mut HashMap<(raw_types::procs::ProcId, u16), BTreeMap<K, T>>,
	warnings: &mut Vec<String>
) {
	let UnhookedCode {
		code: p,
		old_code,
		old_bytecode,
		old_file,
		old_locals,
		new_locals,
		lines,
		hooked
	} = unhooked;
	let new_code = crate::code_index::of(&p.proc);
	let firsts = match (old_code.lines().next(), new_code.lines().next()) {
		(Some(old_first), Some(new_first)) if old_file != debug_file(&p.bytecode) => Some((old_first, new_first)),
		_ => None
	};

	let (old_marks, new_marks) = (line_marks(&old_bytecode), line_marks(&p.bytecode));

	let new_entry = new_code.entry_offset();

	for (old_offset, line, other_file, known) in hooked {
		let (entry, known) = match known {
			Some(known) => {
				let (entry, rest): (BTreeMap<K, T>, BTreeMap<K, T>) = known.into_iter().partition(|(who, _)| who.on_entry());
				let rest = (entry.is_empty() || !rest.is_empty()).then_some(rest);
				(Some(entry).filter(|entry| !entry.is_empty()), rest)
			}
			None => (None, None)
		};
		if entry.is_some() {
			let place = "at the start of the proc";
			match hook_instruction(&p.proc, new_entry) {
				Ok(()) => keep_claims(entry, breakpoints, (p.proc.id(), new_entry as u16), &p.name, place, warnings),
				Err(_) => warnings.push(format!("{}: could not restore breakpoint {}", p.name, place))
			}
			if known.is_none() {
				continue;
			}
		}

		let target = match line {
			None if new_code.line_at(old_offset).is_none() && new_code.instruction_length(old_offset).is_some() => {
				Ok((old_offset, format!("at instruction {}", old_offset)))
			}
			None => Err(format!(
				"{}: removed breakpoint at instruction {}: offset no longer exists after reload",
				p.name, old_offset
			)),
			Some(old_line) => {
				let new_line = |old_line: u32| {
					let line = match &lines {
						Some(lines) if other_file.is_none() => map_line(old_line, lines),
						_ => old_line
					};
					let moved = firsts
						.filter(|(old_first, _)| line >= *old_first)
						.map(|(old_first, new_first)| line - old_first + new_first);
					moved.unwrap_or(line)
				};
				let in_other_file = |file: &str| Some(file) == other_file.as_deref();
				let wanted = other_file.is_some().then_some(&in_other_file as &dyn Fn(&str) -> bool);
				let new_offset = |old_offset: u32| match old_code.line_at(old_offset) {
					Some(line) => {
						let (old_start, new_start) = (old_code.offset_of(line, wanted)?, new_code.offset_of(new_line(line), wanted)?);
						Some(jump_target(
							(&old_bytecode, &old_marks, old_start),
							old_offset,
							(&p.bytecode, &new_marks, new_start)
						))
					}
					None => Some(old_offset)
				};
				let line = new_line(old_line);
				new_code
					.offset_of(line, wanted)
					.map(|start| {
						let kept = (old_code.offset_of(old_line, wanted)).and_then(|old_start| {
							same_place(
								&old_code,
								(&old_bytecode, &old_locals, old_start),
								old_offset,
								(&p.bytecode, &new_locals, start),
								new_offset
							)
						});
						(kept.unwrap_or(start), format!("on line {}", line))
					})
					.ok_or_else(|| format!("{}: removed breakpoint on line {}: no executable code after reload", p.name, line))
			}
		};
		let (offset, place) = match target {
			Ok(target) => target,
			Err(warning) => {
				warnings.push(warning);
				continue;
			}
		};

		if hook_instruction(&p.proc, offset).is_err() {
			warnings.push(format!("{}: could not restore breakpoint {}", p.name, place));
			continue;
		}

		keep_claims(known, breakpoints, (p.proc.id(), offset as u16), &p.name, &place, warnings);
	}
}

fn line_marks(code: &[u32]) -> Vec<u32> {
	let instructions = dmasm::scan(code).map(|scanned| scanned.instructions).unwrap_or_default();
	(instructions.iter())
		.filter(|ins| matches!(ins.opcode, Opcode::DbgLine | Opcode::DbgFile))
		.map(|ins| ins.offset)
		.collect()
}

fn jump_target(old: (&[u32], &[u32], u32), old_offset: u32, new: (&[u32], &[u32], u32)) -> u32 {
	let ((old, old_marks, old_start), (new, new_marks, new_start)) = (old, new);
	let from_start = new_start.wrapping_add(old_offset.wrapping_sub(old_start));
	fn words(code: &[u32], from: u32, to: u32) -> Option<&[u32]> {
		code.get(from as usize..to as usize)
	}
	if old_offset < old_start || words(old, old_start, old_offset) == words(new, new_start, from_start) {
		return from_start;
	}
	let end = |code: &[u32], marks: &[u32], start: u32| marks.iter().copied().find(|&mark| mark >= start).unwrap_or(code.len() as u32);
	let (old_end, new_end) = (end(old, old_marks, old_start), end(new, new_marks, new_start));
	let from_end = (old_end.checked_sub(old_offset))
		.filter(|&after| after > 0)
		.and_then(|after| new_end.checked_sub(after))
		.filter(|&at| at >= new_start && words(old, old_offset, old_end) == words(new, at, new_end));
	from_end.unwrap_or(from_start)
}

fn same_place(
	old_code: &crate::code_index::Code,
	old: (&[u32], &[String], u32),
	old_offset: u32,
	new: (&[u32], &[String], u32),
	new_offset: impl Fn(u32) -> Option<u32>
) -> Option<u32> {
	let ((old, old_locals, old_start), (new, new_locals, new_start)) = (old, new);
	let length = (old_offset.checked_sub(old_start)? as usize) + old_code.instruction_length(old_offset)?;
	let (old_scan, new_scan) = (dmasm::scan(old).ok()?, dmasm::scan(new).ok()?);
	let final_end = |scanned: &dmasm::ScannedBytecode| {
		(scanned.instructions.last())
			.filter(|ins| ins.opcode == Opcode::End)
			.map(|ins| ins.offset)
	};
	let (old_end, new_end) = (final_end(&old_scan), final_end(&new_scan));
	let mut old_words = named_words(old, old_locals, &old_scan.local_slot_offsets);
	for label in &old_scan.label_operands {
		if !(old_start..old_start + length as u32).contains(&label.word_offset) {
			continue;
		}
		let new_word = new.get((label.word_offset - old_start + new_start) as usize).copied();
		let target = match new_end.filter(|&end| Some(label.target) == old_end && new_word == Some(end)) {
			Some(end) => end,
			None => new_offset(label.target)?
		};
		old_words[label.word_offset as usize] = Word::Same(target);
	}
	let new_words = named_words(new, new_locals, &new_scan.local_slot_offsets);
	let (old_span, new_span) = (
		old_start as usize..old_start as usize + length,
		new_start as usize..new_start as usize + length
	);
	(old_words.get(old_span)? == new_words.get(new_span)?).then_some(new_start + (old_offset - old_start))
}

fn keep_claims<K: Ord, T>(
	known: Option<BTreeMap<K, T>>,
	breakpoints: &mut HashMap<(raw_types::procs::ProcId, u16), BTreeMap<K, T>>,
	at: (raw_types::procs::ProcId, u16),
	name: &str,
	place: &str,
	warnings: &mut Vec<String>
) {
	let Some(known) = known else {
		return;
	};
	let claims = breakpoints.entry(at).or_default();
	for (client, claim) in known {
		match claims.entry(client) {
			Entry::Vacant(entry) => {
				entry.insert(claim);
			}
			Entry::Occupied(_) => warnings.push(format!(
				"{}: two breakpoints now fall on the same instruction ({}). Only the first keeps its condition and hit count",
				name, place
			))
		}
	}
}

fn adapt_debug_info(nodes: &[Node], original: &[u32]) -> Vec<Node> {
	let is_debug_info = |node: &Node| matches!(node, Node::Instruction(Instruction::DbgFile(_) | Instruction::DbgLine(_), _));

	if original.is_empty() && world_has_debug_info() {
		return nodes.to_vec();
	}
	if original.first() != Some(&Opcode::DbgFile.word()) || original.len() < 2 {
		return nodes.iter().filter(|node| !is_debug_info(node)).cloned().collect();
	}

	let old_name = unsafe { StringRef::from_id(raw_types::strings::StringId::new(original[1])) }.to_bytes();
	let mut suffix = b"/".to_vec();
	suffix.extend_from_slice(&old_name);

	nodes
		.iter()
		.map(|node| match node {
			Node::Instruction(Instruction::DbgFile(name), ()) if name.0 != old_name && name.0.ends_with(&suffix) => {
				Node::Instruction(Instruction::DbgFile(dmasm::DMString(old_name.clone())), ())
			}
			_ => node.clone()
		})
		.collect()
}

static WAITING_WORLD_EDITS: Mutex<Vec<WorldEdit>> = Mutex::new(Vec::new());

static CODE_GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn code_changed() {
	CODE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn code_generation() -> u32 {
	CODE_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

static ADDED_GLOBALS: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

static PROC_STATICS: Mutex<statics::ProcStatics> = Mutex::new(statics::ProcStatics::new());

static STAGED_DEFERRED: Mutex<Option<statics::StagedDeferred>> = Mutex::new(None);

pub fn built_statics_given(manifest: BuiltStatics) {
	{
		let current = PROC_STATICS.lock().unwrap();
		if current.initialized || !current.slots.is_empty() || !current.owned_ids.is_empty() {
			return;
		}
	}
	let resolved = statics::resolve_world(&manifest);
	let mut current = PROC_STATICS.lock().unwrap();
	if !current.initialized && current.slots.is_empty() && current.owned_ids.is_empty() {
		*current = resolved;
	}
}

static SOURCE_GLOBALS: Mutex<SourceGlobals> = Mutex::new(SourceGlobals {
	names: Vec::new(),
	shadowing_procs: Vec::new(),
	local_scopes: Vec::new()
});

pub fn current_source_globals() -> SourceGlobals {
	SOURCE_GLOBALS.lock().unwrap().clone()
}

fn store_source_globals(mut source: SourceGlobals) -> Vec<auxtools_protocol::ProcLocalScopes> {
	source.names.sort_unstable();
	let local_scopes = source.local_scopes.clone();
	*SOURCE_GLOBALS.lock().unwrap() = source;
	local_scopes
}

pub fn source_globals_given(source: SourceGlobals) {
	let local_scopes = store_source_globals(source);
	crate::local_scopes::record_source_scopes(&local_scopes);
}

pub fn evaluated_global(name: &str) -> Result<Option<u32>, usize> {
	let mut world_globals = WorldGlobals::of_running_source();
	if name == "vars" || world_globals.names_a_global(name.as_bytes()) == Some(false) && added_global(name).is_none() {
		return Ok(None);
	}
	match world_globals.global_slot(name.as_bytes()) {
		GlobalSlot::Found(id) => Ok(Some(id)),
		GlobalSlot::Missing => Ok(None),
		GlobalSlot::Ambiguous(slots) => Err(slots)
	}
}

pub enum ListedGlobal {
	Global(Result<u32, usize>),
	TypeStatic { owner: String, slot: u32 }
}

pub fn listed_globals() -> Vec<(String, ListedGlobal)> {
	let Ok(listed) = (unsafe { runtime_tables::global_var_ids() }) else {
		return vec![];
	};
	let mut world_globals = WorldGlobals::of_running_source();
	let owners = world_globals.type_owners().clone();
	let owned_ids = world_globals.statics.owned_ids.clone();
	let mut by_name: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
	for id in listed {
		if let Some(name) = unsafe { runtime_tables::variable_name(id) } {
			by_name.entry(name).or_default().push(id);
		}
	}
	let mut rows = vec![];
	for (name, slots) in by_name {
		let name = String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(name)) });
		for slot in &slots {
			if let Some(&owner) = owners.get(slot) {
				rows.push((name.clone(), ListedGlobal::TypeStatic {
					owner: type_path(owner),
					slot: *slot
				}));
			}
		}
		if world_globals.names_a_global(name.as_bytes()) == Some(false) && added_global(&name).is_none() {
			continue;
		}
		let others: Vec<u32> = (slots.iter().copied())
			.filter(|slot| !owners.contains_key(slot) && !owned_ids.contains(slot))
			.collect();
		let global = match others[..] {
			[] => continue,
			[slot] => Ok(slot),
			_ => match world_globals.global_slot(name.as_bytes()) {
				GlobalSlot::Found(slot) => Ok(slot),
				GlobalSlot::Missing => continue,
				GlobalSlot::Ambiguous(slots) => Err(slots)
			}
		};
		rows.push((name, ListedGlobal::Global(global)));
	}
	rows
}

pub fn listed_global_slot(row: &str) -> Result<u32, String> {
	if let Some((owner, name)) = row.rsplit_once("::") {
		return declared_global(owner, name).ok_or_else(|| format!("undefined variable: {}", row));
	}
	match evaluated_global(row) {
		Ok(Some(slot)) => Ok(slot),
		Ok(None) => Err(format!("undefined variable: {}", row)),
		Err(slots) => Err(dmasm::compiler::CompileError::AmbiguousGlobal { name: row.to_owned(), slots }.to_string())
	}
}

fn type_static_owners() -> HashMap<u32, u32> {
	let mut declaring: HashMap<u32, BTreeSet<u32>> = HashMap::new();
	for type_id in 0..unsafe { runtime_tables::type_count() }.unwrap_or(0) {
		let Some(declared) = unsafe { runtime_tables::type_field(type_id, type_fields::DECLARED_VARS) }
			.ok()
			.and_then(|id| unsafe { runtime_tables::misc_words(id) })
		else {
			continue;
		};
		for pair in declared
			.chunks(2)
			.filter(|pair| pair.len() == 2 && pair[1] & (var_flags::STATIC | var_flags::CONST) != 0)
		{
			declaring.entry(pair[0]).or_default().insert(type_id);
		}
	}
	let parent = |type_id: u32| unsafe { runtime_tables::type_field(type_id, type_fields::PARENT) }.ok();
	(declaring.into_iter())
		.filter_map(|(slot, types)| {
			let owner = types
				.iter()
				.copied()
				.find(|&type_id| !parent(type_id).is_some_and(|parent| types.contains(&parent)))?;
			Some((slot, owner))
		})
		.collect()
}

pub enum Unresolved {
	Ambiguous(usize),
	NotFound
}

pub fn frame_static(proc: &Proc, name: &str) -> Result<Option<u32>, Unresolved> {
	WorldGlobals::of_running_source().own_static(proc, name.as_bytes())
}

pub fn added_global(name: &str) -> Option<u32> {
	ADDED_GLOBALS.lock().unwrap().get(name).copied()
}

pub fn added_globals() -> Vec<String> {
	ADDED_GLOBALS.lock().unwrap().keys().cloned().collect()
}

static RELOADED: Mutex<BTreeMap<u32, Reloaded>> = Mutex::new(BTreeMap::new());

pub fn reloaded(id: u32) -> Option<Reloaded> {
	RELOADED.lock().unwrap().get(&id).copied()
}

fn mark_reloaded(id: u32, how: Reloaded) {
	let mut reloaded = RELOADED.lock().unwrap();
	let was = reloaded.entry(id).or_insert(how);
	*was = (*was).max(how);
}

static PINNED_WORLD_PROCS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn pin_world_proc(id: u32) {
	PINNED_WORLD_PROCS.lock().unwrap().push(id);
}

fn edit_world_names(edit: WorldEdit) -> Result<(), String> {
	if unsafe { runtime_tables::world_names_built() }? {
		return edit_built_world_names(&edit);
	}
	WAITING_WORLD_EDITS.lock().unwrap().push(edit);
	auxtools::run_on_byond_thread(|_| {
		if make_waiting_world_edits() {
			ControlFlow::Break(())
		} else {
			ControlFlow::Continue(())
		}
	});
	Ok(())
}

fn make_waiting_world_edits() -> bool {
	if !unsafe { runtime_tables::world_names_built() }.unwrap_or(false) {
		return false;
	}
	for edit in std::mem::take(&mut *WAITING_WORLD_EDITS.lock().unwrap()) {
		if let Err(e) = edit_built_world_names(&edit) {
			eprintln!("auxtools: could not update world procs: {}", e);
		}
	}
	true
}

fn edit_built_world_names(edit: &WorldEdit) -> Result<(), String> {
	let set_next = |proc: u32, next: u32| unsafe {
		runtime_tables::set_proc_entry_word(raw_types::procs::ProcId::new(proc), ProcEntryWords::NEXT_OVERRIDE, next)
	};
	let next_of =
		|proc: u32| unsafe { runtime_tables::proc_entry(raw_types::procs::ProcId::new(proc)) }.map_or(NONE, |e| e.0[ProcEntryWords::NEXT_OVERRIDE]);
	match edit {
		WorldEdit::Add { id, keys, below, above } => {
			let pinned = PINNED_WORLD_PROCS.lock().unwrap().clone();
			set_next(*id, *below);
			for (k, &key) in keys.iter().enumerate() {
				let mut procs = unsafe { runtime_tables::world_named_procs(key) }?;
				procs.retain(|proc| proc != id);
				let at = match above.and_then(|above| procs.iter().position(|&p| p == above)) {
					Some(at) => at + 1,
					None => procs.iter().take_while(|proc| pinned.contains(proc)).count()
				};
				if k == 0 {
					if let Some(&over) = at.checked_sub(1).and_then(|i| procs.get(i)) {
						set_next(over, *id);
					}
				}
				procs.insert(at, *id);
				unsafe { runtime_tables::set_world_named_procs(key, &procs) }?;
			}
		}
		WorldEdit::Remove { id, keys } => {
			let next = next_of(*id);
			for &key in keys {
				let mut procs = unsafe { runtime_tables::world_named_procs(key) }?;
				for &proc in &procs {
					if proc != *id && next_of(proc) == *id {
						set_next(proc, next);
					}
				}
				procs.retain(|proc| proc != id);
				unsafe { runtime_tables::set_world_named_procs(key, &procs) }?;
			}
		}
	}
	Ok(())
}

fn own_definitions(staged: &StagedProcs, type_id: u32, field: usize, word: usize, name: u32) -> Result<Vec<u32>, String> {
	let own: Vec<u32> = staged
		.own(type_id, field)?
		.into_iter()
		.filter(|&p| staged.entry(p).is_some_and(|e| e.0[word] == name))
		.collect();
	if field == type_fields::VERBS {
		return Ok(own.into_iter().rev().collect());
	}
	let next = |p: u32| staged.entry(p).map_or(NONE, |e| e.0[ProcEntryWords::NEXT_OVERRIDE]);
	let mut chain = vec![];
	let mut at = own.iter().copied().find(|&p| !own.iter().any(|&q| next(q) == p));
	while let Some(p) = at {
		chain.push(p);
		at = Some(next(p)).filter(|n| own.contains(n) && !chain.contains(n));
	}
	chain.reverse();
	Ok(chain)
}

fn renumber(removed: &[PreparedRemoval], added: &[PreparedNewProc]) {
	let mut paths: Vec<String> = vec![];
	let removed_ids: HashSet<u32> = removed.iter().map(|r| r.id).collect();
	let added_ids: HashSet<u32> = added.iter().map(|a| a.id).collect();
	for id in removed.iter().map(|r| r.id).chain(added_ids.iter().copied()) {
		if let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) {
			if !paths.iter().any(|path| path == proc.path()) {
				paths.push(proc.path().to_owned());
			}
		}
	}
	for path in paths {
		let mut procs: Vec<Proc> = crate::byond()
			.proc_overrides(path.as_str())
			.into_iter()
			.filter(|p| !removed_ids.contains(&p.id().index()) && !added_ids.contains(&p.id().index()))
			.collect();
		let mut new: Vec<&PreparedNewProc> = added.iter().filter(|a| strip_path(&a.place.path) == path).collect();
		new.sort_by_key(|a| a.place.override_id);
		for a in new {
			if let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(a.id)) {
				let at = (a.place.override_id as usize).min(procs.len());
				procs.insert(at, proc);
			}
		}
		auxtools::internals::procs::set_overrides(crate::byond(), path.as_str(), procs);
	}
}

static WORLD_HAS_DEBUG_INFO: Mutex<Option<bool>> = Mutex::new(None);

pub(crate) fn world_has_debug_info() -> bool {
	let mut known = WORLD_HAS_DEBUG_INFO.lock().unwrap();
	*known.get_or_insert_with(|| {
		(0..)
			.map_while(|id| crate::proc_by_id(raw_types::procs::ProcId::new(id)))
			.any(|proc| original_code(&proc).first() == Some(&Opcode::DbgFile.word()))
	})
}

#[shutdown(world)]
fn forget_world(_: auxtools::Byond) {
	ADDED_GLOBALS.lock().unwrap().clear();
	*PROC_STATICS.lock().unwrap() = statics::ProcStatics::new();
	*STAGED_DEFERRED.lock().unwrap() = None;
	*SOURCE_GLOBALS.lock().unwrap() = SourceGlobals::default();
	TYPE_STRINGS.lock().unwrap().clear();
	PROC_STRINGS.lock().unwrap().clear();
	TABLE_STRINGS.lock().unwrap().clear();
	LISTED_STRINGS.lock().unwrap().clear();
	UNSETTLED_TYPES.lock().unwrap().clear();
	RELOADED.lock().unwrap().clear();
	*WORLD_HAS_DEBUG_INFO.lock().unwrap() = None;
	*RECEIVER_MEMBERS.lock().unwrap() = None;
	WAITING_WORLD_EDITS.lock().unwrap().clear();
	PINNED_WORLD_PROCS.lock().unwrap().clear();
}

fn remap_lines(bytecode: &[u32], lines: &[(u32, u32)]) -> Option<Vec<u32>> {
	let scanned = dmasm::scan(bytecode).ok()?;
	let mut file = None;
	let mut out = bytecode.to_vec();
	let mut changed = false;
	let mut inside = true;

	for ins in scanned.instructions {
		let at = ins.offset as usize + 1;
		if ins.opcode == Opcode::DbgFile {
			inside = *file.get_or_insert(out[at]) == out[at];
		} else if ins.opcode == Opcode::DbgLine && inside {
			let line = map_line(out[at], lines);
			changed |= line != out[at];
			out[at] = line;
		}
	}

	changed.then_some(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Word<'a> {
	Same(u32),
	Local(Option<&'a str>),
	Jump
}

fn named_words<'a>(bytecode: &[u32], locals: &'a [String], local_slot_offsets: &[u32]) -> Vec<Word<'a>> {
	let mut words: Vec<Word> = bytecode.iter().map(|&word| Word::Same(word)).collect();
	for &at in local_slot_offsets {
		words[at as usize] = Word::Local(locals.get(bytecode[at as usize] as usize).map(String::as_str));
	}
	words
}

fn line_code<'a>(bytecode: &[u32], locals: &'a [String]) -> Vec<(Option<u32>, Vec<Word<'a>>)> {
	let Ok(mut scanned) = dmasm::scan(bytecode) else {
		return vec![];
	};
	let mut words = named_words(bytecode, locals, &scanned.local_slot_offsets);
	let mut targets = HashMap::new();
	for label in &scanned.label_operands {
		words[label.word_offset as usize] = Word::Jump;
		targets.insert(label.word_offset as usize, label.target as usize);
	}
	if scanned.instructions.last().is_some_and(|ins| ins.opcode == Opcode::End) {
		scanned.instructions.pop();
	}
	let (mut lines, mut file, mut inside) = (vec![], None, true);
	let mut spawn_ends = HashSet::new();
	for ins in scanned.instructions {
		let at = ins.offset as usize;
		let span = at..at + ins.bytecode.len();
		match ins.opcode {
			Opcode::DbgFile => inside = *file.get_or_insert(bytecode[at + 1]) == bytecode[at + 1],
			Opcode::DbgLine => lines.push((inside.then_some(bytecode[at + 1]), at, vec![])),
			Opcode::End if spawn_ends.contains(&span.end) && lines.last().is_some_and(|(_, _, code)| !code.is_empty()) => {}
			_ => {
				if ins.opcode == Opcode::Spawn {
					spawn_ends.extend(span.clone().filter_map(|word| targets.get(&word).copied()));
				}
				if let Some((_, _, code)) = lines.last_mut() {
					code.push((ins.opcode, span));
				}
			}
		}
	}
	let ends: Vec<usize> = (lines.iter().skip(1).map(|&(_, start, _)| start)).chain([bytecode.len()]).collect();
	(lines.iter().zip(ends))
		.map(|((line, start, code), end)| {
			let leaves = |span: &std::ops::Range<usize>| {
				span.clone()
					.any(|word| targets.get(&word).is_some_and(|target| !(*start..end).contains(target)))
			};
			let kept = (code.iter().enumerate().skip(1))
				.find(|(_, (opcode, span))| matches!(opcode, Opcode::Jmp | Opcode::JmpLoop) && leaves(span))
				.map_or(code.len(), |(i, _)| i);
			let words = code[..kept].iter().flat_map(|(_, span)| &words[span.clone()]).copied().collect();
			(*line, words)
		})
		.collect()
}

fn kept_lines(old: &[u32], old_locals: &[String], new: &[u32], new_locals: &[String]) -> Vec<(u32, u32)> {
	const MOST_CELLS: usize = 4_000_000;
	let (old, new) = (line_code(old, old_locals), line_code(new, new_locals));
	let same = |a: &(Option<u32>, Vec<Word>), b: &(Option<u32>, Vec<Word>)| a.0.is_some() == b.0.is_some() && a.1 == b.1;
	let prefix = old.iter().zip(&new).take_while(|(a, b)| same(a, b)).count();
	let suffix = (old[prefix..].iter().rev())
		.zip(new[prefix..].iter().rev())
		.take_while(|(a, b)| same(a, b))
		.count();
	let (old_mid, new_mid) = (&old[prefix..old.len() - suffix], &new[prefix..new.len() - suffix]);

	let mut pairs: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
	if !old_mid.is_empty() && !new_mid.is_empty() && old_mid.len() * new_mid.len() <= MOST_CELLS {
		let width = new_mid.len() + 1;
		let mut common = vec![0u32; (old_mid.len() + 1) * width];
		for i in (0..old_mid.len()).rev() {
			for j in (0..new_mid.len()).rev() {
				common[i * width + j] = if same(&old_mid[i], &new_mid[j]) {
					common[(i + 1) * width + j + 1] + 1
				} else {
					common[(i + 1) * width + j].max(common[i * width + j + 1])
				};
			}
		}
		let (mut i, mut j) = (0, 0);
		while i < old_mid.len() && j < new_mid.len() {
			if same(&old_mid[i], &new_mid[j]) {
				pairs.push((prefix + i, prefix + j));
				i += 1;
				j += 1;
			} else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
				i += 1;
			} else {
				j += 1;
			}
		}
	}
	pairs.extend((0..suffix).map(|i| (old.len() - suffix + i, new.len() - suffix + i)));

	let (old_paired, new_paired): (HashSet<usize>, HashSet<usize>) = pairs.iter().copied().unzip();
	let new_unique = unique_lines(&new, &new_paired);
	let mut moved: Vec<(usize, usize)> = (unique_lines(&old, &old_paired).into_iter())
		.filter_map(|(code, i)| Some((i, *new_unique.get(&code)?)))
		.collect();
	moved.sort_unstable();
	pairs.extend(moved);

	let mut lines = BTreeMap::new();
	for (i, j) in pairs {
		if let (Some(old_line), Some(new_line)) = (old[i].0, new[j].0) {
			lines.entry(old_line).or_insert(new_line);
		}
	}
	lines.into_iter().collect()
}

fn unique_lines<'b, 'a>(lines: &'b [(Option<u32>, Vec<Word<'a>>)], paired: &HashSet<usize>) -> HashMap<(bool, &'b [Word<'a>]), usize> {
	let mut found: HashMap<_, (usize, usize)> = HashMap::new();
	for (i, (line, code)) in lines.iter().enumerate() {
		found.entry((line.is_some(), code.as_slice())).or_insert((0, i)).0 += 1;
	}
	(found.into_iter())
		.filter(|(_, (count, i))| *count == 1 && !paired.contains(i))
		.map(|(code, (_, i))| (code, i))
		.collect()
}

fn map_line(line: u32, lines: &[(u32, u32)]) -> u32 {
	if line == 0 {
		return 0;
	}
	let mut sorted = lines.to_vec();
	sorted.sort_unstable();

	let known = match sorted.binary_search_by_key(&line, |(old, _)| *old) {
		Ok(i) => return sorted[i].1,
		Err(0) => sorted.first(),
		Err(i) => sorted.get(i - 1)
	};

	match known {
		Some(&(old, new)) => (line as i64 + new as i64 - old as i64) as u32,
		None => line
	}
}

fn debug_file(bytecode: &[u32]) -> Option<u32> {
	(bytecode.first() == Some(&Opcode::DbgFile.word()))
		.then(|| bytecode.get(1).copied())
		.flatten()
}

fn describe_assemble_error(e: &dmasm::assembler::AssembleError) -> String {
	use dmasm::assembler::AssembleError::*;
	let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
	match e {
		ProcNotFound(path) => format!("proc not found in the running world: {}", path),
		StringNotFound(s) => format!("could not create string {:?}", text(s)),
		VariableNameNotFound(name) => format!("variable not found in the running world: {}", text(name)),
		TypeNotFound(path) => format!("type not found in the running world: {}", path),
		ResourceNotFound(path) => format!("could not find file {}", path),
		InstanceNotFound(path) => format!("prefab instance not found: {}{{...}}", path),
		LabelNotFound(label) => format!("undefined label in compiled code: {}", label)
	}
}

fn variable_ids(name: &[u8]) -> Vec<u32> {
	let Ok(string) = crate::byond().string_ref_bytes(name) else {
		return vec![];
	};
	let id = string.id();

	unsafe {
		let entries = *raw_types::funcs::VARIABLE_NAME_ENTRIES;
		(0..*raw_types::funcs::VARIABLE_NAME_COUNT)
			.filter(|&i| *entries.add(i as usize) == id)
			.collect()
	}
}

#[derive(Default)]
struct GlobalUses {
	files: Vec<Vec<u8>>,
	has_lines: bool,
	uses: Vec<(Option<usize>, Vec<u8>, u32, u32)>
}

impl GlobalUses {
	fn read(bytecode: &[u32]) -> Self {
		let (nodes, _) = dmasm::disassembler::disassemble(bytecode, &mut LenientDisassembleEnv);
		Self::of_nodes(&nodes)
	}

	fn of_nodes<D>(nodes: &[Node<D>]) -> Self {
		let mut read = Self::default();
		let (mut file, mut line) = (None, 0);
		for node in nodes {
			let Node::Instruction(ins, _) = node else { continue };
			match ins {
				dmasm::Instruction::DbgFile(name) => {
					file = Some(read.files.iter().position(|known| *known == name.0).unwrap_or_else(|| {
						read.files.push(name.0.clone());
						read.files.len() - 1
					}));
				}
				dmasm::Instruction::DbgLine(at) => {
					line = *at;
					if line != 0 {
						read.has_lines = true;
					}
				}
				_ => {
					for var in ins.variables() {
						for global in var.globals() {
							if let Some(id) = global.id {
								read.uses.push((file, global.name.0.clone(), line, id));
							}
						}
					}
				}
			}
		}
		read
	}

	fn by_name(&self) -> HashMap<Vec<u8>, Vec<u32>> {
		let mut out: HashMap<Vec<u8>, Vec<u32>> = HashMap::new();
		for (_, name, _, id) in &self.uses {
			let ids = out.entry(name.clone()).or_default();
			if let Err(at) = ids.binary_search(id) {
				ids.insert(at, *id);
			}
		}
		out
	}

	fn ids_of(&self, name: &[u8]) -> Vec<u32> {
		self.uses.iter().filter(|(_, used, ..)| used == name).map(|(.., id)| *id).collect()
	}

	fn lines_of(&self, name: &[u8]) -> Option<Vec<(u32, u32)>> {
		let in_own_file = |file: &Option<usize>| !self.has_lines || *file == Some(0);
		(self.uses.iter())
			.filter(|(_, used, ..)| used == name)
			.map(|(file, _, line, id)| in_own_file(file).then_some((*line, *id)))
			.collect()
	}

	fn parsed_lines(&self, parsed: &[ParsedRead]) -> Vec<ParsedRead> {
		let lines = |read: &ParsedRead| {
			if self.has_lines {
				(read.first_line, read.last_line)
			} else {
				(0, 0)
			}
		};
		(parsed.iter())
			.map(|read| ParsedRead {
				first_line: lines(read).0,
				last_line: lines(read).1,
				of: read.of
			})
			.collect()
	}
}

#[derive(Default)]
struct ProcGlobals {
	by_name: HashMap<Vec<u8>, Vec<u32>>,
	locals: HashMap<Vec<u8>, HashMap<u32, u32>>,
	kept: HashMap<Vec<u8>, HashMap<u32, u32>>
}

impl ProcGlobals {
	fn new(uses: &GlobalUses, local_reads: &[LocalReads]) -> Self {
		let mut by_name = uses.by_name();
		let mut locals = HashMap::new();
		let mut kept = HashMap::new();
		for reads in local_reads {
			let name = reads.name.as_bytes().to_vec();
			kept.insert(name.clone(), reads.kept.iter().copied().collect());
			let ids = uses.ids_of(&name);
			let told = if reads.parsed.is_empty() {
				Self::told_apart(&ids, &reads.reads).or_else(|| {
					let [Some(nth), ..] = reads.reads[..] else {
						return None;
					};
					reads.reads.iter().all(|read| *read == Some(nth)).then(|| Self::only_local(&ids, nth))?
				})
			} else {
				uses.lines_of(&name)
					.and_then(|read| Self::told_apart_by_line(&read, &uses.parsed_lines(&reads.parsed)))
			};
			match told {
				Some((own, globals)) => {
					by_name.insert(name.clone(), globals);
					locals.insert(name, own);
				}
				None => {
					by_name.remove(&name);
					locals.insert(name, HashMap::new());
				}
			}
		}
		Self { by_name, locals, kept }
	}

	fn only_local(ids: &[u32], nth: u32) -> Option<(HashMap<u32, u32>, Vec<u32>)> {
		let [id, ..] = ids[..] else {
			return None;
		};
		ids.iter().all(|other| *other == id).then(|| (HashMap::from([(nth, id)]), vec![]))
	}

	fn told_apart(ids: &[u32], reads: &[Option<u32>]) -> Option<(HashMap<u32, u32>, Vec<u32>)> {
		if ids.len() != reads.len() {
			return None;
		}
		let mut own: HashMap<u32, u32> = HashMap::new();
		let mut globals = vec![];
		for (id, read) in ids.iter().zip(reads) {
			match read {
				Some(nth) => {
					if *own.entry(*nth).or_insert(*id) != *id {
						return None;
					}
				}
				None => {
					if let Err(at) = globals.binary_search(id) {
						globals.insert(at, *id);
					}
				}
			}
		}
		(!own.values().any(|id| globals.contains(id))).then_some((own, globals))
	}

	fn told_apart_by_line(read: &[(u32, u32)], parsed: &[ParsedRead]) -> Option<(HashMap<u32, u32>, Vec<u32>)> {
		let mut own: HashMap<u32, u32> = HashMap::new();
		let mut globals = vec![];
		for &(line, id) in read {
			let mut on_line = (parsed.iter())
				.filter(|read| (read.first_line..=read.last_line).contains(&line))
				.map(|read| read.of);
			let first = on_line.next()?;
			if on_line.any(|of| of != first) {
				continue;
			}
			match first {
				ReadOf::Local(nth) => {
					if *own.entry(nth).or_insert(id) != id {
						return None;
					}
				}
				ReadOf::Global => {
					if let Err(at) = globals.binary_search(&id) {
						globals.insert(at, id);
					}
				}
				ReadOf::Either => {}
			}
		}
		let slots: BTreeSet<u32> = own.values().copied().collect();
		(slots.len() == own.len() && !slots.iter().any(|id| globals.binary_search(id).is_ok())).then_some((own, globals))
	}

	fn local(&self, name: &[u8], nth: u32) -> Option<u32> {
		let old = self.kept.get(name)?.get(&nth)?;
		self.locals.get(name)?.get(old).copied()
	}
}

#[derive(Debug, PartialEq, Eq)]
enum GlobalSlot {
	Found(u32),
	Missing,
	Ambiguous(usize)
}

#[derive(Default)]
struct WorldGlobals {
	local_reads: HashMap<u32, Vec<LocalReads>>,
	shadowing: Vec<ShadowingProc>,
	root_names: Vec<String>,
	statics: statics::ProcStatics,
	type_owners: Option<HashMap<u32, u32>>,
	users: Option<HashMap<Vec<u8>, Vec<(u32, String)>>>,
	procs: HashMap<u32, (usize, u16, Rc<GlobalUses>)>
}

impl WorldGlobals {
	fn with_shadowing(shadowing: Vec<ShadowingProc>) -> Self {
		Self {
			shadowing,
			statics: PROC_STATICS.lock().unwrap().clone(),
			..Self::default()
		}
	}

	fn of_running_source() -> Self {
		let source = SOURCE_GLOBALS.lock().unwrap().clone();
		Self {
			shadowing: source.shadowing_procs,
			root_names: source.names,
			statics: PROC_STATICS.lock().unwrap().clone(),
			..Self::default()
		}
	}

	fn names_a_global(&self, name: &[u8]) -> Option<bool> {
		(!self.root_names.is_empty()).then(|| self.root_names.binary_search_by(|root| root.as_bytes().cmp(name)).is_ok())
	}

	fn of(&mut self, proc: &Proc) -> Rc<GlobalUses> {
		let (at, len) = unsafe { proc.bytecode_mut_ptr() };
		let at = at as usize;
		if let Some((_, _, read)) = self
			.procs
			.get(&proc.id().index())
			.filter(|(was_at, was_len, _)| *was_at == at && *was_len == len)
		{
			return read.clone();
		}
		let read = Rc::new(GlobalUses::read(&original_code(proc)));
		self.procs.insert(proc.id().index(), (at, len, read.clone()));
		read
	}

	fn globals_of(&mut self, proc: &Proc) -> ProcGlobals {
		let uses = self.of(proc);
		ProcGlobals::new(&uses, self.local_reads.get(&proc.id().index()).map_or(&[], Vec::as_slice))
	}

	fn global_slot(&mut self, name: &[u8]) -> GlobalSlot {
		if let Some(id) = added_global(&String::from_utf8_lossy(name)) {
			return GlobalSlot::Found(id);
		}
		let listed = unsafe { runtime_tables::global_var_ids() }.ok();
		let is_listed = |id: &u32| listed.as_ref().is_none_or(|listed| listed.contains(id));
		let mut slots = variable_ids(name);
		if name == b"vars" {
			slots.retain(|id| !is_listed(id));
			if slots.len() > 1 {
				let read: BTreeSet<u32> = self.users(name).iter().map(|(id, _)| *id).collect();
				slots.retain(|id| read.contains(id));
			}
			return Self::only(&slots, &BTreeSet::new());
		}
		slots.retain(is_listed);
		let type_owners = self.type_owners().clone();
		let read_as_global = self.statics.global_reads.get(name).cloned().unwrap_or_default();
		let mut shadowing_evidence = vec![];
		if slots.len() > 1 && (!self.statics.initialized || self.statics.has_unresolved(name)) {
			let shadowing: Vec<ShadowingProc> = (self.shadowing.iter()).filter(|proc| proc.global.as_bytes() == name).cloned().collect();
			for shadowing in shadowing {
				let Ok(proc) = find(&shadowing.proc) else {
					continue;
				};
				if let Some(evidence) = Self::own_and_global_slots(&self.of(&proc), name, &shadowing) {
					shadowing_evidence.push(evidence);
				}
			}
		}
		resolve_global_slot(slots, &type_owners, &self.statics.owned_ids, read_as_global, shadowing_evidence)
	}

	fn own_static(&mut self, proc: &Proc, name: &[u8]) -> Result<Option<u32>, Unresolved> {
		if self.statics.initialized {
			let declared = self.statics.proc_slots(proc.id().index(), name);
			return match declared[..] {
				[] => Ok(None),
				[(_, Some(id))] => Ok(Some(id)),
				[(_, None)] => Err(Unresolved::NotFound),
				_ => {
					let distinct: BTreeSet<u32> = declared.iter().filter_map(|&(_, id)| id).collect();
					if distinct.is_empty() {
						Err(Unresolved::NotFound)
					} else {
						Err(Unresolved::Ambiguous(declared.len()))
					}
				}
			};
		}
		let uses = self.of(proc);
		let read: BTreeSet<u32> = uses.ids_of(name).into_iter().collect();
		let mut own: BTreeSet<u32> = read.iter().copied().filter(|id| self.statics.owned_ids.contains(id)).collect();
		if self.names_a_global(name) == Some(false) {
			let owners = self.type_owners().clone();
			own.extend(read.into_iter().filter(|id| !owners.contains_key(id)));
		} else if let Some(shadowing) = (self.shadowing.iter())
			.find(|shadowing| shadowing.global.as_bytes() == name && find(&shadowing.proc).is_ok_and(|found| found.id() == proc.id()))
			.cloned()
		{
			let (slots, _) = Self::own_and_global_slots(&uses, name, &shadowing).ok_or(Unresolved::NotFound)?;
			own.extend(slots);
			if own.is_empty() {
				return Err(Unresolved::NotFound);
			}
		}
		match own.len() {
			0 => Ok(None),
			1 => Ok(own.first().copied()),
			slots => Err(Unresolved::Ambiguous(slots))
		}
	}

	fn only(slots: &[u32], read_as_global: &BTreeSet<u32>) -> GlobalSlot {
		match slots {
			[id] => GlobalSlot::Found(*id),
			[] => GlobalSlot::Missing,
			_ => match slots.iter().filter(|id| read_as_global.contains(id)).collect::<Vec<_>>()[..] {
				[id] => GlobalSlot::Found(*id),
				_ => GlobalSlot::Ambiguous(slots.len())
			}
		}
	}

	fn own_and_global_slots(uses: &GlobalUses, name: &[u8], shadowing: &ShadowingProc) -> Option<(Vec<u32>, Vec<u32>)> {
		let ids = uses.ids_of(name);
		let only_own = if shadowing.parsed.is_empty() {
			!ids.is_empty() && ids.len() == shadowing.reads.len() && shadowing.reads.iter().all(Option::is_some)
		} else {
			let parsed = uses.parsed_lines(&shadowing.parsed);
			let on_parsed_lines =
				(uses.lines_of(name)?.iter()).all(|(line, _)| parsed.iter().any(|read| (read.first_line..=read.last_line).contains(line)));
			on_parsed_lines && shadowing.parsed.iter().all(|read| matches!(read.of, ReadOf::Local(_)))
		};
		if only_own {
			return Some((ids, vec![]));
		}
		let (own, globals) = if shadowing.parsed.is_empty() {
			ProcGlobals::told_apart(&ids, &shadowing.reads)?
		} else {
			ProcGlobals::told_apart_by_line(&uses.lines_of(name)?, &uses.parsed_lines(&shadowing.parsed))?
		};
		Some((own.into_values().collect(), globals))
	}

	fn type_owners(&mut self) -> &HashMap<u32, u32> {
		self.type_owners.get_or_insert_with(type_static_owners)
	}

	fn users(&mut self, name: &[u8]) -> &[(u32, String)] {
		let map = self.users.get_or_insert_with(|| {
			let mut map: HashMap<Vec<u8>, Vec<(u32, String)>> = HashMap::new();
			let mut id = 0;
			while let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) {
				for (name, ids) in GlobalUses::read(&original_code(&proc)).by_name() {
					map.entry(name)
						.or_default()
						.extend(ids.into_iter().map(|id| (id, proc.path().to_owned())));
				}
				id += 1;
			}
			map
		});
		map.get(name).map_or(&[], |users| users.as_slice())
	}
}

fn resolve_global_slot(
	mut slots: Vec<u32>,
	type_owners: &HashMap<u32, u32>,
	owned_ids: &BTreeSet<u32>,
	mut read_as_global: BTreeSet<u32>,
	shadowing: impl IntoIterator<Item = (Vec<u32>, Vec<u32>)>
) -> GlobalSlot {
	if slots.len() > 1 {
		slots.retain(|id| !type_owners.contains_key(id) && (!owned_ids.contains(id) || read_as_global.contains(id)));
	}
	if slots.len() > 1 {
		let mut shadowing_own = BTreeSet::new();
		for (own, globals) in shadowing {
			shadowing_own.extend(own);
			read_as_global.extend(globals);
		}
		slots.retain(|id| !shadowing_own.contains(id) || read_as_global.contains(id));
	}
	WorldGlobals::only(&slots, &read_as_global)
}

struct ReloadEnv<'a> {
	proc_globals: ProcGlobals,
	world_globals: &'a mut WorldGlobals,
	pending: &'a Pending,
	new_statics: StaticSlots,
	known: StaticSlots,
	target_proc: Option<u32>,
	instances: &'a mut StagedInstances,
	strings: CodeStrings,
	error: Option<String>
}

impl ReloadEnv<'_> {
	fn proc_statics_read(&mut self, nodes: &[Node]) -> StaticSlots {
		let mut found = HashMap::new();
		for node in nodes {
			let Node::Instruction(ins, _) = node else {
				continue;
			};
			for var in ins.variables() {
				for global in var.globals() {
					let Some(scope @ StaticScope::Proc { .. }) = &global.scope else {
						continue;
					};
					let id = dmasm::assembler::AssembleEnv::get_global_index(self, &global.name.0, Some(scope));
					self.error = None;
					if let Some(id) = id {
						found.insert(
							StaticKey {
								scope: scope.clone(),
								name: global.name.0.clone()
							},
							id
						);
					}
				}
			}
		}
		found
	}
}

impl dmasm::assembler::AssembleEnv for ReloadEnv<'_> {
	fn get_string_index(&mut self, string: &[u8]) -> Option<u32> {
		self.strings.intern(string)
	}

	fn get_variable_name_index(&mut self, name: &[u8]) -> Option<u32> {
		variable_name_index(name)
	}

	fn get_proc_index(&mut self, path: &str) -> Option<u32> {
		match self.pending.proc_named(path) {
			Named::Proc(id) => Some(id),
			Named::Unchanged => AssembleEnv::proc_index(path),
			Named::Removed => {
				self.error = Some(removed_proc(path));
				None
			}
		}
	}

	fn get_type(&mut self, path: &str) -> Option<(u8, u32)> {
		match self.pending.proc_named(path) {
			Named::Proc(id) => Some((raw_types::values::ValueTag::ProcRef.0, id)),
			Named::Unchanged => AssembleEnv::type_of(path),
			Named::Removed => {
				let found = removed_path_type(path);
				if found.is_none() {
					self.error = Some(removed_proc(path));
				}
				found
			}
		}
	}

	fn get_resource_index(&mut self, path: &str) -> Option<u32> {
		AssembleEnv::resource_index(path)
	}

	fn has_caller_and_callee(&self) -> bool {
		crate::has_caller_and_callee()
	}

	fn get_instance(&mut self, path: &str, init: &[u32]) -> Option<u32> {
		let Some(value) = AssembleEnv::type_of(path) else {
			self.error = Some(format!("type {} not found in the running world", path));
			return None;
		};
		match self.instances.find_or_add(path, value, init) {
			Ok(id) => Some(id),
			Err(e) => {
				self.error = Some(format!("{}{{...}}: {}", path, e));
				None
			}
		}
	}

	fn get_global_index(&mut self, name: &[u8], scope: Option<&StaticScope>) -> Option<u32> {
		let shown = String::from_utf8_lossy(name).into_owned();
		let key = StaticKey {
			scope: scope.cloned().unwrap_or_default(),
			name: name.to_vec()
		};
		if let Some(&id) = self.known.get(&key) {
			return Some(id);
		}

		if let Some(StaticScope::Proc { nth, .. }) = scope {
			let id = self.new_statics.get(&key).copied().or_else(|| {
				match self.target_proc.map_or(statics::SlotLookup::Absent, |proc_id| {
					self.world_globals.statics.slot(proc_id, name, *nth)
				}) {
					statics::SlotLookup::Resolved(id) => Some(id),
					statics::SlotLookup::Unresolved { .. } => None,
					statics::SlotLookup::Absent => (!self.world_globals.statics.initialized)
						.then(|| self.proc_globals.local(name, *nth))
						.flatten()
				}
			});
			if id.is_none() {
				self.error = Some(format!(
					"static local {}: cannot find its storage in the running world. Rebuild to use it",
					shown
				));
			}
			return id;
		}

		if let Some(&id) = self.pending.globals.get(&key) {
			return Some(id);
		}

		if scope == Some(&StaticScope::Global) {
			return match self.world_globals.global_slot(name) {
				GlobalSlot::Found(id) => Some(id),
				GlobalSlot::Missing => {
					self.error = Some(format!("global variable not found in the running world: {}", shown));
					None
				}
				GlobalSlot::Ambiguous(slots) => {
					self.error = Some(format!(
						"ambiguous variable: {} runtime slots share the name {} in the world",
						slots, shown
					));
					None
				}
			};
		}

		let mut candidates = variable_ids(name);
		if candidates.len() > 1 {
			let globals: Vec<u32> = (candidates.iter().copied())
				.filter(|id| !self.world_globals.statics.owned_ids.contains(id))
				.collect();
			if !globals.is_empty() {
				candidates = globals;
			}
		}
		match candidates.len() {
			0 => {
				self.error = Some(format!("global variable not found in the running world: {}", shown));
				return None;
			}
			1 => return Some(candidates[0]),
			_ => {}
		}

		let declaring = match scope {
			Some(StaticScope::Type(path)) => Some(path.as_str()),
			_ => None
		};
		if let Some(id) = declaring.and_then(|ty| declared_global(ty, &shown)) {
			return Some(id);
		}

		if let Some([id]) = self.proc_globals.by_name.get(name).map(Vec::as_slice) {
			return Some(*id);
		}

		let users = self.world_globals.users(name);
		let ids: BTreeSet<u32> = users.iter().map(|(id, _)| *id).collect();
		if ids.len() == 1 {
			return ids.first().copied();
		}
		if let Some(ty) = declaring {
			let prefix = format!("{}/", ty);
			let ids: BTreeSet<u32> = users.iter().filter(|(_, path)| path.starts_with(&prefix)).map(|(id, _)| *id).collect();
			if ids.len() == 1 {
				return ids.first().copied();
			}
		}

		self.error = Some(format!(
			"ambiguous variable: {} runtime slots share the name {} in {}",
			candidates.len(),
			shown,
			declaring.unwrap_or("the world")
		));
		None
	}
}

fn declared_global(path: &str, name: &str) -> Option<u32> {
	let type_id = find_type(path).ok()?;
	let name = crate::byond().string_ref(name).ok()?.id().index();
	let declared = unsafe { runtime_tables::misc_words(runtime_tables::type_field(type_id, type_fields::DECLARED_VARS).ok()?) }?;
	let found: Vec<u32> = declared
		.chunks(2)
		.filter(|c| {
			c.len() == 2 && c[1] & (var_flags::STATIC | var_flags::CONST) != 0 && unsafe { runtime_tables::variable_name(c[0]) } == Some(name)
		})
		.map(|c| c[0])
		.collect();
	match found[..] {
		[id] => Some(id),
		_ => None
	}
}

struct LenientDisassembleEnv;

impl dmasm::disassembler::DisassembleEnv for LenientDisassembleEnv {
	fn get_string_data(&mut self, index: u32) -> Option<Vec<u8>> {
		crate::DisassembleEnv { byond: crate::byond() }.get_string_data(index)
	}

	fn get_variable_name(&mut self, index: u32) -> Option<Vec<u8>> {
		crate::DisassembleEnv { byond: crate::byond() }.get_variable_name(index)
	}

	fn get_proc_name(&mut self, index: u32) -> Option<String> {
		crate::DisassembleEnv { byond: crate::byond() }
			.get_proc_name(index)
			.or_else(|| Some(format!("<proc {}>", index)))
	}

	fn value_to_string_data(&mut self, tag: u32, data: u32) -> Option<Vec<u8>> {
		crate::DisassembleEnv { byond: crate::byond() }
			.value_to_string_data(tag, data)
			.or_else(|| Some(format!("<value {:#x} {}>", tag, data).into_bytes()))
	}

	fn has_caller_and_callee(&self) -> bool {
		crate::has_caller_and_callee()
	}
}

#[cfg(test)]
mod tests {
	use std::collections::HashSet;

	use auxtools_protocol::{
		ParsedRead,
		ReadOf::{self, Either, Global, Local}
	};

	use super::{collect_builtin_receiver_members, kept_lines, map_line, receiver_proc_visible, remap_lines, ProcGlobals, ReceiverMembers};

	fn by_line(read: &[(u32, u32)], parsed: &[(u32, u32, ReadOf)]) -> Option<(Vec<(u32, u32)>, Vec<u32>)> {
		let parsed: Vec<ParsedRead> = (parsed.iter())
			.map(|&(first_line, last_line, of)| ParsedRead { first_line, last_line, of })
			.collect();
		let (own, globals) = ProcGlobals::told_apart_by_line(read, &parsed)?;
		let mut own: Vec<(u32, u32)> = own.into_iter().collect();
		own.sort_unstable();
		Some((own, globals))
	}

	#[test]
	fn a_slot_read_on_a_line_that_reads_only_one_local_is_that_local_s() {
		let read = [(5, 70), (6, 70), (6, 12), (7, 12)];
		let parsed = [(5, 5, Local(0)), (6, 6, Local(0)), (6, 6, Global), (7, 7, Global)];
		assert_eq!(by_line(&read, &parsed), Some((vec![(0, 70)], vec![12])));
		let blocks = [(4, 81), (8, 82), (9, 82)];
		let parsed = [(4, 4, Local(0)), (8, 8, Local(1)), (9, 9, Local(1)), (10, 10, Local(1))];
		assert_eq!(by_line(&blocks, &parsed), Some((vec![(0, 81), (1, 82)], vec![])));
	}

	#[test]
	fn a_read_counts_on_every_line_of_its_statement() {
		let parsed = [(28, 30, Local(0)), (28, 30, Global), (31, 31, Local(0))];
		assert_eq!(by_line(&[(29, 70), (29, 12), (31, 70)], &parsed), Some((vec![(0, 70)], vec![])));
		let parsed = [(48, 49, Local(0)), (49, 49, Global)];
		assert_eq!(by_line(&[(49, 12), (49, 12)], &parsed), Some((vec![], vec![])));
	}

	#[test]
	fn a_slot_read_on_a_line_with_no_parsed_read_tells_nothing_apart() {
		assert_eq!(by_line(&[(5, 70), (9, 12)], &[(5, 5, Local(0)), (6, 8, Global)]), None);
	}

	#[test]
	fn slots_that_disagree_with_the_parsed_reads_tell_nothing_apart() {
		assert_eq!(by_line(&[(5, 70), (6, 71)], &[(5, 5, Local(0)), (6, 6, Local(0))]), None);
		assert_eq!(by_line(&[(5, 70), (6, 70)], &[(5, 5, Local(0)), (6, 6, Local(1))]), None);
		assert_eq!(by_line(&[(5, 70), (6, 70)], &[(5, 5, Local(0)), (6, 6, Global)]), None);
	}

	#[test]
	fn a_slot_read_only_on_lines_that_read_both_or_either_stays_unknown() {
		let parsed = [(5, 5, Local(0)), (5, 5, Global), (6, 6, Either)];
		assert_eq!(by_line(&[(5, 70), (5, 12), (6, 13)], &parsed), Some((vec![], vec![])));
		assert_eq!(by_line(&[], &parsed), Some((vec![], vec![])));
	}

	fn names(names: &[&str]) -> Vec<String> {
		names.iter().map(|name| name.to_string()).collect()
	}

	#[test]
	fn code_without_a_line_stays_on_line_zero() {
		assert_eq!(map_line(0, &[(10, 12), (14, 20)]), 0);
		assert_eq!(map_line(0, &[(10, 8)]), 0);
	}

	#[test]
	fn lines_move_with_the_closest_known_line_above() {
		let lines = [(10, 12), (14, 20)];
		assert_eq!(map_line(10, &lines), 12);
		assert_eq!(map_line(14, &lines), 20);
		assert_eq!(map_line(11, &lines), 13);
		assert_eq!(map_line(16, &lines), 22);
		assert_eq!(map_line(5, &lines), 7);
		assert_eq!(map_line(5, &[]), 5);
	}

	#[test]
	fn renumbers_dbgline_operands_only() {
		let dbgline = dmasm::Opcode::DbgLine.word();
		let push_int = dmasm::Opcode::PushInt.word();
		let ret = dmasm::Opcode::Ret.word();
		let bytecode = [dbgline, 10, push_int, 10, dbgline, 11, ret];
		let moved = remap_lines(&bytecode, &[(10, 15), (11, 16)]).unwrap();
		assert_eq!(moved, [dbgline, 15, push_int, 10, dbgline, 16, ret]);
		assert_eq!(remap_lines(&bytecode, &[(10, 10), (11, 11)]), None);
	}

	#[test]
	fn renumbers_the_lines_of_the_first_file_only() {
		let dbgfile = dmasm::Opcode::DbgFile.word();
		let dbgline = dmasm::Opcode::DbgLine.word();
		let ret = dmasm::Opcode::Ret.word();
		let bytecode = [dbgfile, 1, dbgline, 85, dbgfile, 2, dbgline, 21, dbgfile, 1, dbgline, 85, ret];
		let moved = remap_lines(&bytecode, &[(84, 86), (85, 87)]).unwrap();
		assert_eq!(moved, [dbgfile, 1, dbgline, 87, dbgfile, 2, dbgline, 21, dbgfile, 1, dbgline, 87, ret]);
	}

	#[test]
	fn keeps_lines_whose_code_differs_only_in_local_slots_and_jumps() {
		use dmasm::Opcode::*;
		const LOCAL: u32 = 0xFFDA;
		let (line, push, set, get, jmp, ret) = (DbgLine.word(), PushInt.word(), SetVar.word(), GetVar.word(), Jmp.word(), Ret.word());
		let old = [
			line, 10, push, 1, set, LOCAL, 0, line, 11, push, 2, set, LOCAL, 1, line, 12, get, LOCAL, 1, jmp, 7, ret
		];
		let new = [
			line, 10, push, 1, set, LOCAL, 0, line, 11, push, 0, set, LOCAL, 1, line, 12, push, 2, set, LOCAL, 2, line, 13, get, LOCAL, 2, jmp, 14,
			ret
		];
		assert_eq!(kept_lines(&old, &names(&["a", "b"]), &new, &names(&["a", "c", "b"])), [
			(10, 10),
			(11, 12),
			(12, 13)
		]);
	}

	#[test]
	fn keeps_both_of_two_swapped_lines() {
		use dmasm::Opcode::*;
		const LOCAL: u32 = 0xFFDA;
		let (line, push, set, ret) = (DbgLine.word(), PushInt.word(), SetVar.word(), Ret.word());
		let statement = |number: u32, value: u32| [line, number, push, value, set, LOCAL, 0];
		let code = |values: [u32; 4]| -> Vec<u32> {
			(values.iter().zip(10..))
				.flat_map(|(&value, number)| statement(number, value))
				.chain([ret])
				.collect()
		};
		assert_eq!(kept_lines(&code([1, 2, 3, 4]), &names(&["a"]), &code([1, 3, 2, 4]), &names(&["a"])), [
			(10, 10),
			(11, 12),
			(12, 11),
			(13, 13)
		]);
	}

	#[test]
	fn keeps_a_line_moved_to_the_end_of_a_loop_body() {
		use dmasm::Opcode::*;
		const LOCAL: u32 = 0xFFDA;
		let (line, push, set, get, jz, back, ret) = (
			DbgLine.word(),
			PushInt.word(),
			SetVar.word(),
			GetVar.word(),
			Jz.word(),
			JmpLoop.word(),
			Ret.word()
		);
		let header = [line, 10, push, 0, set, LOCAL, 0];
		let moved = |value: u32| [line, 0, push, value, set, LOCAL, 1];
		let guard = [line, 0, get, LOCAL, 0, jz, 28];
		let body = |first: [u32; 7], second: [u32; 7], third: [u32; 7]| -> Vec<u32> {
			let mut code: Vec<u32> = [header, first, second, third].concat();
			for (number, at) in [(11, 7), (12, 14), (13, 21)] {
				code[at + 1] = number;
			}
			code.extend([back, 2, line, 14, ret]);
			code
		};
		let old = body(moved(5), guard, moved(2));
		let new = body(guard, moved(2), moved(5));
		assert_eq!(kept_lines(&old, &names(&["a", "b"]), &new, &names(&["a", "b"])), [
			(10, 10),
			(11, 13),
			(12, 11),
			(13, 12),
			(14, 14)
		]);
	}

	#[test]
	fn keeps_a_line_moved_to_the_end_of_an_if_with_an_else() {
		use dmasm::Opcode::*;
		const LOCAL: u32 = 0xFFDA;
		let (line, push, set, get, jz, jmp, ret) = (
			DbgLine.word(),
			PushInt.word(),
			SetVar.word(),
			GetVar.word(),
			Jz.word(),
			Jmp.word(),
			Ret.word()
		);
		let header = [line, 10, push, 0, set, LOCAL, 0];
		let moved = |value: u32| [line, 0, push, value, set, LOCAL, 1];
		let guard = [line, 0, get, LOCAL, 0, jz, 30];
		let body = |first: [u32; 7], second: [u32; 7], third: [u32; 7]| -> Vec<u32> {
			let mut code: Vec<u32> = [header, first, second, third].concat();
			for (number, at) in [(11, 7), (12, 14), (13, 21)] {
				code[at + 1] = number;
			}
			code.extend([jmp, 37, line, 15, push, 3, set, LOCAL, 1, line, 16, get, LOCAL, 1, ret]);
			code
		};
		let old = body(moved(5), guard, moved(2));
		let new = body(guard, moved(2), moved(5));
		assert_eq!(kept_lines(&old, &names(&["a", "b"]), &new, &names(&["a", "b"])), [
			(10, 10),
			(11, 13),
			(12, 11),
			(13, 12),
			(15, 15),
			(16, 16)
		]);
	}

	#[test]
	fn keeps_a_line_moved_to_the_end_of_a_spawn_block() {
		use dmasm::Opcode::*;
		const LOCAL: u32 = 0xFFDA;
		let (line, push, set, add, sub, get, spawn, ret, end) = (
			DbgLine.word(),
			PushInt.word(),
			SetVar.word(),
			AugAdd.word(),
			AugSub.word(),
			GetVar.word(),
			Spawn.word(),
			Ret.word(),
			End.word()
		);
		let old = [
			line, 10, push, 1, set, LOCAL, 0, line, 11, push, 2, add, LOCAL, 0, line, 12, push, 1, sub, LOCAL, 0, line, 13, get, LOCAL, 0, ret, end
		];
		let new = [
			line, 10, push, 1, set, LOCAL, 0, line, 11, push, 10, spawn, 21, line, 12, push, 2, add, LOCAL, 0, end, line, 13, push, 1, sub, LOCAL, 0,
			line, 14, get, LOCAL, 0, ret, end
		];
		assert_eq!(kept_lines(&old, &names(&["total"]), &new, &names(&["total"])), [
			(10, 10),
			(11, 12),
			(12, 13),
			(13, 14)
		]);
	}

	#[test]
	fn mutable_appearance_receiver_members_respect_hidden_builtins_in_conditions() {
		let build_members = |byond: dmasm::ByondVersion, owner: &str, runtime_procs: &[(&str, &str)]| {
			let builtins = dmasm::compiler::builtin_object_tree(byond);
			let concrete_types: HashSet<String> = [owner.to_owned()].into_iter().collect();
			let mut ancestor_types: HashSet<String> = ["/image".to_owned(), "/datum".to_owned()].into_iter().collect();
			if owner != "/mutable_appearance" {
				ancestor_types.insert("/mutable_appearance".to_owned());
			}
			let concrete_builtin_bases: HashSet<String> = ["/mutable_appearance".to_owned()].into_iter().collect();
			let mut vars: HashSet<String> = ["user_img_var".to_owned()].into_iter().collect();
			let mut procs = HashSet::new();
			collect_builtin_receiver_members(builtins, &concrete_builtin_bases, &mut vars, &mut procs);
			for &(proc_owner, name) in runtime_procs {
				if receiver_proc_visible(builtins, Some("/mutable_appearance"), &concrete_types, &ancestor_types, proc_owner, name) {
					procs.insert(name.to_owned());
				}
			}
			ReceiverMembers::Known { vars, procs }
		};

		let check_cond = |byond: dmasm::ByondVersion, members: &ReceiverMembers, expr: &str| {
			let has_src_var = |name: &str| members.has_var(name);
			let has_src_proc = |name: &str| members.has_proc(name);
			let no_static = |_name: &str| None;
			let no_global = |_name: &str| None;
			let no_proc_ref = |_ty: &str, _name: &str| Err(String::new());
			let no_proc_path = |_path: &str| None;
			let scope = dmasm::compiler::ExprScope {
				static_local: &no_static,
				has_src_var: &has_src_var,
				has_src_proc: &has_src_proc,
				global: &no_global,
				globals: "globals",
				proc_ref: &no_proc_ref,
				proc_path: &no_proc_path
			};
			dmasm::compiler::compile_expr_in(expr, &[".", "usr", "src", "args", "globals"], Some(&scope), byond)
		};

		let b516 = dmasm::ByondVersion::new(516, 1689);
		let b1643 = dmasm::ByondVersion::new(515, 1643);
		let b1637 = dmasm::ByondVersion::new(515, 1637);
		let runtime_procs = [("/image", "New"), ("/image", "Bump"), ("/datum", "Read"), ("/image", "user_img_proc")];

		for owner in ["/mutable_appearance", "/mutable_appearance/sub"] {
			let m516 = build_members(b516, owner, &runtime_procs);
			for hidden in ["contents", "loc", "x", "y", "z"] {
				assert!(!m516.has_var(hidden), "{}: 516 {}", owner, hidden);
				assert!(check_cond(b516, &m516, hidden).is_err(), "{}: 516 cond {}", owner, hidden);
			}
			for visible in ["vis_flags", "vis_locs", "pixloc", "alpha", "user_img_var"] {
				assert!(m516.has_var(visible), "{}: 516 {}", owner, visible);
				assert!(check_cond(b516, &m516, visible).is_ok(), "{}: 516 cond {}", owner, visible);
			}
			assert!(m516.has_proc("New"));
			assert!(m516.has_proc("Bump"));
			assert!(m516.has_proc("user_img_proc"));

			let m1643 = build_members(b1643, owner, &runtime_procs);
			for hidden_proc in ["New", "Del", "Read", "Topic", "Write", "Bump", "Move"] {
				assert!(!m1643.has_proc(hidden_proc), "{}: 1643 {}", owner, hidden_proc);
			}
			assert!(m1643.has_proc("user_img_proc"));
			assert!(m1643.has_var("user_img_var"));
			assert!(!m1643.has_var("loc"));
			assert!(m1643.has_var("vis_flags"));

			let m1637 = build_members(b1637, owner, &runtime_procs);
			assert!(m1637.has_var("loc"));
			assert!(m1637.has_var("bounds"));
			assert!(!m1637.has_var("vis_flags"));
			assert!(m1637.has_proc("Click"));
		}

		let sub_1643 = build_members(b1643, "/mutable_appearance/sub", &[("/mutable_appearance", "New")]);
		assert!(sub_1643.has_proc("New"));
	}

	#[test]
	fn global_slot_keeps_proven_global_under_contradictory_shadowing() {
		use super::{resolve_global_slot, GlobalSlot};
		use std::collections::{BTreeSet, HashMap};

		let got = resolve_global_slot(vec![70, 71], &HashMap::new(), &BTreeSet::new(), BTreeSet::from([70]), vec![(
			vec![70],
			vec![]
		)]);
		assert_eq!(got, GlobalSlot::Found(70));

		let got = resolve_global_slot(vec![70, 71], &HashMap::new(), &BTreeSet::new(), BTreeSet::new(), vec![
			(vec![70], vec![]),
			(vec![], vec![70]),
		]);
		assert_eq!(got, GlobalSlot::Found(70));
	}

	#[test]
	fn new_statics_refuses_non_replaceable_unresolved_kept_slot_and_allows_replaceable_literals() {
		use super::{
			new_statics,
			statics::{self, unresolved_needs_refusal},
			AddedVars, CodeStrings, ConstValue, HashMap, Pending, ProcKey, ProcReload, StagedInstances, StaticScope
		};
		let mut proc_statics = statics::ProcStatics {
			initialized: true,
			..statics::ProcStatics::new()
		};
		proc_statics
			.slots
			.insert((7, b"kept".to_vec(), 0), statics::SlotState::Unresolved { replaceable: false });
		let literal_static = dmasm::reload::StaticVar {
			name: "kept".to_owned(),
			scope: StaticScope::Proc {
				path: "/proc/p".to_owned(),
				nth: 0
			},
			value: Some(ConstValue::Number(1.0)),
			init: None,
			constant: false
		};
		let const_local = dmasm::reload::StaticVar {
			constant: true,
			..literal_static.clone()
		};
		let computed_static = dmasm::reload::StaticVar {
			value: None,
			..literal_static.clone()
		};
		assert!(unresolved_needs_refusal(false, &literal_static));
		assert!(unresolved_needs_refusal(false, &const_local));
		assert!(unresolved_needs_refusal(true, &computed_static));
		assert!(!unresolved_needs_refusal(true, &literal_static));
		assert!(!unresolved_needs_refusal(true, &const_local));

		let code = ProcReload {
			proc: ProcKey {
				path: "/proc/p".to_owned(),
				override_id: 0
			},
			nodes: vec![],
			locals: vec![],
			params: vec![],
			settings: None,
			statics: vec![literal_static],
			warnings: vec![]
		};
		let pending = Pending::default();
		let mut added = AddedVars {
			first: 100,
			vars: vec![],
			param_names: HashMap::new(),
			run_once: vec![],
			in_lists_before: 0,
			in_lists: vec![],
			instances: StagedInstances::default(),
			statics: HashMap::new(),
			owned_statics: HashMap::new(),
			new_proc_ids: HashMap::new(),
			const_values: vec![],
			code_strings: CodeStrings::default()
		};
		let err = new_statics(&code, Some(7), &mut proc_statics, &pending, &mut added)
			.expect_err("non-replaceable unresolved kept static must be refused rather than allocated");
		assert!(err.contains("cannot find its storage"), "unexpected error: {}", err);
		assert!(added.vars.is_empty());
		assert!(added.owned_statics.is_empty());
		assert!(added.statics.is_empty());
	}

	#[test]
	fn owned_slots_keeps_two_new_overrides_with_same_static_distinct() {
		use super::{owned_slots, HashMap, ProcKey, ProcReload, StaticScope, WorldGlobals};
		use dmasm::{
			reload::{GlobalInit, StaticOwner},
			GlobalVar, Instruction, Node, Variable
		};

		let set_st = || {
			Node::Instruction(
				Instruction::SetVar(Variable::Global(GlobalVar::named(
					b"st",
					Some(StaticScope::Proc {
						path: "/datum/ov/get".to_owned(),
						nth: 0
					})
				))),
				()
			)
		};
		let k1 = ProcKey {
			path: "/datum/ov/get".to_owned(),
			override_id: 1
		};
		let k2 = ProcKey {
			path: "/datum/ov/get".to_owned(),
			override_id: 2
		};
		let init = GlobalInit {
			code: ProcReload {
				proc: ProcKey {
					path: "(global init)".to_owned(),
					override_id: 0
				},
				nodes: vec![
					Node::Instruction(Instruction::PushInt(100), ()),
					set_st(),
					Node::Instruction(Instruction::PushInt(200), ()),
					set_st(),
				],
				locals: vec![],
				params: vec![],
				settings: None,
				statics: vec![],
				warnings: vec![]
			},
			table: 0,
			owners: vec![
				Some(StaticOwner { proc: k1.clone(), new: true }),
				Some(StaticOwner { proc: k2.clone(), new: true }),
			]
		};
		let new_proc_ids = HashMap::from([(k1, 200), (k2, 201)]);
		let new_statics = HashMap::from([
			(
				super::ProcStaticKey {
					proc_id: 200,
					name: b"st".to_vec(),
					nth: 0
				},
				Some(501)
			),
			(
				super::ProcStaticKey {
					proc_id: 201,
					name: b"st".to_vec(),
					nth: 0
				},
				Some(502)
			)
		]);
		let mut world_globals = WorldGlobals::default();
		let (resolved, waits) = owned_slots(&init, &mut world_globals, &new_statics, &new_proc_ids).expect("owned_slots failed");
		assert_eq!(waits, vec![false, false]);
		let ids: Vec<Option<u32>> = resolved
			.code
			.nodes
			.iter()
			.filter_map(|node| match node {
				Node::Instruction(Instruction::SetVar(Variable::Global(global)), _) => Some(global.id),
				_ => None
			})
			.collect();
		assert_eq!(ids, vec![Some(501), Some(502)]);
	}

	#[test]
	fn early_owned_slots_defers_new_sibling_reading_replaceable_static_and_rejects_invalid_reads() {
		use dmasm::{
			reload::{GlobalInit, ProcReload, StaticOwner},
			GlobalVar, Instruction, Node, Variable
		};

		use super::{early_owned_slots, statics, HashMap, ProcKey, StaticScope, WorldGlobals};

		let proc_key = ProcKey {
			path: "/p".to_owned(),
			override_id: 0
		};
		let pre_overrides = HashMap::from([("/p".to_owned(), vec![Some(10)])]);
		let mut base = statics::ProcStatics {
			initialized: true,
			..statics::ProcStatics::new()
		};
		base.record_owned(10, b"early".to_vec(), 0, 50);
		base.slots
			.insert((10, b"rep".to_vec(), 0), statics::SlotState::Unresolved { replaceable: true });
		base.slots
			.insert((10, b"fixed".to_vec(), 0), statics::SlotState::Unresolved { replaceable: false });

		let mut staged = statics::StagedDeferred::from_live(&base);
		staged.allocated_later.insert((10, b"rep".to_vec(), 0));
		staged.allocated_later.insert((10, b"dep".to_vec(), 0));

		let proc_var = |name: &[u8]| {
			Variable::Global(GlobalVar::named(
				name,
				Some(StaticScope::Proc {
					path: "/p".to_owned(),
					nth: 0
				})
			))
		};
		let make_init = |nodes: Vec<Node>, owners: Vec<Option<StaticOwner>>| GlobalInit {
			code: ProcReload {
				proc: ProcKey {
					path: "(global init)".to_owned(),
					override_id: 0
				},
				nodes,
				locals: vec![],
				params: vec![],
				settings: None,
				statics: vec![],
				warnings: vec![]
			},
			table: 0,
			owners
		};
		let owner = Some(StaticOwner {
			proc: proc_key.clone(),
			new: false
		});

		let ok_init = make_init(
			vec![
				Node::Instruction(Instruction::PushInt(1), ()),
				Node::Instruction(Instruction::SetVar(proc_var(b"early")), ()),
				Node::Instruction(Instruction::GetVar(proc_var(b"rep")), ()),
				Node::Instruction(Instruction::SetVar(proc_var(b"dep")), ()),
			],
			vec![owner.clone(), owner.clone()]
		);
		let mut world_globals = WorldGlobals::default();
		let (resolved, waits) =
			early_owned_slots(&ok_init, &pre_overrides, &staged, &mut world_globals).expect("replaceable sibling should defer dependent new static");
		assert_eq!(waits, vec![false, true]);
		let early_set_id = match &resolved.code.nodes[1] {
			Node::Instruction(Instruction::SetVar(Variable::Global(global)), _) => global.id,
			other => panic!("expected SetVar, got {:?}", other)
		};
		assert_eq!(early_set_id, Some(50));

		let existing_reads_replaceable = make_init(
			vec![
				Node::Instruction(Instruction::GetVar(proc_var(b"rep")), ()),
				Node::Instruction(Instruction::SetVar(proc_var(b"early")), ()),
			],
			vec![owner.clone()]
		);
		let dep_err = early_owned_slots(&existing_reads_replaceable, &pre_overrides, &staged, &mut world_globals).unwrap_err();
		assert!(dep_err.contains("initializer reads new static rep"), "{}", dep_err);

		let reads_non_replaceable = make_init(
			vec![
				Node::Instruction(Instruction::GetVar(proc_var(b"fixed")), ()),
				Node::Instruction(Instruction::SetVar(proc_var(b"dep")), ()),
			],
			vec![owner]
		);
		let missing_err = early_owned_slots(&reads_non_replaceable, &pre_overrides, &staged, &mut world_globals).unwrap_err();
		assert!(missing_err.contains("cannot find its storage in the running world"), "{}", missing_err);
	}
}

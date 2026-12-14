use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use auxtools::{
	internals::{procs::strip_path, raw_types, runtime_tables},
	StringRef
};
use auxtools_protocol::{BuiltStaticInit, BuiltStaticKind, BuiltStaticName, BuiltStaticValue, BuiltStatics, HotReloadRequest, LocalReads, ReadOf};
use dmasm::{encodings::var_flags, reload::ProcKey, Instruction, Node, StaticScope, Variable};

use super::{
	declared_global, find, global_init_proc, original_code, type_path, type_static_owners, variable_ids, GlobalUses, LenientDisassembleEnv,
	ProcGlobals
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlotLookup {
	Resolved(u32),
	Unresolved { replaceable: bool },
	Absent
}

impl SlotLookup {
	pub(super) const fn allocated_by_reload(self, local: &dmasm::reload::StaticVar) -> bool {
		match self {
			Self::Absent => true,
			Self::Unresolved { replaceable } => !unresolved_needs_refusal(replaceable, local),
			Self::Resolved(_) => false
		}
	}
}

pub(super) const fn unresolved_needs_refusal(replaceable: bool, local: &dmasm::reload::StaticVar) -> bool {
	!replaceable || (!local.constant && local.value.is_none())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlotState {
	Resolved(u32),
	Unresolved { replaceable: bool }
}

impl SlotState {
	pub(super) const fn resolved(self) -> Option<u32> {
		match self {
			Self::Resolved(id) => Some(id),
			Self::Unresolved { .. } => None
		}
	}
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(super) struct ProcStatics {
	pub(super) initialized: bool,
	pub(super) slots: BTreeMap<(u32, Vec<u8>, u32), SlotState>,
	pub(super) owned_ids: BTreeSet<u32>,
	pub(super) global_reads: BTreeMap<Vec<u8>, BTreeSet<u32>>
}

impl ProcStatics {
	pub(super) const fn new() -> Self {
		Self {
			initialized: false,
			slots: BTreeMap::new(),
			owned_ids: BTreeSet::new(),
			global_reads: BTreeMap::new()
		}
	}

	pub(super) fn slot(&self, proc_id: u32, name: &[u8], nth: u32) -> SlotLookup {
		match self.slots.get(&(proc_id, name.to_vec(), nth)) {
			Some(SlotState::Resolved(id)) => SlotLookup::Resolved(*id),
			Some(SlotState::Unresolved { replaceable }) => SlotLookup::Unresolved { replaceable: *replaceable },
			None => SlotLookup::Absent
		}
	}

	pub(super) fn proc_slots(&self, proc_id: u32, name: &[u8]) -> Vec<(u32, Option<u32>)> {
		let mut found: Vec<(u32, Option<u32>)> = self
			.slots
			.iter()
			.filter(|((proc, had, _), _)| *proc == proc_id && had.as_slice() == name)
			.map(|((_, _, nth), slot)| (*nth, slot.resolved()))
			.collect();
		found.sort_unstable_by_key(|(nth, _)| *nth);
		found
	}

	pub(super) fn has_unresolved(&self, name: &[u8]) -> bool {
		self.slots
			.iter()
			.any(|((_, had, _), slot)| had.as_slice() == name && matches!(slot, SlotState::Unresolved { .. }))
	}

	pub(super) fn record_owned(&mut self, proc_id: u32, name: Vec<u8>, nth: u32, var_id: u32) {
		self.slots.insert((proc_id, name, nth), SlotState::Resolved(var_id));
		self.owned_ids.insert(var_id);
	}

	pub(super) fn retire_proc(&mut self, proc_id: u32) {
		self.slots.retain(|(proc, ..), _| *proc != proc_id);
	}

	pub(super) fn apply_kept(&mut self, proc_id: u32, name: &[u8], kept: &[(u32, u32)], fallback: Option<&HashMap<u32, u32>>) {
		if !self.initialized {
			if let Some(fallback) = fallback {
				self.owned_ids.extend(fallback.values().copied());
			}
		}
		let next: Vec<(u32, SlotState)> = kept
			.iter()
			.filter_map(|&(new_nth, old_nth)| match self.slots.get(&(proc_id, name.to_vec(), old_nth)).copied() {
				Some(slot) => Some((new_nth, slot)),
				None if self.initialized => Some((new_nth, SlotState::Unresolved { replaceable: false })),
				None => fallback
					.and_then(|map| map.get(&old_nth).copied())
					.map(|id| (new_nth, SlotState::Resolved(id)))
			})
			.collect();
		self.slots.retain(|(proc, had, _), _| !(*proc == proc_id && had.as_slice() == name));
		for (new_nth, slot) in next {
			if let SlotState::Resolved(id) = slot {
				self.owned_ids.insert(id);
			}
			self.slots.insert((proc_id, name.to_vec(), new_nth), slot);
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RuntimeLiteral {
	Null,
	Number(u32),
	String(String),
	Path(String),
	Resource(u32),
	Other
}

impl RuntimeLiteral {
	fn matches(&self, expected: &BuiltStaticValue, resource_id: &impl Fn(&str) -> Option<u32>) -> bool {
		match (self, expected) {
			(Self::Null, BuiltStaticValue::Null) => true,
			(Self::Number(a), BuiltStaticValue::Number(b)) => a == b,
			(Self::String(a), BuiltStaticValue::String(b)) => a == b,
			(Self::Path(a), BuiltStaticValue::Path(b)) => strip_path(a) == strip_path(b),
			(Self::Resource(id), BuiltStaticValue::Resource(name)) => resource_id(name) == Some(*id),
			_ => false
		}
	}
}

fn read_live_literal(var_id: u32) -> Option<RuntimeLiteral> {
	use raw_types::values::ValueTag;
	let raw = unsafe { runtime_tables::global_value(var_id) }.ok()?;
	let literal = match raw.tag {
		ValueTag::Null => RuntimeLiteral::Null,
		ValueTag::Number => {
			let n = unsafe { raw.data.number };
			RuntimeLiteral::Number((if n == 0.0 { 0.0 } else { n }).to_bits())
		}
		ValueTag::String => {
			let text = String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(raw.data.id)) });
			RuntimeLiteral::String(text)
		}
		ValueTag::DatumTypepath
		| ValueTag::MobTypepath
		| ValueTag::ObjTypepath
		| ValueTag::TurfTypepath
		| ValueTag::AreaTypepath
		| ValueTag::ImageTypepath => RuntimeLiteral::Path(type_path(unsafe { raw.data.id })),
		ValueTag::ListTypepath => RuntimeLiteral::Path("/list".to_owned()),
		ValueTag::ClientTypepath => RuntimeLiteral::Path("/client".to_owned()),
		ValueTag::SaveFileTypepath => RuntimeLiteral::Path("/savefile".to_owned()),
		ValueTag::ProcRef => {
			let proc = crate::proc_by_id(raw_types::procs::ProcId::new(unsafe { raw.data.id }))?;
			RuntimeLiteral::Path(proc.path().to_owned())
		}
		ValueTag::Resource => RuntimeLiteral::Resource(unsafe { raw.data.id }),
		_ => RuntimeLiteral::Other
	};
	Some(literal)
}

#[derive(Clone, Default)]
pub(super) struct StagedDeferred {
	pub(super) statics: ProcStatics,
	pub(super) overrides: HashMap<String, Vec<Option<u32>>>,
	pub(super) allocated_later: HashSet<(u32, Vec<u8>, u32)>
}

impl StagedDeferred {
	pub(super) fn from_live(statics: &ProcStatics) -> Self {
		Self {
			statics: statics.clone(),
			overrides: HashMap::new(),
			allocated_later: HashSet::new()
		}
	}

	fn ensure_path(&mut self, path: &str, live: &impl Fn(&str) -> Vec<u32>) {
		let path = strip_path(path);
		self.overrides
			.entry(path.clone())
			.or_insert_with(|| live(&path).into_iter().map(Some).collect());
	}

	pub(super) fn resolve_in(overrides: &HashMap<String, Vec<Option<u32>>>, key: &ProcKey) -> Option<u32> {
		let path = strip_path(&key.path);
		overrides.get(&path)?.get(key.override_id as usize).copied().flatten()
	}

	pub(super) fn stage_request(
		&mut self,
		request: &HotReloadRequest,
		live: impl Fn(&str) -> Vec<u32>,
		mut fallback_locals: impl FnMut(u32, &[LocalReads]) -> HashMap<Vec<u8>, HashMap<u32, u32>>
	) -> HashMap<String, Vec<Option<u32>>> {
		for reads in &request.local_reads {
			self.ensure_path(&reads.proc.path, &live);
		}
		for reload in &request.plan.reloads {
			self.ensure_path(&reload.proc.path, &live);
		}
		for removed in &request.plan.removed_procs {
			self.ensure_path(&removed.proc.path, &live);
		}
		for new in &request.plan.new_procs {
			self.ensure_path(&new.code.proc.path, &live);
		}
		if let Some(init) = &request.global_init {
			for owner in init.owners.iter().flatten().filter(|owner| !owner.new) {
				self.ensure_path(&owner.proc.path, &live);
			}
		}

		let pre_overrides = self.overrides.clone();

		let mut by_proc: HashMap<u32, Vec<LocalReads>> = HashMap::new();
		for reads in &request.local_reads {
			if let Some(proc_id) = Self::resolve_in(&pre_overrides, &reads.proc) {
				by_proc.entry(proc_id).or_default().push(reads.clone());
			}
		}
		for (proc_id, reads) in &by_proc {
			let fallback = (!self.statics.initialized).then(|| fallback_locals(*proc_id, reads));
			for entry in reads {
				let name = entry.name.as_bytes();
				self.statics
					.apply_kept(*proc_id, name, &entry.kept, fallback.as_ref().and_then(|map| map.get(name)));
				let remapped: Vec<u32> = entry
					.kept
					.iter()
					.filter(|&&(_, old_nth)| self.allocated_later.contains(&(*proc_id, name.to_vec(), old_nth)))
					.map(|&(new_nth, _)| new_nth)
					.collect();
				self.allocated_later.retain(|(p, n, _)| !(*p == *proc_id && n.as_slice() == name));
				for new_nth in remapped {
					self.allocated_later.insert((*proc_id, name.to_vec(), new_nth));
				}
			}
		}

		for reload in &request.plan.reloads {
			let Some(proc_id) = Self::resolve_in(&pre_overrides, &reload.proc) else {
				continue;
			};
			for local in &reload.statics {
				if local.constant {
					continue;
				}
				if let StaticScope::Proc { nth, .. } = local.scope {
					let name = local.name.as_bytes();
					if self.statics.slot(proc_id, name, nth).allocated_by_reload(local) {
						self.allocated_later.insert((proc_id, name.to_vec(), nth));
					}
				}
			}
		}

		let mut removed_by_path: HashMap<String, Vec<u32>> = HashMap::new();
		for removed in &request.plan.removed_procs {
			if let Some(proc_id) = Self::resolve_in(&pre_overrides, &removed.proc) {
				self.statics.retire_proc(proc_id);
				self.allocated_later.retain(|(p, ..)| *p != proc_id);
			}
			removed_by_path
				.entry(strip_path(&removed.proc.path))
				.or_default()
				.push(removed.proc.override_id);
		}
		for (path, mut ids) in removed_by_path {
			ids.sort_unstable();
			ids.dedup();
			if let Some(list) = self.overrides.get_mut(&path) {
				for id in ids.into_iter().rev() {
					if (id as usize) < list.len() {
						list.remove(id as usize);
					}
				}
			}
		}

		let mut added_by_path: HashMap<String, Vec<u32>> = HashMap::new();
		for new in &request.plan.new_procs {
			added_by_path
				.entry(strip_path(&new.code.proc.path))
				.or_default()
				.push(new.code.proc.override_id);
		}
		for (path, mut ids) in added_by_path {
			ids.sort_unstable();
			let list = self.overrides.entry(path).or_default();
			for id in ids {
				let at = (id as usize).min(list.len());
				list.insert(at, None);
			}
		}

		pre_overrides
	}
}
#[derive(Clone, Debug)]
pub(super) struct RuntimeInitAssign {
	pub(super) target_id: u32,
	pub(super) target_name: Vec<u8>,
	pub(super) code_hash: u64,
	pub(super) reads: Vec<(Vec<u8>, u32)>
}

#[derive(Default)]
pub(super) struct WorldSnapshot {
	pub(super) proc_ids: HashMap<ProcKey, u32>,
	pub(super) proc_uses: HashMap<u32, GlobalUses>,
	pub(super) global_vars: HashMap<Vec<u8>, Vec<(u32, Option<u32>)>>,
	pub(super) slot_values: HashMap<u32, RuntimeLiteral>,
	pub(super) resource_ids: HashMap<String, u32>,
	pub(super) world_started: bool,
	pub(super) type_owners: HashMap<u32, String>,
	pub(super) type_declared: HashMap<(String, Vec<u8>), u32>,
	pub(super) init_assigns: Vec<RuntimeInitAssign>,
	pub(super) init_complete: bool
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum OwnerKey {
	Global,
	Type(String),
	Proc(u32, u32)
}

#[derive(Default)]
struct NameState {
	bindings: HashMap<OwnerKey, u32>,
	reverse: HashMap<u32, OwnerKey>,
	contradicted_owners: HashSet<OwnerKey>,
	contradicted_ids: HashSet<u32>,
	global_reads: BTreeSet<u32>,
	flag_of: HashMap<u32, Option<u32>>,
	expected_const: HashMap<OwnerKey, bool>
}

impl NameState {
	fn new(world_slots: &[(u32, Option<u32>)], entry: &BuiltStaticName, world: &WorldSnapshot) -> Self {
		let mut flag_of = HashMap::new();
		for &(id, flags) in world_slots {
			flag_of.insert(id, flags);
		}
		let mut expected_const = HashMap::new();
		for slot in &entry.slots {
			if let Some(owner) = resolve_kind(&slot.kind, world) {
				expected_const.insert(owner, slot.constant);
			}
		}
		Self {
			flag_of,
			expected_const,
			..Self::default()
		}
	}

	fn bind(&mut self, owner: OwnerKey, var_id: u32, world: &WorldSnapshot) {
		if self.contradicted_owners.contains(&owner) || self.contradicted_ids.contains(&var_id) {
			return;
		}
		if self.global_reads.contains(&var_id) && !matches!(owner, OwnerKey::Global) {
			self.contradict(owner, var_id);
			return;
		}
		let Some(&flags) = self.flag_of.get(&var_id) else {
			self.contradict(owner, var_id);
			return;
		};
		match (world.type_owners.get(&var_id), &owner) {
			(Some(type_owner), OwnerKey::Type(expected)) if type_owner == expected => {}
			(None, OwnerKey::Global | OwnerKey::Proc(..)) => {}
			_ => {
				self.contradict(owner, var_id);
				return;
			}
		}
		if let (Some(flags), Some(&is_const)) = (flags, self.expected_const.get(&owner)) {
			if ((flags & var_flags::CONST) != 0) != is_const {
				self.contradict(owner, var_id);
				return;
			}
		}
		if let Some(&prev_id) = self.bindings.get(&owner) {
			if prev_id != var_id {
				self.bindings.remove(&owner);
				self.reverse.remove(&prev_id);
				self.contradicted_owners.insert(owner);
				self.contradicted_ids.insert(prev_id);
				self.contradicted_ids.insert(var_id);
			}
			return;
		}
		if let Some(prev_owner) = self.reverse.get(&var_id).cloned() {
			if prev_owner != owner {
				self.reverse.remove(&var_id);
				self.bindings.remove(&prev_owner);
				self.contradicted_owners.insert(owner);
				self.contradicted_owners.insert(prev_owner);
				self.contradicted_ids.insert(var_id);
			}
			return;
		}
		self.bindings.insert(owner.clone(), var_id);
		self.reverse.insert(var_id, owner);
	}

	fn record_global_read(&mut self, var_id: u32, world: &WorldSnapshot) {
		if world.type_owners.contains_key(&var_id) {
			return;
		}
		self.global_reads.insert(var_id);
		if let Some(prev_owner) = self.reverse.get(&var_id).cloned() {
			if !matches!(prev_owner, OwnerKey::Global) {
				self.contradict(prev_owner, var_id);
			}
		}
	}

	fn contradict(&mut self, owner: OwnerKey, var_id: u32) {
		if let Some(prev_id) = self.bindings.remove(&owner) {
			self.reverse.remove(&prev_id);
			self.contradicted_ids.insert(prev_id);
		}
		if let Some(prev_owner) = self.reverse.remove(&var_id) {
			self.bindings.remove(&prev_owner);
			self.contradicted_owners.insert(prev_owner);
		}
		self.contradicted_owners.insert(owner);
		self.contradicted_ids.insert(var_id);
	}
}

fn resolve_kind(kind: &BuiltStaticKind, world: &WorldSnapshot) -> Option<OwnerKey> {
	match kind {
		BuiltStaticKind::Global => Some(OwnerKey::Global),
		BuiltStaticKind::Type(path) => Some(OwnerKey::Type(path.clone())),
		BuiltStaticKind::Proc { proc, nth } => world.proc_ids.get(proc).map(|&id| OwnerKey::Proc(id, *nth))
	}
}

pub(super) fn resolve_world(manifest: &BuiltStatics) -> ProcStatics {
	let world = collect_world_snapshot(manifest);
	resolve_manifest(manifest, &world)
}

fn collect_world_snapshot(manifest: &BuiltStatics) -> WorldSnapshot {
	let mut world = WorldSnapshot::default();
	let mut keys: Vec<&ProcKey> = manifest.procs.iter().map(|entry| &entry.proc).collect();
	for name in &manifest.names {
		for slot in &name.slots {
			if let BuiltStaticKind::Proc { proc, .. } = &slot.kind {
				keys.push(proc);
			}
		}
	}
	for key in keys {
		if world.proc_ids.contains_key(key) {
			continue;
		}
		if let Ok(proc) = find(key) {
			let proc_id = proc.id().index();
			world.proc_ids.insert(key.clone(), proc_id);
			world.proc_uses.entry(proc_id).or_insert_with(|| GlobalUses::read(&original_code(&proc)));
		}
	}

	let names_wanted: HashSet<Vec<u8>> = manifest.names.iter().map(|entry| entry.name.as_bytes().to_vec()).collect();
	let raw_type_owners = type_static_owners();
	for (slot, owner_id) in raw_type_owners {
		world.type_owners.insert(slot, type_path(owner_id));
	}
	for entry in &manifest.names {
		let bytes = entry.name.as_bytes();
		for slot in &entry.slots {
			if let BuiltStaticKind::Type(path) = &slot.kind {
				if let Some(id) = declared_global(path, &entry.name) {
					world.type_declared.insert((path.clone(), bytes.to_vec()), id);
				}
			}
		}
	}

	match unsafe { runtime_tables::global_vars() } {
		Ok(listed) => {
			for (id, flags) in listed {
				let Some(name_id) = (unsafe { runtime_tables::variable_name(id) }) else {
					continue;
				};
				let name = String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(name_id)) }).into_bytes();
				if names_wanted.contains(&name) {
					world.global_vars.entry(name).or_default().push((id, Some(flags)));
				}
			}
		}
		Err(_) => {
			for name in &names_wanted {
				let ids: Vec<(u32, Option<u32>)> = variable_ids(name).into_iter().map(|id| (id, None)).collect();
				if !ids.is_empty() {
					world.global_vars.insert(name.clone(), ids);
				}
			}
		}
	}
	for slots in world.global_vars.values_mut() {
		slots.sort_unstable_by_key(|(id, _)| *id);
		slots.dedup_by_key(|(id, _)| *id);
	}
	world.world_started = crate::world_resources::is_loaded();
	for &(id, _) in world.global_vars.values().flatten() {
		if let Some(literal) = read_live_literal(id) {
			world.slot_values.insert(id, literal);
		}
	}
	for entry in &manifest.names {
		for slot in &entry.slots {
			if let Some(BuiltStaticValue::Resource(name)) = &slot.literal {
				if !world.resource_ids.contains_key(name) {
					if let Some(id) = crate::assemble_env::resource_file(name).and_then(|file| crate::world_resources::built_id(&file)) {
						world.resource_ids.insert(name.clone(), id);
					}
				}
			}
		}
	}

	match global_init_proc() {
		Some(proc) => {
			let bytecode = original_code(&proc);
			let (nodes, err) = dmasm::disassembler::disassemble(&bytecode, &mut LenientDisassembleEnv);
			world.init_complete = err.is_none();
			world.init_assigns = extract_init_assigns(&nodes, |tag, data| (tag == 0x20).then(|| type_path(data)));
		}
		None => {
			world.init_complete = true;
		}
	}

	world
}

pub(super) fn extract_init_assigns<D>(nodes: &[Node<D>], resolve_raw: impl Fn(u8, u32) -> Option<String>) -> Vec<RuntimeInitAssign> {
	let mut assigns = vec![];
	let mut segment: Vec<Node<()>> = vec![];
	for node in nodes {
		match node {
			Node::Instruction(Instruction::SetVar(Variable::Global(global)), _) => {
				if let Some(target_id) = global.id {
					let code_hash = dmasm::reload::init_fingerprint(&segment, &resolve_raw);
					let mut reads = vec![];
					for seg_node in &segment {
						let Node::Instruction(ins, _) = seg_node else {
							continue;
						};
						for var in ins.variables() {
							for used in var.globals() {
								if let Some(id) = used.id {
									reads.push((used.name.0.clone(), id));
								}
							}
						}
					}
					assigns.push(RuntimeInitAssign {
						target_id,
						target_name: global.name.0.clone(),
						code_hash,
						reads
					});
				}
				segment.clear();
			}
			Node::Instruction(ins, _) => segment.push(Node::Instruction(ins.clone(), ())),
			Node::Label(label) => segment.push(Node::Label(label.clone())),
			Node::Comment(_) => {}
		}
	}
	assigns
}

pub(super) fn resolve_manifest(manifest: &BuiltStatics, world: &WorldSnapshot) -> ProcStatics {
	let mut out = ProcStatics {
		initialized: true,
		..Default::default()
	};
	let mut computed_locals: HashSet<(u32, Vec<u8>, u32)> = HashSet::new();
	for entry in &manifest.names {
		let name = entry.name.as_bytes();
		for slot in &entry.slots {
			if slot.computed {
				if let BuiltStaticKind::Proc { proc, nth } = &slot.kind {
					if let Some(&proc_id) = world.proc_ids.get(proc) {
						computed_locals.insert((proc_id, name.to_vec(), *nth));
					}
				}
			}
		}
	}
	for proc_entry in &manifest.procs {
		let Some(&proc_id) = world.proc_ids.get(&proc_entry.proc) else {
			continue;
		};
		for local in &proc_entry.locals {
			let name = local.name.as_bytes().to_vec();
			let was_read = proc_entry.reads.iter().any(|entry| {
				entry.name == local.name
					&& (entry.reads.contains(&Some(local.nth))
						|| entry
							.parsed
							.iter()
							.any(|read| matches!(read.of, ReadOf::Either) || matches!(read.of, ReadOf::Local(nth) if nth == local.nth)))
			});
			let is_computed = computed_locals.contains(&(proc_id, name.clone(), local.nth));
			let replaceable = local.constant || (!is_computed && !was_read);
			out.slots.insert((proc_id, name, local.nth), SlotState::Unresolved { replaceable });
		}
	}

	let mut states: HashMap<Vec<u8>, NameState> = HashMap::new();
	for entry in &manifest.names {
		let name = entry.name.as_bytes().to_vec();
		let world_slots = world.global_vars.get(&name).map_or(&[][..], Vec::as_slice);
		states.insert(name, NameState::new(world_slots, entry, world));
	}

	for entry in &manifest.names {
		let name = entry.name.as_bytes();
		let Some(state) = states.get_mut(name) else {
			continue;
		};
		for slot in &entry.slots {
			if let BuiltStaticKind::Type(path) = &slot.kind {
				if let Some(&id) = world.type_declared.get(&(path.clone(), name.to_vec())) {
					state.bind(OwnerKey::Type(path.clone()), id, world);
				}
			}
		}
	}

	for proc_entry in &manifest.procs {
		let Some(&proc_id) = world.proc_ids.get(&proc_entry.proc) else {
			continue;
		};
		let Some(uses) = world.proc_uses.get(&proc_id) else {
			continue;
		};
		for read_entry in &proc_entry.reads {
			let name = read_entry.name.as_bytes();
			let Some(state) = states.get_mut(name) else {
				continue;
			};
			let ids = uses.ids_of(name);
			let told = if read_entry.parsed.is_empty() {
				ProcGlobals::told_apart(&ids, &read_entry.reads).or_else(|| {
					let [Some(nth), ..] = read_entry.reads[..] else {
						return None;
					};
					read_entry
						.reads
						.iter()
						.all(|read| *read == Some(nth))
						.then(|| ProcGlobals::only_local(&ids, nth))?
				})
			} else {
				uses.lines_of(name)
					.and_then(|read| ProcGlobals::told_apart_by_line(&read, &uses.parsed_lines(&read_entry.parsed)))
			};
			if let Some((own, globals)) = told {
				for (nth, id) in own {
					state.bind(OwnerKey::Proc(proc_id, nth), id, world);
				}
				for id in globals {
					state.record_global_read(id, world);
				}
			}
		}
	}

	let mut pending_init_reads: Vec<(u32, Vec<(String, Option<u32>)>, Vec<(Vec<u8>, u32)>)> = vec![];
	for entry in &manifest.names {
		let name = entry.name.as_bytes();
		let Some(state) = states.get_mut(name) else {
			continue;
		};
		let rt: Vec<&RuntimeInitAssign> = world.init_assigns.iter().filter(|a| a.target_name == name).collect();
		let src = &entry.inits;
		if rt.is_empty() || src.is_empty() {
			continue;
		}
		let matched = match_inits(src, &rt, state, world);
		for (src_i, rt_j) in matched {
			let Some(owner) = resolve_kind(&src[src_i].kind, world) else {
				continue;
			};
			state.bind(owner.clone(), rt[rt_j].target_id, world);
			if let OwnerKey::Proc(proc_id, _) = owner {
				if !src[src_i].reads.is_empty() {
					pending_init_reads.push((proc_id, src[src_i].reads.clone(), rt[rt_j].reads.clone()));
				}
			}
		}
	}

	for (owner_proc_id, sym_reads, rt_reads) in pending_init_reads {
		if sym_reads.len() != rt_reads.len()
			|| !sym_reads
				.iter()
				.zip(&rt_reads)
				.all(|((sym_name, _), (rt_name, _))| sym_name.as_bytes() == rt_name.as_slice())
		{
			continue;
		}
		for ((_, own_nth), (rt_name, rt_id)) in sym_reads.iter().zip(&rt_reads) {
			let Some(state) = states.get_mut(rt_name.as_slice()) else {
				continue;
			};
			match own_nth {
				Some(nth) => state.bind(OwnerKey::Proc(owner_proc_id, *nth), *rt_id, world),
				None => state.record_global_read(*rt_id, world)
			}
		}
	}

	for entry in &manifest.names {
		let name = entry.name.as_bytes();
		let Some(state) = states.get_mut(name) else {
			continue;
		};
		resolve_table_only(entry, state, world);
	}

	for (name, state) in states {
		for (owner, var_id) in state.bindings {
			if state.contradicted_owners.contains(&owner)
				|| state.contradicted_ids.contains(&var_id)
				|| (state.global_reads.contains(&var_id) && !matches!(owner, OwnerKey::Global))
			{
				continue;
			}
			if let OwnerKey::Proc(proc_id, nth) = owner {
				out.slots.insert((proc_id, name.clone(), nth), SlotState::Resolved(var_id));
				out.owned_ids.insert(var_id);
			}
		}
		if !state.global_reads.is_empty() {
			out.global_reads.insert(name, state.global_reads);
		}
	}

	out
}

fn init_compatible(src: &BuiltStaticInit, rt: &RuntimeInitAssign, state: &NameState, world: &WorldSnapshot) -> bool {
	if state.contradicted_ids.contains(&rt.target_id) {
		return false;
	}
	if state.global_reads.contains(&rt.target_id) && !matches!(src.kind, BuiltStaticKind::Global) {
		return false;
	}
	match (world.type_owners.get(&rt.target_id), &src.kind) {
		(Some(type_owner), BuiltStaticKind::Type(expected)) if type_owner == expected => {}
		(None, BuiltStaticKind::Global | BuiltStaticKind::Proc { .. }) => {}
		_ => return false
	}
	if let Some(Some(flags)) = state.flag_of.get(&rt.target_id) {
		if flags & var_flags::CONST != 0 {
			return false;
		}
	}
	true
}

fn match_inits(src: &[BuiltStaticInit], rt: &[&RuntimeInitAssign], state: &NameState, world: &WorldSnapshot) -> Vec<(usize, usize)> {
	let mut matched: Vec<Option<usize>> = vec![None; src.len()];
	let mut used_rt: Vec<bool> = vec![false; rt.len()];

	for (i, item) in src.iter().enumerate() {
		let Some(owner) = resolve_kind(&item.kind, world) else {
			continue;
		};
		if let Some(&bound_id) = state.bindings.get(&owner) {
			if let Some(j) = rt.iter().position(|assign| assign.target_id == bound_id) {
				if !used_rt[j] && init_compatible(item, rt[j], state, world) {
					matched[i] = Some(j);
					used_rt[j] = true;
				}
			}
		}
	}

	if world.init_complete && src.len() == rt.len() {
		let exact_positional = (0..src.len()).all(|i| {
			matched[i].is_none_or(|j| j == i)
				&& (!used_rt[i] || matched[i] == Some(i))
				&& init_compatible(&src[i], rt[i], state, world)
				&& src[i].code_hash.is_none_or(|hash| hash == rt[i].code_hash)
		});
		if exact_positional {
			return (0..src.len()).map(|i| (i, i)).collect();
		}
	}

	loop {
		let mut progress = false;
		let mut src_by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
		for (i, item) in src.iter().enumerate() {
			if matched[i].is_none() {
				if let Some(hash) = item.code_hash {
					src_by_hash.entry(hash).or_default().push(i);
				}
			}
		}
		let mut rt_by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
		for (j, assign) in rt.iter().enumerate() {
			if !used_rt[j] {
				rt_by_hash.entry(assign.code_hash).or_default().push(j);
			}
		}
		for (hash, src_indices) in src_by_hash {
			let [i] = src_indices[..] else {
				continue;
			};
			let Some(rt_indices) = rt_by_hash.get(&hash) else {
				continue;
			};
			let compat: Vec<usize> = rt_indices
				.iter()
				.copied()
				.filter(|&j| init_compatible(&src[i], rt[j], state, world))
				.collect();
			if let [j] = compat[..] {
				matched[i] = Some(j);
				used_rt[j] = true;
				progress = true;
			}
		}
		if !progress {
			break;
		}
	}

	if world.init_complete {
		let mut anchors: Vec<(usize, usize)> = matched.iter().enumerate().filter_map(|(i, j)| Some((i, (*j)?))).collect();
		let monotonic = anchors.windows(2).all(|pair| pair[0].1 < pair[1].1);
		if monotonic {
			let mut spans = vec![];
			let mut prev_i = 0;
			let mut prev_j = 0;
			anchors.push((src.len(), rt.len()));
			for (next_i, next_j) in anchors {
				spans.push((prev_i..next_i, prev_j..next_j));
				prev_i = next_i + 1;
				prev_j = next_j + 1;
			}
			for (src_span, rt_span) in spans {
				if src_span.is_empty() || src_span.len() != rt_span.len() {
					continue;
				}
				let mut valid = true;
				for (i, j) in src_span.clone().zip(rt_span.clone()) {
					if matched[i].is_some() || used_rt[j] || !init_compatible(&src[i], rt[j], state, world) {
						valid = false;
						break;
					}
					if let Some(hash) = src[i].code_hash {
						let matches_elsewhere = rt_span.clone().any(|other_j| other_j != j && rt[other_j].code_hash == hash);
						if hash != rt[j].code_hash && matches_elsewhere {
							valid = false;
							break;
						}
					}
				}
				if valid {
					for (i, j) in src_span.zip(rt_span) {
						matched[i] = Some(j);
						used_rt[j] = true;
					}
				}
			}
		}
	}

	matched.into_iter().enumerate().filter_map(|(i, j)| Some((i, j?))).collect()
}

fn resolve_table_only(entry: &BuiltStaticName, state: &mut NameState, world: &WorldSnapshot) {
	let name = entry.name.as_bytes();
	let world_slots = world.global_vars.get(name).map_or(&[][..], Vec::as_slice);
	if world_slots.is_empty() {
		return;
	}
	let init_ids: HashSet<u32> = world
		.init_assigns
		.iter()
		.filter(|assign| assign.target_name == name)
		.map(|assign| assign.target_id)
		.collect();

	if !world.init_complete && entry.slots.iter().any(|slot| slot.computed) {
		return;
	}

	let mut resolved_slots = Vec::with_capacity(entry.slots.len());
	for (walk_idx, slot) in entry.slots.iter().enumerate() {
		let Some(owner) = resolve_kind(&slot.kind, world) else {
			return;
		};
		resolved_slots.push((walk_idx, owner, slot.constant, slot.computed, slot.literal.as_ref()));
	}

	let has_flags = world_slots.iter().all(|(_, flags)| flags.is_some());
	let partitions: Vec<Option<bool>> = if has_flags { vec![Some(false), Some(true)] } else { vec![None] };

	for want_const in partitions {
		let rem_decls: Vec<(usize, &OwnerKey, bool, Option<&BuiltStaticValue>)> = resolved_slots
			.iter()
			.filter(|(_, owner, constant, computed, _)| {
				!computed
					&& !matches!(owner, OwnerKey::Type(_))
					&& !state.bindings.contains_key(owner)
					&& !state.contradicted_owners.contains(owner)
					&& want_const.is_none_or(|want| *constant == want)
			})
			.map(|(walk_idx, owner, constant, _, literal)| (*walk_idx, owner, *constant, *literal))
			.collect();
		if rem_decls.is_empty() {
			continue;
		}
		if want_const.is_none()
			&& resolved_slots
				.iter()
				.any(|(_, owner, _, computed, _)| *computed && !matches!(owner, OwnerKey::Type(_)) && !state.bindings.contains_key(owner))
		{
			continue;
		}

		let rem_ids: Vec<u32> = world_slots
			.iter()
			.filter(|&&(id, flags)| {
				!world.type_owners.contains_key(&id)
					&& !init_ids.contains(&id)
					&& !state.reverse.contains_key(&id)
					&& !state.contradicted_ids.contains(&id)
					&& want_const.is_none_or(|want| flags.is_some_and(|f| ((f & var_flags::CONST) != 0) == want))
			})
			.map(|&(id, _)| id)
			.collect();
		if rem_decls.len() != rem_ids.len() {
			continue;
		}

		let global_conflict = rem_decls
			.iter()
			.zip(&rem_ids)
			.any(|((_, owner, ..), id)| state.global_reads.contains(id) && !matches!(owner, OwnerKey::Global));
		if global_conflict {
			continue;
		}

		let literal_mismatch = rem_decls.iter().zip(&rem_ids).any(|((_, owner, constant, literal), id)| {
			let Some(expected) = literal else {
				return false;
			};
			if matches!(owner, OwnerKey::Global) && !*constant && world.world_started {
				return false;
			}
			let Some(live) = world.slot_values.get(id) else {
				return false;
			};
			!live.matches(expected, &|name| world.resource_ids.get(name).copied())
		});
		if literal_mismatch {
			continue;
		}

		let mut ordered: Vec<(usize, u32)> = resolved_slots
			.iter()
			.filter_map(|(walk_idx, owner, ..)| {
				let id = *state.bindings.get(owner)?;
				Some((*walk_idx, id))
			})
			.collect();
		for ((walk_idx, ..), &id) in rem_decls.iter().zip(&rem_ids) {
			ordered.push((*walk_idx, id));
		}
		ordered.sort_unstable_by_key(|(walk_idx, _)| *walk_idx);
		let monotonic = ordered.windows(2).all(|pair| pair[0].1 < pair[1].1);
		if !monotonic {
			continue;
		}

		let to_bind: Vec<(OwnerKey, u32)> = rem_decls
			.into_iter()
			.zip(rem_ids)
			.map(|((_, owner, ..), id)| (owner.clone(), id))
			.collect();
		for (owner, id) in to_bind {
			state.bind(owner, id, world);
		}
	}
}

#[cfg(test)]
mod tests {
	use auxtools_protocol::{
		BuiltLocalReads, BuiltProcStatics, BuiltStaticInit, BuiltStaticKind, BuiltStaticLocal, BuiltStaticName, BuiltStaticSlot
	};
	use dmasm::{GlobalVar, Instruction, Node, StaticScope, Value, Variable};

	use super::*;

	fn key(path: &str, override_id: u32) -> ProcKey {
		ProcKey {
			path: path.to_owned(),
			override_id
		}
	}

	fn set_global(name: &str, id: u32) -> Node<()> {
		Node::Instruction(
			Instruction::SetVar(Variable::Global(GlobalVar {
				name: dmasm::DMString(name.as_bytes().to_vec()),
				id: Some(id),
				scope: None
			})),
			()
		)
	}

	fn get_global(name: &str, id: u32) -> Node<()> {
		Node::Instruction(
			Instruction::GetVar(Variable::Global(GlobalVar {
				name: dmasm::DMString(name.as_bytes().to_vec()),
				id: Some(id),
				scope: None
			})),
			()
		)
	}

	#[test]
	fn resolves_two_unread_macro_statics_and_identical_initializers_without_debug_info() {
		let p_mac = key("/p_mac", 0);
		let f0 = key("/datum/a/f", 0);
		let f1 = key("/datum/a/f", 1);
		let hash_a = dmasm::reload::init_fingerprint(&[Node::Instruction(Instruction::PushInt(1), ())], |_, _| None);
		let hash_b = dmasm::reload::init_fingerprint(&[Node::Instruction(Instruction::PushInt(2), ())], |_, _| None);

		let manifest = BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p_mac.clone(),
					locals: vec![
						BuiltStaticLocal {
							name: "x".to_owned(),
							nth: 0,
							constant: false
						},
						BuiltStaticLocal {
							name: "x".to_owned(),
							nth: 1,
							constant: false
						},
					],
					reads: vec![]
				},
				BuiltProcStatics {
					proc: f0.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
				BuiltProcStatics {
					proc: f1.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
			],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p_mac.clone(), nth: 0 },
						constant: false,
						computed: true,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p_mac.clone(), nth: 1 },
						constant: false,
						computed: true,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: false,
						computed: false,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Type("/datum/a".to_owned()),
						constant: false,
						computed: false,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: f0.clone(), nth: 0 },
						constant: false,
						computed: true,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: f1.clone(), nth: 0 },
						constant: false,
						computed: true,
						literal: None
					},
				],
				inits: vec![
					BuiltStaticInit {
						kind: BuiltStaticKind::Proc { proc: p_mac.clone(), nth: 0 },
						code_hash: Some(hash_a),
						reads: vec![]
					},
					BuiltStaticInit {
						kind: BuiltStaticKind::Proc { proc: p_mac.clone(), nth: 1 },
						code_hash: Some(hash_a),
						reads: vec![]
					},
					BuiltStaticInit {
						kind: BuiltStaticKind::Proc { proc: f0.clone(), nth: 0 },
						code_hash: Some(hash_b),
						reads: vec![]
					},
					BuiltStaticInit {
						kind: BuiltStaticKind::Proc { proc: f1.clone(), nth: 0 },
						code_hash: Some(hash_b),
						reads: vec![]
					},
				]
			}]
		};

		let init_nodes = vec![
			Node::Instruction(Instruction::PushInt(1), ()),
			set_global("x", 68),
			Node::Instruction(Instruction::PushVal(Value::Number(1.0)), ()),
			set_global("x", 69),
			Node::Instruction(Instruction::PushInt(2), ()),
			set_global("x", 72),
			Node::Instruction(Instruction::PushInt(2), ()),
			set_global("x", 73),
		];
		let world = WorldSnapshot {
			proc_ids: HashMap::from([(p_mac, 1), (f0, 2), (f1, 3)]),
			proc_uses: HashMap::from([(1, GlobalUses::default()), (2, GlobalUses::default()), (3, GlobalUses::default())]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![
				(68, Some(1)),
				(69, Some(1)),
				(70, Some(1)),
				(71, Some(1)),
				(72, Some(1)),
				(73, Some(1)),
			])]),
			type_owners: HashMap::from([(71, "/datum/a".to_owned())]),
			type_declared: HashMap::from([((String::from("/datum/a"), b"x".to_vec()), 71)]),
			init_assigns: extract_init_assigns(&init_nodes, |_, _| None),
			init_complete: true,
			..WorldSnapshot::default()
		};

		let resolved = resolve_manifest(&manifest, &world);
		assert_eq!(resolved.slot(1, b"x", 0), SlotLookup::Resolved(68));
		assert_eq!(resolved.slot(1, b"x", 1), SlotLookup::Resolved(69));
		assert_eq!(resolved.slot(2, b"x", 0), SlotLookup::Resolved(72));
		assert_eq!(resolved.slot(3, b"x", 0), SlotLookup::Resolved(73));
		assert_eq!(resolved.slot(1, b"x", 2), SlotLookup::Absent);
		assert_eq!(resolved.owned_ids, BTreeSet::from([68, 69, 72, 73]));
		assert!(!resolved.owned_ids.contains(&70));
		assert!(!resolved.owned_ids.contains(&71));
	}

	#[test]
	fn separates_const_and_static_table_only_declarations_and_rejects_contradictions() {
		let p = key("/p", 0);
		let manifest = BuiltStatics {
			procs: vec![BuiltProcStatics {
				proc: p.clone(),
				locals: vec![
					BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					},
					BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 1,
						constant: true
					},
				],
				reads: vec![]
			}],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(10.0f32.to_bits()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 1 },
						constant: true,
						computed: false,
						literal: Some(BuiltStaticValue::Number(20.0f32.to_bits()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(30.0f32.to_bits()))
					},
				],
				inits: vec![]
			}]
		};

		let world = WorldSnapshot {
			proc_ids: HashMap::from([(p.clone(), 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::default())]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(50, Some(1)), (51, Some(3)), (52, Some(1))])]),
			slot_values: HashMap::from([
				(50, RuntimeLiteral::Number(10.0f32.to_bits())),
				(51, RuntimeLiteral::Number(20.0f32.to_bits())),
				(52, RuntimeLiteral::Number(30.0f32.to_bits()))
			]),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let resolved = resolve_manifest(&manifest, &world);
		assert_eq!(resolved.slot(1, b"x", 0), SlotLookup::Resolved(50));
		assert_eq!(resolved.slot(1, b"x", 1), SlotLookup::Resolved(51));
		assert_eq!(resolved.owned_ids, BTreeSet::from([50, 51]));

		let missing_slot_world = WorldSnapshot {
			proc_ids: HashMap::from([(p.clone(), 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::default())]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(52, Some(1))])]),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let unresolved = resolve_manifest(&manifest, &missing_slot_world);
		assert_eq!(unresolved.slot(1, b"x", 0), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(unresolved.slot(1, b"x", 1), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(unresolved.slot(1, b"x", 2), SlotLookup::Absent);
		assert!(unresolved.owned_ids.is_empty());
		assert!(unresolved.has_unresolved(b"x"));

		let contradicted_manifest = BuiltStatics {
			procs: vec![BuiltProcStatics {
				proc: p.clone(),
				locals: vec![BuiltStaticLocal {
					name: "x".to_owned(),
					nth: 0,
					constant: false
				}],
				reads: vec![BuiltLocalReads {
					name: "x".to_owned(),
					reads: vec![Some(0)],
					parsed: vec![]
				}]
			}],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Type("/datum/a".to_owned()),
						constant: false,
						computed: false,
						literal: None
					},
				],
				inits: vec![]
			}]
		};
		let contradicted_world = WorldSnapshot {
			proc_ids: HashMap::from([(p, 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::of_nodes(&[get_global("x", 71)]))]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(70, Some(1)), (71, Some(1))])]),
			type_owners: HashMap::from([(71, "/datum/a".to_owned())]),
			type_declared: HashMap::from([((String::from("/datum/a"), b"x".to_vec()), 71)]),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let contradicted = resolve_manifest(&contradicted_manifest, &contradicted_world);
		assert_eq!(contradicted.slot(1, b"x", 0), SlotLookup::Unresolved { replaceable: false });
		assert!(contradicted.owned_ids.is_empty());
	}

	#[test]
	fn resolve_table_only_rejects_mismatched_live_literals_when_order_differs() {
		let p1 = key("/p1", 0);
		let p2 = key("/p2", 0);
		let manifest = BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p1.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
				BuiltProcStatics {
					proc: p2.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
			],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(10.0f32.to_bits()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p2.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(20.0f32.to_bits()))
					},
				],
				inits: vec![]
			}]
		};

		let swapped_world = WorldSnapshot {
			proc_ids: HashMap::from([(p1.clone(), 1), (p2.clone(), 2)]),
			proc_uses: HashMap::from([(1, GlobalUses::default()), (2, GlobalUses::default())]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(50, Some(1)), (51, Some(1))])]),
			slot_values: HashMap::from([
				(50, RuntimeLiteral::Number(20.0f32.to_bits())),
				(51, RuntimeLiteral::Number(10.0f32.to_bits()))
			]),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let swapped = resolve_manifest(&manifest, &swapped_world);
		assert_eq!(swapped.slot(1, b"x", 0), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(swapped.slot(2, b"x", 0), SlotLookup::Unresolved { replaceable: true });
		assert!(swapped.owned_ids.is_empty());

		let matching_world = WorldSnapshot {
			slot_values: HashMap::from([
				(50, RuntimeLiteral::Number(10.0f32.to_bits())),
				(51, RuntimeLiteral::Number(20.0f32.to_bits()))
			]),
			..swapped_world
		};
		let matched = resolve_manifest(&manifest, &matching_world);
		assert_eq!(matched.slot(1, b"x", 0), SlotLookup::Resolved(50));
		assert_eq!(matched.slot(2, b"x", 0), SlotLookup::Resolved(51));
		assert_eq!(matched.owned_ids, BTreeSet::from([50, 51]));
	}

	#[test]
	fn resolve_table_only_rejects_unverified_or_swapped_resource_literals_after_start() {
		let p1 = key("/p1", 0);
		let p2 = key("/p2", 0);
		let manifest = BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p1.clone(),
					locals: vec![BuiltStaticLocal {
						name: "r".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
				BuiltProcStatics {
					proc: p2.clone(),
					locals: vec![BuiltStaticLocal {
						name: "r".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
			],
			names: vec![BuiltStaticName {
				name: "r".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Resource("a.dmi".to_owned()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p2.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Resource("b.dmi".to_owned()))
					},
				],
				inits: vec![]
			}]
		};

		let unverified_world = WorldSnapshot {
			proc_ids: HashMap::from([(p1.clone(), 1), (p2.clone(), 2)]),
			proc_uses: HashMap::from([(1, GlobalUses::default()), (2, GlobalUses::default())]),
			global_vars: HashMap::from([(b"r".to_vec(), vec![(50, Some(1)), (51, Some(1))])]),
			slot_values: HashMap::from([(50, RuntimeLiteral::Resource(2)), (51, RuntimeLiteral::Resource(1))]),
			world_started: true,
			init_complete: true,
			..WorldSnapshot::default()
		};
		let unverified = resolve_manifest(&manifest, &unverified_world);
		assert_eq!(unverified.slot(1, b"r", 0), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(unverified.slot(2, b"r", 0), SlotLookup::Unresolved { replaceable: true });
		assert!(unverified.owned_ids.is_empty());

		let swapped_world = WorldSnapshot {
			resource_ids: HashMap::from([("a.dmi".to_owned(), 1), ("b.dmi".to_owned(), 2)]),
			..unverified_world
		};
		let swapped = resolve_manifest(&manifest, &swapped_world);
		assert_eq!(swapped.slot(1, b"r", 0), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(swapped.slot(2, b"r", 0), SlotLookup::Unresolved { replaceable: true });
		assert!(swapped.owned_ids.is_empty());

		let matching_world = WorldSnapshot {
			slot_values: HashMap::from([(50, RuntimeLiteral::Resource(1)), (51, RuntimeLiteral::Resource(2))]),
			..swapped_world
		};
		let matched = resolve_manifest(&manifest, &matching_world);
		assert_eq!(matched.slot(1, b"r", 0), SlotLookup::Resolved(50));
		assert_eq!(matched.slot(2, b"r", 0), SlotLookup::Resolved(51));
		assert_eq!(matched.owned_ids, BTreeSet::from([50, 51]));
	}

	#[test]
	fn global_reads_disjointness_invalidates_contradictory_bindings_in_either_order() {
		let p1 = key("/p1", 0);
		let p2 = key("/p2", 0);
		let init_hash = dmasm::reload::init_fingerprint(&[Node::Instruction(Instruction::PushInt(9), ())], |_, _| None);

		let manifest_late_global = BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p1.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![BuiltLocalReads {
						name: "x".to_owned(),
						reads: vec![Some(0)],
						parsed: vec![]
					}]
				},
				BuiltProcStatics {
					proc: p2.clone(),
					locals: vec![],
					reads: vec![BuiltLocalReads {
						name: "x".to_owned(),
						reads: vec![None],
						parsed: vec![]
					}]
				},
			],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: false,
						computed: false,
						literal: None
					},
				],
				inits: vec![]
			}]
		};
		let world_late_global = WorldSnapshot {
			proc_ids: HashMap::from([(p1.clone(), 1), (p2.clone(), 2)]),
			proc_uses: HashMap::from([
				(1, GlobalUses::of_nodes(&[get_global("x", 70)])),
				(2, GlobalUses::of_nodes(&[get_global("x", 70)]))
			]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(70, Some(1)), (71, Some(1))])]),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let resolved = resolve_manifest(&manifest_late_global, &world_late_global);
		assert_eq!(resolved.slot(1, b"x", 0), SlotLookup::Unresolved { replaceable: false });
		assert!(!resolved.owned_ids.contains(&70));
		assert!(resolved.global_reads.get(b"x".as_slice()).is_some_and(|ids| ids.contains(&70)));

		let manifest_early_global = BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p2.clone(),
					locals: vec![],
					reads: vec![BuiltLocalReads {
						name: "x".to_owned(),
						reads: vec![None],
						parsed: vec![]
					}]
				},
				BuiltProcStatics {
					proc: p1.clone(),
					locals: vec![BuiltStaticLocal {
						name: "x".to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
			],
			names: vec![BuiltStaticName {
				name: "x".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: true,
						literal: None
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: false,
						computed: false,
						literal: None
					},
				],
				inits: vec![BuiltStaticInit {
					kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
					code_hash: Some(init_hash),
					reads: vec![]
				}]
			}]
		};
		let init_nodes = vec![Node::Instruction(Instruction::PushInt(9), ()), set_global("x", 70)];
		let world_early_global = WorldSnapshot {
			proc_ids: HashMap::from([(p1, 1), (p2, 2)]),
			proc_uses: HashMap::from([(1, GlobalUses::default()), (2, GlobalUses::of_nodes(&[get_global("x", 70)]))]),
			global_vars: HashMap::from([(b"x".to_vec(), vec![(70, Some(1)), (71, Some(1))])]),
			init_assigns: extract_init_assigns(&init_nodes, |_, _| None),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let resolved = resolve_manifest(&manifest_early_global, &world_early_global);
		assert_eq!(resolved.slot(1, b"x", 0), SlotLookup::Unresolved { replaceable: false });
		assert!(!resolved.owned_ids.contains(&70));
		assert!(resolved.global_reads.get(b"x".as_slice()).is_some_and(|ids| ids.contains(&70)));
	}

	#[test]
	fn resolves_operand_reads_inside_global_initializer() {
		let p = key("/p", 0);
		let rhs_nodes = vec![
			Node::Instruction(
				Instruction::GetVar(Variable::Global(GlobalVar::named(
					b"a",
					Some(StaticScope::Proc {
						path: "/proc/p".to_owned(),
						nth: 0
					})
				))),
				()
			),
			Node::Instruction(Instruction::PushInt(1), ()),
			Node::Instruction(Instruction::Add, ()),
		];
		let hash = dmasm::reload::init_fingerprint(&rhs_nodes, |_, _| None);
		let manifest = BuiltStatics {
			procs: vec![BuiltProcStatics {
				proc: p.clone(),
				locals: vec![
					BuiltStaticLocal {
						name: "a".to_owned(),
						nth: 0,
						constant: false
					},
					BuiltStaticLocal {
						name: "b".to_owned(),
						nth: 0,
						constant: false
					},
				],
				reads: vec![]
			}],
			names: vec![
				BuiltStaticName {
					name: "a".to_owned(),
					slots: vec![
						BuiltStaticSlot {
							kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 0 },
							constant: false,
							computed: false,
							literal: None
						},
						BuiltStaticSlot {
							kind: BuiltStaticKind::Global,
							constant: false,
							computed: false,
							literal: None
						},
					],
					inits: vec![]
				},
				BuiltStaticName {
					name: "b".to_owned(),
					slots: vec![BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 0 },
						constant: false,
						computed: true,
						literal: None
					}],
					inits: vec![BuiltStaticInit {
						kind: BuiltStaticKind::Proc { proc: p.clone(), nth: 0 },
						code_hash: Some(hash),
						reads: vec![("a".to_owned(), Some(0))]
					}]
				},
			]
		};
		let init_nodes = vec![
			get_global("a", 80),
			Node::Instruction(Instruction::PushInt(1), ()),
			Node::Instruction(Instruction::Add, ()),
			set_global("b", 82),
		];
		let world = WorldSnapshot {
			proc_ids: HashMap::from([(p, 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::default())]),
			global_vars: HashMap::from([(b"a".to_vec(), vec![(80, Some(1)), (81, Some(1))]), (b"b".to_vec(), vec![(82, Some(1))])]),
			init_assigns: extract_init_assigns(&init_nodes, |_, _| None),
			init_complete: true,
			..WorldSnapshot::default()
		};
		let resolved = resolve_manifest(&manifest, &world);
		assert_eq!(resolved.slot(1, b"a", 0), SlotLookup::Resolved(80));
		assert_eq!(resolved.slot(1, b"b", 0), SlotLookup::Resolved(82));
		assert_eq!(resolved.owned_ids, BTreeSet::from([80, 82]));
	}

	#[test]
	fn apply_kept_renumbers_and_retains_retired_slots_in_owned_ids() {
		let mut statics = ProcStatics {
			initialized: true,
			..ProcStatics::new()
		};
		statics.record_owned(10, b"x".to_vec(), 0, 50);
		statics.record_owned(10, b"x".to_vec(), 1, 51);
		statics.slots.insert((10, b"x".to_vec(), 2), SlotState::Unresolved { replaceable: true });
		statics.slots.insert((10, b"x".to_vec(), 3), SlotState::Unresolved { replaceable: false });
		statics.apply_kept(10, b"x", &[(1, 0), (3, 2), (4, 3)], None);
		assert_eq!(statics.slot(10, b"x", 0), SlotLookup::Absent);
		assert_eq!(statics.slot(10, b"x", 1), SlotLookup::Resolved(50));
		assert_eq!(statics.slot(10, b"x", 2), SlotLookup::Absent);
		assert_eq!(statics.slot(10, b"x", 3), SlotLookup::Unresolved { replaceable: true });
		assert_eq!(statics.slot(10, b"x", 4), SlotLookup::Unresolved { replaceable: false });
		assert_eq!(statics.owned_ids, BTreeSet::from([50, 51]));

		statics.retire_proc(10);
		assert!(statics.slots.is_empty());
		assert_eq!(statics.owned_ids, BTreeSet::from([50, 51]));
	}

	#[test]
	fn staged_deferred_tracks_renumbered_statics_and_inserted_overrides_across_two_reloads() {
		let mut base = ProcStatics {
			initialized: true,
			..ProcStatics::new()
		};
		base.record_owned(100, b"x".to_vec(), 0, 500);
		base.slots.insert((100, b"rep".to_vec(), 0), SlotState::Unresolved { replaceable: true });
		base.slots
			.insert((100, b"fixed".to_vec(), 0), SlotState::Unresolved { replaceable: false });
		base.slots.insert((100, b"comp".to_vec(), 0), SlotState::Unresolved { replaceable: true });
		let mut staged = StagedDeferred::from_live(&base);

		let live = |path: &str| if path == "/datum/a/f" { vec![100] } else { vec![] };
		let no_fallback = |_: u32, _: &[LocalReads]| HashMap::new();

		let first = HotReloadRequest {
			plan: dmasm::reload::Plan {
				new_procs: vec![dmasm::reload::NewProc {
					type_path: "/datum/a".to_owned(),
					name: "f".to_owned(),
					declared: false,
					verb: false,
					code: dmasm::reload::ProcReload {
						proc: key("/datum/a/f", 0),
						nodes: vec![],
						locals: vec![],
						params: vec![],
						settings: None,
						statics: vec![],
						warnings: vec![]
					}
				}],
				reloads: vec![dmasm::reload::ProcReload {
					proc: key("/datum/a/f", 0),
					nodes: vec![],
					locals: vec![],
					params: vec![],
					settings: None,
					statics: vec![
						dmasm::reload::StaticVar {
							name: "x".to_owned(),
							scope: StaticScope::Proc {
								path: "/datum/a/f".to_owned(),
								nth: 0
							},
							value: None,
							init: None,
							constant: false
						},
						dmasm::reload::StaticVar {
							name: "rep".to_owned(),
							scope: StaticScope::Proc {
								path: "/datum/a/f".to_owned(),
								nth: 0
							},
							value: Some(dmasm::reload::ConstValue::Number(11.0)),
							init: None,
							constant: false
						},
						dmasm::reload::StaticVar {
							name: "fixed".to_owned(),
							scope: StaticScope::Proc {
								path: "/datum/a/f".to_owned(),
								nth: 0
							},
							value: Some(dmasm::reload::ConstValue::Number(12.0)),
							init: None,
							constant: false
						},
						dmasm::reload::StaticVar {
							name: "comp".to_owned(),
							scope: StaticScope::Proc {
								path: "/datum/a/f".to_owned(),
								nth: 0
							},
							value: None,
							init: None,
							constant: false
						},
					],
					warnings: vec![]
				}],
				..Default::default()
			},
			local_reads: vec![
				LocalReads {
					proc: key("/datum/a/f", 0),
					name: "x".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(1, 0)]
				},
				LocalReads {
					proc: key("/datum/a/f", 0),
					name: "rep".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(0, 0)]
				},
				LocalReads {
					proc: key("/datum/a/f", 0),
					name: "fixed".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(0, 0)]
				},
				LocalReads {
					proc: key("/datum/a/f", 0),
					name: "comp".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(0, 0)]
				},
			],
			..Default::default()
		};
		let pre1 = staged.stage_request(&first, live, no_fallback);
		assert_eq!(StagedDeferred::resolve_in(&pre1, &key("/datum/a/f", 0)), Some(100));
		assert_eq!(staged.statics.slot(100, b"x", 1), SlotLookup::Resolved(500));
		assert!(staged.allocated_later.contains(&(100, b"x".to_vec(), 0)));
		assert!(staged.allocated_later.contains(&(100, b"rep".to_vec(), 0)));
		assert!(!staged.allocated_later.contains(&(100, b"fixed".to_vec(), 0)));
		assert!(!staged.allocated_later.contains(&(100, b"comp".to_vec(), 0)));
		assert_eq!(base.slot(100, b"rep", 0), SlotLookup::Unresolved { replaceable: true });

		let second = HotReloadRequest {
			local_reads: vec![
				LocalReads {
					proc: key("/datum/a/f", 1),
					name: "x".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(0, 0), (1, 1)]
				},
				LocalReads {
					proc: key("/datum/a/f", 1),
					name: "rep".to_owned(),
					reads: vec![],
					parsed: vec![],
					kept: vec![(2, 0)]
				},
			],
			..Default::default()
		};
		let pre2 = staged.stage_request(&second, live, no_fallback);
		assert_eq!(StagedDeferred::resolve_in(&pre2, &key("/datum/a/f", 0)), None);
		assert_eq!(StagedDeferred::resolve_in(&pre2, &key("/datum/a/f", 1)), Some(100));
		assert_eq!(staged.statics.slot(100, b"x", 1), SlotLookup::Resolved(500));
		assert!(staged.allocated_later.contains(&(100, b"x".to_vec(), 0)));
		assert!(!staged.allocated_later.contains(&(100, b"rep".to_vec(), 0)));
		assert!(staged.allocated_later.contains(&(100, b"rep".to_vec(), 2)));

		let removed = HotReloadRequest {
			plan: dmasm::reload::Plan {
				removed_procs: vec![dmasm::reload::RemovedProc {
					type_path: "/datum/a".to_owned(),
					name: "f".to_owned(),
					proc: key("/datum/a/f", 1),
					verb: false
				}],
				..Default::default()
			},
			..Default::default()
		};
		let _ = staged.stage_request(&removed, live, no_fallback);
		assert!(!staged.allocated_later.iter().any(|(p, ..)| *p == 100));
	}

	#[test]
	fn table_only_literal_verification_covers_strings_null_paths_procs_and_world_started_gate() {
		let p1 = key("/p1", 0);
		let p2 = key("/p2", 0);
		let p_pair = |name: &str, l1: BuiltStaticValue, l2: BuiltStaticValue| BuiltStatics {
			procs: vec![
				BuiltProcStatics {
					proc: p1.clone(),
					locals: vec![BuiltStaticLocal {
						name: name.to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
				BuiltProcStatics {
					proc: p2.clone(),
					locals: vec![BuiltStaticLocal {
						name: name.to_owned(),
						nth: 0,
						constant: false
					}],
					reads: vec![]
				},
			],
			names: vec![BuiltStaticName {
				name: name.to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(l1)
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p2.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(l2)
					},
				],
				inits: vec![]
			}]
		};
		let world_for = |name: &[u8], v1: RuntimeLiteral, v2: RuntimeLiteral| WorldSnapshot {
			proc_ids: HashMap::from([(p1.clone(), 1), (p2.clone(), 2)]),
			proc_uses: HashMap::from([(1, GlobalUses::default()), (2, GlobalUses::default())]),
			global_vars: HashMap::from([(name.to_vec(), vec![(10, Some(0)), (11, Some(0))])]),
			slot_values: HashMap::from([(10, v1), (11, v2)]),
			init_complete: true,
			..WorldSnapshot::default()
		};

		let str_manifest = p_pair(
			"s",
			BuiltStaticValue::String("alpha".to_owned()),
			BuiltStaticValue::String("beta".to_owned())
		);
		let matched = resolve_manifest(
			&str_manifest,
			&world_for(
				b"s",
				RuntimeLiteral::String("alpha".to_owned()),
				RuntimeLiteral::String("beta".to_owned())
			)
		);
		assert_eq!(
			(matched.slot(1, b"s", 0), matched.slot(2, b"s", 0)),
			(SlotLookup::Resolved(10), SlotLookup::Resolved(11))
		);
		let mismatched = resolve_manifest(
			&str_manifest,
			&world_for(
				b"s",
				RuntimeLiteral::String("beta".to_owned()),
				RuntimeLiteral::String("alpha".to_owned())
			)
		);
		assert_eq!(
			(mismatched.slot(1, b"s", 0), mismatched.slot(2, b"s", 0)),
			(SlotLookup::Unresolved { replaceable: true }, SlotLookup::Unresolved { replaceable: true })
		);

		let null_manifest = p_pair("n", BuiltStaticValue::Null, BuiltStaticValue::String("x".to_owned()));
		let matched = resolve_manifest(
			&null_manifest,
			&world_for(b"n", RuntimeLiteral::Null, RuntimeLiteral::String("x".to_owned()))
		);
		assert_eq!(
			(matched.slot(1, b"n", 0), matched.slot(2, b"n", 0)),
			(SlotLookup::Resolved(10), SlotLookup::Resolved(11))
		);
		let mismatched = resolve_manifest(
			&null_manifest,
			&world_for(b"n", RuntimeLiteral::Number(0), RuntimeLiteral::String("x".to_owned()))
		);
		assert_eq!(mismatched.slot(1, b"n", 0), SlotLookup::Unresolved { replaceable: true });

		let path_manifest = p_pair(
			"t",
			BuiltStaticValue::Path("/datum/a".to_owned()),
			BuiltStaticValue::Path("/datum/a/proc/f".to_owned())
		);
		let matched = resolve_manifest(
			&path_manifest,
			&world_for(
				b"t",
				RuntimeLiteral::Path("/datum/a".to_owned()),
				RuntimeLiteral::Path("/datum/a/f".to_owned())
			)
		);
		assert_eq!(
			(matched.slot(1, b"t", 0), matched.slot(2, b"t", 0)),
			(SlotLookup::Resolved(10), SlotLookup::Resolved(11))
		);
		let wrong_proc = resolve_manifest(
			&path_manifest,
			&world_for(
				b"t",
				RuntimeLiteral::Path("/datum/a".to_owned()),
				RuntimeLiteral::Path("/datum/a/g".to_owned())
			)
		);
		assert_eq!(
			(wrong_proc.slot(1, b"t", 0), wrong_proc.slot(2, b"t", 0)),
			(SlotLookup::Unresolved { replaceable: true }, SlotLookup::Unresolved { replaceable: true })
		);

		let equal_siblings = p_pair(
			"eq",
			BuiltStaticValue::Number(10.0f32.to_bits()),
			BuiltStaticValue::Number(10.0f32.to_bits())
		);
		let equal_resolved = resolve_manifest(
			&equal_siblings,
			&world_for(
				b"eq",
				RuntimeLiteral::Number(10.0f32.to_bits()),
				RuntimeLiteral::Number(10.0f32.to_bits())
			)
		);
		assert_eq!(
			(equal_resolved.slot(1, b"eq", 0), equal_resolved.slot(2, b"eq", 0)),
			(SlotLookup::Resolved(10), SlotLookup::Resolved(11))
		);

		let root_and_proc = BuiltStatics {
			procs: vec![BuiltProcStatics {
				proc: p1.clone(),
				locals: vec![BuiltStaticLocal {
					name: "g".to_owned(),
					nth: 0,
					constant: false
				}],
				reads: vec![]
			}],
			names: vec![BuiltStaticName {
				name: "g".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(1.0f32.to_bits()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: false,
						computed: false,
						literal: Some(BuiltStaticValue::Number(2.0f32.to_bits()))
					},
				],
				inits: vec![]
			}]
		};
		let mutated_root_before_start = WorldSnapshot {
			proc_ids: HashMap::from([(p1.clone(), 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::default())]),
			global_vars: HashMap::from([(b"g".to_vec(), vec![(20, Some(0)), (21, Some(0))])]),
			slot_values: HashMap::from([
				(20, RuntimeLiteral::Number(99.0f32.to_bits())),
				(21, RuntimeLiteral::Number(2.0f32.to_bits()))
			]),
			init_complete: true,
			world_started: false,
			..WorldSnapshot::default()
		};
		assert_eq!(
			resolve_manifest(&root_and_proc, &mutated_root_before_start).slot(1, b"g", 0),
			SlotLookup::Unresolved { replaceable: true }
		);
		let mutated_root_after_start = WorldSnapshot {
			world_started: true,
			..mutated_root_before_start
		};
		assert_eq!(
			resolve_manifest(&root_and_proc, &mutated_root_after_start).slot(1, b"g", 0),
			SlotLookup::Resolved(21)
		);

		let mutated_proc_after_start = WorldSnapshot {
			slot_values: HashMap::from([
				(20, RuntimeLiteral::Number(99.0f32.to_bits())),
				(21, RuntimeLiteral::Number(77.0f32.to_bits()))
			]),
			..mutated_root_after_start
		};
		assert_eq!(
			resolve_manifest(&root_and_proc, &mutated_proc_after_start).slot(1, b"g", 0),
			SlotLookup::Unresolved { replaceable: true }
		);

		let root_const_and_proc = BuiltStatics {
			procs: vec![BuiltProcStatics {
				proc: p1.clone(),
				locals: vec![BuiltStaticLocal {
					name: "c".to_owned(),
					nth: 0,
					constant: true
				}],
				reads: vec![]
			}],
			names: vec![BuiltStaticName {
				name: "c".to_owned(),
				slots: vec![
					BuiltStaticSlot {
						kind: BuiltStaticKind::Global,
						constant: true,
						computed: false,
						literal: Some(BuiltStaticValue::Number(1.0f32.to_bits()))
					},
					BuiltStaticSlot {
						kind: BuiltStaticKind::Proc { proc: p1.clone(), nth: 0 },
						constant: true,
						computed: false,
						literal: Some(BuiltStaticValue::Number(2.0f32.to_bits()))
					},
				],
				inits: vec![]
			}]
		};
		let mutated_root_const_after_start = WorldSnapshot {
			proc_ids: HashMap::from([(p1, 1)]),
			proc_uses: HashMap::from([(1, GlobalUses::default())]),
			global_vars: HashMap::from([(b"c".to_vec(), vec![(30, Some(var_flags::CONST)), (31, Some(var_flags::CONST))])]),
			slot_values: HashMap::from([
				(30, RuntimeLiteral::Number(99.0f32.to_bits())),
				(31, RuntimeLiteral::Number(2.0f32.to_bits()))
			]),
			init_complete: true,
			world_started: true,
			..WorldSnapshot::default()
		};
		assert_eq!(
			resolve_manifest(&root_const_and_proc, &mutated_root_const_after_start).slot(1, b"c", 0),
			SlotLookup::Unresolved { replaceable: true }
		);
	}
}

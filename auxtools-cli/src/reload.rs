use std::{collections::BTreeMap, path::PathBuf};

use auxtools_protocol::{
	BuiltLocalReads, BuiltProcStatics, BuiltStaticInit, BuiltStaticKind, BuiltStaticLocal, BuiltStaticName, BuiltStaticSlot, BuiltStaticValue,
	BuiltStatics, HotReloadRequest, LocalBlock, LocalDeclaration, LocalReads, LocalStatement, ParsedRead, ProcLocalScopes, ReadOf, ShadowingProc,
	SourceGlobals
};
use dmasm::{
	diagnostic::Id,
	reload::{
		locals, BuiltStaticKind as ReloadStaticKind, BuiltStaticValue as ReloadStaticValue, Changes, GlobalInit, Plan, ProcKey, ProcReload, Refusal,
		Snapshot, StaticVar
	},
	Node, StaticScope
};

mod reads;

pub const RESTART: &str = "Rebuild the .dmb, then restart the world to load all of the new code.";

pub fn request(
	changes: &Changes,
	before: &Snapshot,
	shadowing_procs: Vec<ShadowingProc>,
	source_globals: SourceGlobals,
	restarted: bool
) -> HotReloadRequest {
	let mut plan = changes.plan.clone();
	let mut local_reads = without_existing_statics(&mut plan, changes, before);
	local_reads.extend(removed_locals(&plan, before));
	let global_init = changes.global_init.clone().filter(|_| restarted);
	if let Some(init) = &global_init {
		local_reads.extend(owners_locals(init, &plan, before));
	}
	HotReloadRequest {
		shadowing_procs,
		local_reads,
		plan,
		resources: vec![],
		resource_dirs: vec![],
		global_init,
		source_globals
	}
}

pub fn unmatched_locals(changes: &Changes, before: &Snapshot) -> Vec<Refusal> {
	let mut refused = vec![];
	for code in &changes.plan.reloads {
		let (old, new) = old_and_new_locals(code, changes, before);
		for unmatched in locals::matched(&old, &new).1 {
			refused.push(Refusal {
				file: before.proc_file(&code.proc),
				line: Some(unmatched.line),
				..Refusal::new(
					Id::DuplicateDefinition,
					code.proc.to_string(),
					format!(
						"cannot match static or const local variables with this name in blocks of the same kind ({} now, {} before)",
						unmatched.new, unmatched.old
					)
				)
				.named(unmatched.name)
			});
		}
	}
	refused
}

fn old_and_new_locals<'a>(code: &ProcReload, changes: &'a Changes, before: &'a Snapshot) -> (Vec<locals::Declared<'a>>, Vec<locals::Declared<'a>>) {
	let old = before.proc_code(&code.proc);
	let new = if code.statics.is_empty() {
		None
	} else {
		changes.new_code(&code.proc).or(old)
	};
	let declared = |body: Option<&'a dreammaker::ast::Block>| body.map(|body| locals::declared(body)).unwrap_or_default();
	(declared(old), declared(new))
}

pub fn source_globals(source: &Snapshot) -> SourceGlobals {
	SourceGlobals {
		names: (source.tree().root().get().vars.iter())
			.filter(|(_, var)| var.declaration.is_some())
			.map(|(name, _)| name.to_string())
			.collect(),
		shadowing_procs: shadowing_procs(source),
		local_scopes: local_scopes(source)
	}
}

pub fn built_statics(source: &Snapshot) -> BuiltStatics {
	let mut procs = vec![];
	for key in source.procs() {
		let old = OldLocals::of(source, key);
		if old.declared.is_empty() {
			continue;
		}
		let locals = old
			.declared
			.iter()
			.map(|local| BuiltStaticLocal {
				name: local.name.to_owned(),
				nth: local.nth_of_name,
				constant: local.constant
			})
			.collect();
		let reads = old
			.reads
			.into_iter()
			.map(|entry| BuiltLocalReads {
				name: entry.name,
				reads: entry.reads,
				parsed: entry.parsed
			})
			.collect();
		procs.push(BuiltProcStatics {
			proc: key.clone(),
			locals,
			reads
		});
	}
	let mut by_name: BTreeMap<String, BuiltStaticName> = BTreeMap::new();
	for entry in source.built_statics() {
		let kind = match entry.kind {
			ReloadStaticKind::Global => BuiltStaticKind::Global,
			ReloadStaticKind::Type(path) => BuiltStaticKind::Type(path),
			ReloadStaticKind::Proc { proc, nth } => BuiltStaticKind::Proc { proc, nth }
		};
		let group = by_name.entry(entry.name.clone()).or_insert_with(|| BuiltStaticName {
			name: entry.name,
			slots: vec![],
			inits: vec![]
		});
		let literal = entry.literal.map(|value| match value {
			ReloadStaticValue::Null => BuiltStaticValue::Null,
			ReloadStaticValue::Number(bits) => BuiltStaticValue::Number(bits),
			ReloadStaticValue::String(text) => BuiltStaticValue::String(text),
			ReloadStaticValue::Path(path) => BuiltStaticValue::Path(path),
			ReloadStaticValue::Resource(res) => BuiltStaticValue::Resource(res)
		});
		group.slots.push(BuiltStaticSlot {
			kind: kind.clone(),
			constant: entry.constant,
			computed: entry.computed,
			literal
		});
		if entry.computed {
			group.inits.push(BuiltStaticInit {
				kind,
				code_hash: entry.init_hash,
				reads: entry.init_reads
			});
		}
	}
	BuiltStatics {
		procs,
		names: by_name.into_values().collect()
	}
}

pub fn local_scopes(source: &Snapshot) -> Vec<ProcLocalScopes> {
	let mut found = vec![];
	for key in source.procs() {
		let Some(extracted) = source.proc_duplicate_local_scopes(key) else {
			continue;
		};
		let mut files: Vec<String> = vec![];
		let mut file_index = |file_id: Option<dreammaker::FileId>| -> Option<u32> {
			let name = source.debug_file_name(file_id?);
			let at = files.iter().position(|had| *had == name).unwrap_or_else(|| {
				files.push(name);
				files.len() - 1
			});
			Some(at as u32)
		};
		let statements = extracted
			.statements
			.into_iter()
			.map(|stmt| LocalStatement {
				block: stmt.block,
				file: file_index(stmt.file),
				first_line: stmt.first_line,
				last_line: stmt.last_line
			})
			.collect();
		let blocks = extracted
			.blocks
			.into_iter()
			.map(|block| LocalBlock {
				parent: block.parent,
				first_statement: block.first_statement,
				end_statement: block.end_statement
			})
			.collect();
		let declarations = extracted
			.declarations
			.into_iter()
			.map(|decl| LocalDeclaration {
				name: decl.name,
				block: decl.block,
				statement: decl.statement,
				line: decl.line
			})
			.collect();
		found.push(ProcLocalScopes {
			proc: key.clone(),
			files,
			declarations,
			blocks,
			statements
		});
	}
	found.sort_by(|a, b| a.proc.cmp(&b.proc));
	found
}

pub fn shadowing_procs(source: &Snapshot) -> Vec<ShadowingProc> {
	let globals = &source.tree().root().get().vars;
	let mut found = vec![];
	for key in source.procs() {
		let Some(code) = source.proc_code(key) else {
			continue;
		};
		let mut shadowed: Vec<&str> = (locals::declared(code).iter())
			.map(|local| local.name)
			.filter(|name| globals.contains_key(*name))
			.collect();
		if shadowed.is_empty() {
			continue;
		}
		shadowed.sort_unstable();
		shadowed.dedup();
		let old = OldLocals::of(source, key);
		for global in shadowed {
			let (reads, parsed) = (old.reads.iter())
				.find(|entry| entry.name == global)
				.map(|entry| (entry.reads.clone(), entry.parsed.clone()))
				.unwrap_or_default();
			found.push(ShadowingProc {
				global: global.to_owned(),
				proc: key.clone(),
				reads,
				parsed
			});
		}
	}
	found
}

fn without_existing_statics(plan: &mut Plan, changes: &Changes, before: &Snapshot) -> Vec<LocalReads> {
	let mut found = vec![];
	for code in &mut plan.reloads {
		let old = OldLocals::of(before, &code.proc);
		if code.statics.is_empty() && old.declared.is_empty() {
			continue;
		}
		let (_, new_locals) = old_and_new_locals(code, changes, before);
		let (matched, _) = locals::matched(&old.declared, &new_locals);
		let was = |name: &str, nth: u32| matched.iter().find(|(had, new, _)| *had == name && *new == nth).map(|(.., old)| *old);
		let sent = |local: &StaticVar, read_now: bool| -> Option<bool> {
			let old_nth = was(&local.name, local_number(&local.scope));
			let initialized = local.init.is_some() && local.value.is_none() && !local.constant;
			if local.constant {
				return (old_nth.is_none() || read_now).then_some(old_nth.is_some());
			}
			if !old_nth.is_some_and(|old_nth| old.read_as(&local.name, old_nth)) {
				return (old_nth.is_none() || read_now && !initialized).then_some(false);
			}
			(read_now && !initialized && old.parsed(&local.name)).then_some(false)
		};
		let run_once: Vec<&[Node]> = (code.statics.iter())
			.filter(|local| !local.constant && local.value.is_none())
			.filter(|local| sent(local, reads_static(&code.nodes, &local.name, &local.scope)).is_some())
			.filter_map(|local| Some(&local.init.as_ref()?.nodes[..]))
			.collect();
		let sending: Vec<Option<bool>> = (code.statics.iter())
			.map(|local| {
				let read_now = std::iter::once(&code.nodes[..])
					.chain(run_once.iter().copied())
					.any(|nodes| reads_static(nodes, &local.name, &local.scope));
				sent(local, read_now)
			})
			.collect();
		let mut sending = sending.into_iter();
		code.statics.retain_mut(|local| {
			let Some(constant) = sending.next().flatten() else {
				return false;
			};
			local.constant = constant;
			true
		});
		let mut names: Vec<&str> = old.declared.iter().map(|local| local.name).collect();
		for entry in &old.reads {
			if !names.contains(&entry.name.as_str()) {
				names.push(entry.name.as_str());
			}
		}
		let mut seen_names: Vec<&str> = vec![];
		for name in names {
			if seen_names.contains(&name) {
				continue;
			}
			seen_names.push(name);
			let (reads, parsed) = old
				.reads
				.iter()
				.find(|entry| entry.name == name)
				.map(|entry| (entry.reads.clone(), entry.parsed.clone()))
				.unwrap_or_default();
			found.push(LocalReads {
				proc: code.proc.clone(),
				name: name.to_owned(),
				reads,
				parsed,
				kept: matched
					.iter()
					.filter(|(had, ..)| *had == name)
					.map(|(_, new, old)| (*new, *old))
					.collect()
			});
		}
	}
	found
}

fn removed_locals(plan: &Plan, before: &Snapshot) -> Vec<LocalReads> {
	let mut found = vec![];
	for removed in &plan.removed_procs {
		let old = OldLocals::of(before, &removed.proc);
		let mut seen_names: Vec<&str> = vec![];
		for name in old
			.declared
			.iter()
			.map(|local| local.name)
			.chain(old.reads.iter().map(|e| e.name.as_str()))
		{
			if seen_names.contains(&name) {
				continue;
			}
			seen_names.push(name);
			let (reads, parsed) = old
				.reads
				.iter()
				.find(|entry| entry.name == name)
				.map(|entry| (entry.reads.clone(), entry.parsed.clone()))
				.unwrap_or_default();
			found.push(LocalReads {
				proc: removed.proc.clone(),
				name: name.to_owned(),
				reads,
				parsed,
				kept: vec![]
			});
		}
	}
	found
}

fn owners_locals(init: &GlobalInit, plan: &Plan, before: &Snapshot) -> Vec<LocalReads> {
	let mut found = vec![];
	let mut seen: Vec<&ProcKey> = vec![];
	for owner in init.owners.iter().flatten() {
		if owner.new {
			continue;
		}
		let proc = &owner.proc;
		if seen.contains(&proc) || plan.reloads.iter().any(|code| code.proc == *proc) {
			continue;
		}
		seen.push(proc);
		let old = OldLocals::of(before, proc);
		let mut seen_names: Vec<&str> = vec![];
		for name in old
			.declared
			.iter()
			.map(|local| local.name)
			.chain(old.reads.iter().map(|e| e.name.as_str()))
		{
			if seen_names.contains(&name) {
				continue;
			}
			seen_names.push(name);
			let (reads, parsed) = old
				.reads
				.iter()
				.find(|entry| entry.name == name)
				.map(|entry| (entry.reads.clone(), entry.parsed.clone()))
				.unwrap_or_default();
			found.push(LocalReads {
				proc: proc.clone(),
				name: name.to_owned(),
				reads,
				parsed,
				kept: old
					.declared
					.iter()
					.filter(|local| local.name == name)
					.map(|local| (local.nth_of_name, local.nth_of_name))
					.collect()
			});
		}
	}
	found
}

struct OldLocalReads {
	name: String,
	reads: Vec<Option<u32>>,
	parsed: Vec<ParsedRead>
}

struct OldLocals<'a> {
	declared: Vec<locals::Declared<'a>>,
	reads: Vec<OldLocalReads>
}

impl<'a> OldLocals<'a> {
	fn of(snapshot: &'a Snapshot, proc: &ProcKey) -> Self {
		let body = snapshot.proc_code(proc).map_or(&[][..], |code| &code[..]);
		let declared = locals::declared(body);
		let mut names: Vec<&str> = declared.iter().map(|local| local.name).collect();
		names.sort_unstable();
		names.dedup();
		if names.is_empty() {
			return Self { declared, reads: vec![] };
		}
		let reads = match snapshot.compile(proc) {
			Ok(old) => local_reads(&old.nodes)
				.into_iter()
				.filter(|(name, _)| names.contains(&name.as_str()))
				.map(|(name, reads)| OldLocalReads { name, reads, parsed: vec![] })
				.collect(),
			Err(_) => {
				let params = snapshot.proc_parameters(proc).unwrap_or_default();
				names
					.into_iter()
					.map(|name| OldLocalReads {
						name: name.to_owned(),
						reads: vec![],
						parsed: reads::parsed_reads(params, body, name)
					})
					.filter(|entry| !entry.parsed.is_empty())
					.collect()
			}
		};
		Self { declared, reads }
	}

	fn parsed(&self, name: &str) -> bool {
		self.reads.iter().any(|entry| entry.name == name && !entry.parsed.is_empty())
	}

	fn read_as(&self, name: &str, nth: u32) -> bool {
		self.reads
			.iter()
			.any(|entry| entry.name == name && (entry.reads.contains(&Some(nth)) || entry.parsed.iter().any(|read| read.of == ReadOf::Local(nth))))
	}
}

const fn local_number(scope: &StaticScope) -> u32 {
	match scope {
		StaticScope::Proc { nth, .. } => *nth,
		_ => 0
	}
}

fn local_reads(nodes: &[Node]) -> Vec<(String, Vec<Option<u32>>)> {
	let mut out: Vec<(String, Vec<Option<u32>>)> = vec![];
	for node in nodes {
		let Node::Instruction(ins, _) = node else {
			continue;
		};
		for var in ins.variables() {
			for global in var.globals() {
				let name = String::from_utf8_lossy(&global.name.0);
				let read = match &global.scope {
					Some(StaticScope::Proc { nth, .. }) => Some(*nth),
					_ => None
				};
				match out.iter_mut().find(|(had, _)| *had == name) {
					Some((_, reads)) => reads.push(read),
					None => out.push((name.into_owned(), vec![read]))
				}
			}
		}
	}
	out
}

fn reads_static(nodes: &[Node], name: &str, scope: &StaticScope) -> bool {
	nodes.iter().any(|node| {
		let Node::Instruction(ins, _) = node else {
			return false;
		};
		ins.variables().iter().any(|var| {
			var.globals()
				.iter()
				.any(|global| global.name.0 == name.as_bytes() && global.scope.as_ref() == Some(scope))
		})
	})
}

pub fn resource_names(request: &HotReloadRequest) -> Vec<String> {
	#[derive(Default)]
	struct ResourceNames(Vec<String>);

	impl ResourceNames {
		fn value(&mut self, value: &dmasm::reload::ConstValue) {
			if let dmasm::reload::ConstValue::Resource(name) = value {
				self.add(name);
			}
		}

		fn add(&mut self, name: &str) {
			if !self.0.iter().any(|had| had == name) {
				self.0.push(name.to_owned());
			}
		}

		fn code(&mut self, nodes: &[dmasm::Node], statics: &[dmasm::reload::StaticVar]) {
			let _ = dmasm::assembler::assemble(nodes, self);
			for local in statics {
				if let Some(value) = &local.value {
					self.value(value);
				}
				if let Some(init) = &local.init {
					self.code(&init.nodes, &init.statics);
				}
			}
		}
	}

	impl dmasm::assembler::AssembleEnv for ResourceNames {
		fn get_string_index(&mut self, _: &[u8]) -> Option<u32> {
			Some(0)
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

		fn get_resource_index(&mut self, path: &str) -> Option<u32> {
			self.add(path);
			Some(0)
		}

		fn get_instance(&mut self, _: &str, _: &[u32]) -> Option<u32> {
			Some(0)
		}
	}

	let mut named = ResourceNames::default();
	let plan = &request.plan;
	for code in plan.reloads.iter().chain(plan.new_procs.iter().map(|new| &new.code)) {
		named.code(&code.nodes, &code.statics);
	}
	for code in plan.init_procs.iter().filter_map(|init| init.code.as_ref()) {
		named.code(&code.nodes, &code.statics);
	}
	for default in plan
		.var_defaults
		.iter()
		.map(|d| &d.value)
		.chain(plan.builtin_defaults.iter().map(|d| &d.value))
	{
		named.value(default);
	}
	for new in &plan.new_types {
		for (_, field) in &new.fields {
			named.value(field);
		}
	}
	for var in &plan.new_vars {
		named.value(&var.value);
		if let Some(init) = &var.init {
			named.code(&init.nodes, &init.statics);
		}
	}
	for var in &plan.redeclared {
		if let Some(value) = &var.value {
			named.value(value);
		}
		if let Some(init) = &var.init {
			named.code(&init.nodes, &init.statics);
		}
	}
	if let Some(init) = &request.global_init {
		named.code(&init.code.nodes, &init.code.statics);
	}
	named.0
}

pub fn merge(changes: &mut Changes, more: Changes) {
	for reload in more.plan.reloads {
		if !changes.plan.reloads.iter().any(|r| r.proc == reload.proc) {
			changes.plan.reloads.push(reload);
		}
	}
	changes.plan.var_defaults.extend(more.plan.var_defaults);
	changes.plan.builtin_defaults.extend(more.plan.builtin_defaults);
	for init in more.plan.init_procs {
		if !changes.plan.init_procs.iter().any(|i| i.type_path == init.type_path) {
			changes.plan.init_procs.push(init);
		}
	}
	changes.warnings.extend(more.warnings);
	changes.refused.extend(more.refused);
}

pub fn refuse_hidden(old: &Snapshot, new: &Snapshot, changes: &mut Changes) {
	if changes.plan.new_types.is_empty() && changes.plan.new_procs.is_empty() && changes.plan.new_vars.is_empty() {
		return;
	}
	let mut fixed = old.parse_errors();
	for error in new.parse_errors() {
		if let Some(at) = fixed.iter().position(|e| e.key() == error.key()) {
			fixed.remove(at);
		}
	}
	for error in fixed {
		changes.refused.push(Refusal {
			file: Some(error.file),
			line: Some(error.line),
			..Refusal::new(
				Id::FixedParseError,
				"",
				format!("a resolved parse error may have obscured some definitions: {}", error.description)
			)
		});
	}
}

pub fn refuse_other_maps(built: &Snapshot, new: &Snapshot, changes: &mut Changes) {
	refuse_other_files(built.maps(), new.maps(), changes, Id::MapsChanged, "compiled maps changed");
}

pub fn refuse_other_scripts(built: &Snapshot, new: &Snapshot, changes: &mut Changes) {
	refuse_other_files(
		built.scripts(),
		new.scripts(),
		changes,
		Id::ScriptsChanged,
		"included .dms scripts changed"
	);
}

fn refuse_other_files(built: &[PathBuf], new: &[PathBuf], changes: &mut Changes, id: Id, what: &str) {
	let listed = |files: &[PathBuf], others: &[PathBuf]| {
		files
			.iter()
			.filter(|file| !others.contains(file))
			.map(|file| file.display().to_string())
			.collect::<Vec<_>>()
	};
	let (added, removed) = (listed(new, built), listed(built, new));
	let mut changed = vec![];
	if !added.is_empty() {
		changed.push(format!("added {}", added.join(", ")));
	}
	if !removed.is_empty() {
		changed.push(format!("removed {}", removed.join(", ")));
	}
	if !changed.is_empty() {
		changes.refused.push(Refusal::new(id, "", format!("{}: {}", what, changed.join("; "))));
	}
}

#[cfg(test)]
mod tests {
	use std::{
		collections::HashSet,
		path::{Path, PathBuf}
	};

	use dmasm::reload::{diff, Changes, ParseOptions, Snapshot};

	use auxtools_protocol::{HotReloadRequest, ReadOf, SourceGlobals};

	use super::{built_statics, merge, request, shadowing_procs, source_globals, unmatched_locals};

	fn edited(name: &str, before: &str, after: &str) -> (Snapshot, Changes) {
		let dir = std::env::temp_dir().join(format!("auxtools-reload-{}-{}", name, std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		std::fs::write(dir.join("world.dme"), "#include \"code.dm\"\n").unwrap();
		let parse = |code: &str| {
			std::fs::write(dir.join("code.dm"), code).unwrap();
			Snapshot::parse(&dir.join("world.dme"), &ParseOptions::default()).unwrap()
		};
		let old = parse(before);
		let new = parse(after);
		let files: HashSet<PathBuf> = [Path::new("code.dm").to_owned()].into_iter().collect();
		let changes = diff(&old, &new, Some(&files));
		let _ = std::fs::remove_dir_all(&dir);
		assert!(changes.refused.is_empty(), "{:?}", changes.refused);
		(old, changes)
	}

	#[test]
	fn a_request_sends_the_local_consts_the_new_code_reads() {
		let before = "var/LIMIT = 1\n/proc/f()\n\tvar/const/LIMIT = 5\n\tvar/const/UNREAD = 2\n\treturn LIMIT\n/proc/g()\n\treturn LIMIT\n";
		let after = "var/LIMIT = 1\n/proc/f()\n\tvar/const/LIMIT = 10\n\tvar/const/UNREAD = 2\n\treturn LIMIT\n/proc/g()\n\tvar/const/LIMIT = \
		             7\n\treturn LIMIT\n";
		let (old, changes) = edited("consts", before, after);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<String> = sent
			.plan
			.reloads
			.iter()
			.flat_map(|reload| {
				reload
					.statics
					.iter()
					.map(move |local| format!("{} {} {}", reload.proc, local.name, local.constant))
			})
			.collect();
		assert_eq!(statics, ["/f LIMIT true", "/g LIMIT false"]);
	}

	#[test]
	fn a_request_sends_the_local_consts_a_new_statics_initializer_reads() {
		let before = "/proc/f()\n\tvar/const/SEED = 1\n\treturn SEED\n";
		let after = "/proc/f()\n\tvar/const/SEED = 2\n\tvar/static/list/cache = list(SEED)\n\treturn cache\n";
		let (old, changes) = edited("initializer-consts", before, after);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<String> = sent.plan.reloads[0]
			.statics
			.iter()
			.map(|local| format!("{} {}", local.name, local.constant))
			.collect();
		assert_eq!(statics, ["SEED true", "cache false"]);
	}

	#[test]
	fn a_request_tells_a_procs_locals_from_globals_of_their_name() {
		let before = "var/LIMIT = 1\n/proc/f()\n\tvar/const/LIMIT = 5\n\treturn global.LIMIT\n/proc/g()\n\tvar/static/LIMIT = \
		              7\n\tLIMIT++\n\treturn list(LIMIT, global.LIMIT)\n";
		let after = before.replace("return global.LIMIT", "return LIMIT").replace("LIMIT++", "LIMIT += 2");
		let (old, changes) = edited("told-apart", before, &after);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<String> = sent
			.plan
			.reloads
			.iter()
			.flat_map(|reload| {
				reload
					.statics
					.iter()
					.map(move |local| format!("{} {} {}", reload.proc, local.name, local.constant))
			})
			.collect();
		assert_eq!(statics, ["/f LIMIT true"]);
		let reads: Vec<String> = sent
			.local_reads
			.iter()
			.map(|reads| format!("{} {} {:?}", reads.proc, reads.name, reads.reads))
			.collect();
		assert_eq!(reads, ["/f LIMIT [None]", "/g LIMIT [Some(0), Some(0), None]"]);
	}

	#[test]
	fn a_request_sends_the_statics_that_old_code_dmasm_cant_compile_reads_with_their_values() {
		let twice = "/datum/t/proc/f()\n\treturn 0\n/datum/t/f()\n\treturn 1\n/datum/t/f()\n\treturn 2\n";
		let before = format!("{twice}/proc/f()\n\tvar/static/count = 0\n\tcount++\n\tif (/datum/t::f())\n\t\treturn count\n");
		let after = before.replace("\tif (/datum/t::f())\n\t\treturn count", "\tvar/static/added = 1\n\treturn count + added");
		let (old, changes) = edited("uncompiled-statics", &before, &after);
		assert!(old.compile(&changes.plan.reloads[0].proc).is_err(), "dmasm compiles the old code");
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<&str> = sent.plan.reloads[0].statics.iter().map(|local| local.name.as_str()).collect();
		assert_eq!(statics, ["count", "added"]);
		assert_eq!(sent.local_reads[0].kept, [(0, 0)]);
	}

	#[test]
	fn a_request_leaves_out_an_unread_static_whose_initializer_ran_at_the_start() {
		let before = "/proc/register()\n\treturn 1\n/proc/f()\n\tvar/static/kept = register()\n\tvar/static/plain = 2\n\treturn 0\n";
		let (old, changes) = edited("unread-initialized", before, &before.replace("return 0\n", "return kept + plain\n"));
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<&str> = sent.plan.reloads[0].statics.iter().map(|local| local.name.as_str()).collect();
		assert_eq!(statics, ["plain"]);
	}

	#[test]
	fn a_request_sends_a_const_as_new_and_a_static_with_its_value_when_old_code_that_doesnt_compile_reads_a_global() {
		let twice = "/datum/t/proc/f()\n\treturn 0\n/datum/t/f()\n\treturn 1\n/datum/t/f()\n\treturn 2\n";
		let before = format!(
			"var/LIMIT = 1\n{twice}/proc/f()\n\tvar/const/LIMIT = 5\n\tvar/static/count = 0\n\tcount++\n\tif (/datum/t::f())\n\t\treturn \
			 global.LIMIT + count\n"
		);
		let after = before.replace("\tif (/datum/t::f())\n\t\treturn global.LIMIT + count", "\treturn LIMIT + count");
		let (old, changes) = edited("uncompiled-global", &before, &after);
		assert!(old.compile(&changes.plan.reloads[0].proc).is_err(), "dmasm compiles the old code");
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<String> = sent.plan.reloads[0]
			.statics
			.iter()
			.map(|local| format!("{} {}", local.name, local.constant))
			.collect();
		assert_eq!(statics, ["LIMIT true", "count false"]);
		assert_eq!(parsed_reads(&sent), ["LIMIT [] 13-13:-", "count [] 11-11:0 13-13:0"]);
		let kept: Vec<String> = sent.local_reads.iter().map(|reads| format!("{} {:?}", reads.name, reads.kept)).collect();
		assert_eq!(kept, ["LIMIT [(0, 0)]", "count [(0, 0)]"]);
	}

	#[test]
	fn a_request_keeps_a_const_that_old_code_that_doesnt_compile_reads_beside_a_parameter_default_that_reads_a_global() {
		let twice = "/datum/t/proc/f()\n\treturn 0\n/datum/t/f()\n\treturn 1\n/datum/t/f()\n\treturn 2\n";
		let before =
			format!("var/LIMIT = 1\n{twice}/proc/f(x = global.LIMIT)\n\tvar/const/LIMIT = 5\n\tif (/datum/t::f())\n\t\treturn list(LIMIT + 1, x)\n");
		let after = before.replace("\tif (/datum/t::f())\n\t\treturn list(LIMIT + 1, x)", "\treturn LIMIT");
		let (old, changes) = edited("uncompiled-default", &before, &after);
		assert!(old.compile(&changes.plan.reloads[0].proc).is_err(), "dmasm compiles the old code");
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<String> = sent.plan.reloads[0]
			.statics
			.iter()
			.map(|local| format!("{} {}", local.name, local.constant))
			.collect();
		assert_eq!(statics, ["LIMIT true"]);
		assert_eq!(parsed_reads(&sent), ["LIMIT [] 8-8:- 11-11:0"]);
	}

	fn parsed_reads(sent: &HotReloadRequest) -> Vec<String> {
		sent.local_reads
			.iter()
			.map(|reads| {
				let parsed = reads.parsed.iter().map(|read| {
					let of = match read.of {
						auxtools_protocol::ReadOf::Local(nth) => nth.to_string(),
						auxtools_protocol::ReadOf::Global => "-".to_owned(),
						auxtools_protocol::ReadOf::Either => "?".to_owned()
					};
					format!(" {}-{}:{}", read.first_line, read.last_line, of)
				});
				format!("{} {:?}{}", reads.name, reads.reads, parsed.collect::<String>())
			})
			.collect()
	}

	fn sent_statics(sent: &HotReloadRequest) -> Vec<String> {
		sent.plan
			.reloads
			.iter()
			.flat_map(|reload| reload.statics.iter().map(|local| format!("{} {:?}", local.name, local.scope)))
			.collect()
	}

	#[test]
	fn a_request_keeps_a_static_in_its_branch_when_a_branch_is_added_above() {
		let before = "/proc/f(x)\n\tif (x == 1)\n\t\tvar/static/n = 0\n\t\tn++\n\t\treturn n\n";
		let added = "\tif (x == 2)\n\t\tvar/static/n = 10\n\t\tn++\n\t\treturn n\n";
		let after = before.replace("\tif (x == 1)", &format!("{added}\tif (x == 1)"));
		let (old, changes) = edited("branch-added", before, &after);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		assert_eq!(sent_statics(&sent), ["n Proc { path: \"/proc/f\", nth: 0 }"]);
		let kept: Vec<String> = sent.local_reads.iter().map(|reads| format!("{} {:?}", reads.name, reads.kept)).collect();
		assert_eq!(kept, ["n [(1, 0)]"]);

		let (old, changes) = edited("branch-edited", before, &before.replace("x == 1", "x > 0"));
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		assert!(sent_statics(&sent).is_empty(), "expected no statics sent, got {:?}", sent_statics(&sent));
		assert_eq!(sent.local_reads[0].kept, [(0, 0)]);
	}

	#[test]
	fn a_request_sends_kept_pairs_for_unread_computed_statics_across_branch_insertion() {
		let before = "/proc/mk(n)\n\treturn n\n/proc/f(x)\n\tif (x == 1)\n\t\tvar/static/n = mk(1)\n\treturn 0\n";
		let after = "/proc/mk(n)\n\treturn n\n/proc/f(x)\n\tif (x == 2)\n\t\tvar/static/n = mk(2)\n\t\treturn n\n\tif (x == 1)\n\t\tvar/static/n = \
		             mk(1)\n\t\treturn n\n\treturn 0\n";
		let (old, changes) = edited("unread-branch-added", before, after);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		assert_eq!(sent_statics(&sent), ["n Proc { path: \"/proc/f\", nth: 0 }"]);
		let kept: Vec<String> = sent.local_reads.iter().map(|reads| format!("{} {:?}", reads.name, reads.kept)).collect();
		assert_eq!(kept, ["n [(1, 0)]"]);
	}

	#[test]
	fn a_request_is_refused_when_locals_of_a_name_cant_be_matched() {
		let before = "/proc/f(x)\n\tif (x == 1)\n\t\tvar/static/n = 0\n\t\tn++\n\t\treturn n\n";
		let added = "\tif (x == 2)\n\t\tvar/static/n = 10\n\t\tn++\n\t\treturn n\n";
		let after = before.replace("\tif (x == 1)", &format!("{added}\tif (x == 3)"));
		let (old, changes) = edited("branch-unmatched", before, &after);
		let refused: Vec<String> = unmatched_locals(&changes, &old).iter().map(ToString::to_string).collect();
		assert_eq!(refused, [
			"code.dm:3: /f: n: cannot match static or const local variables with this name in blocks of the same kind (2 now, 1 before)"
		]);
	}

	#[test]
	fn a_request_sends_the_reads_of_a_local_that_the_new_code_renamed() {
		let before = "/proc/f()\n\tvar/static/n = 7\n\tn++\n\treturn n\n";
		let (old, changes) = edited("renamed", before, "/proc/f()\n\tvar/m = 7\n\tm++\n\treturn m\n");
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let reads: Vec<String> = sent
			.local_reads
			.iter()
			.map(|reads| format!("{} {} {:?}", reads.proc, reads.name, reads.kept))
			.collect();
		assert_eq!(reads, ["/f n []"]);
	}

	#[test]
	fn a_request_leaves_out_a_static_that_neither_code_reads() {
		let before = "var/state = 0\n/proc/register()\n\treturn 1\n/proc/f()\n\tvar/static/state = register()\n\treturn global.state + 1\n";
		let (old, changes) = edited("unread-static", before, &before.replace("global.state + 1", "global.state + 2"));
		assert_eq!(changes.plan.reloads[0].statics.len(), 1, "{:?}", changes.plan);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let statics: Vec<&str> = sent.plan.reloads[0].statics.iter().map(|local| local.name.as_str()).collect();
		assert!(statics.is_empty(), "expected no statics sent, got {:?}", statics);
	}

	#[test]
	fn a_request_sends_the_reads_of_a_removed_procs_locals() {
		let before = "var/const/N = 5\n/datum/t\n/datum/t/proc/f()\n\tvar/static/N = 7\n\tN++\n\treturn N + global.N\n";
		let (old, changes) = edited("removed", before, "var/const/N = 5\n/datum/t\n");
		assert_eq!(changes.plan.removed_procs.len(), 1, "{:?}", changes.plan);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let reads: Vec<String> = sent
			.local_reads
			.iter()
			.map(|reads| format!("{} {} {:?} {:?}", reads.proc, reads.name, reads.reads, reads.kept))
			.collect();
		assert_eq!(reads, ["/datum/t/f N [Some(0), Some(0), None] []"]);
	}

	#[test]
	fn a_request_is_the_plan_without_the_statics_the_world_has() {
		let before = "/datum/a\n\tvar/old = 1\n/proc/f()\n\tvar/static/kept = 1\n\treturn kept\n/proc/g()\n\treturn 1\n";
		let after = "/datum/a\n/proc/f()\n\tvar/static/kept = 1\n\tvar/static/added = 2\n\treturn kept + added\n/proc/g()\n\treturn 2\n";
		let (old, changes) = edited("statics", before, after);
		let statics = |plan: &dmasm::reload::Plan| -> Vec<String> {
			let f = plan.reloads.iter().find(|reload| reload.proc.path == "/f").expect("f isn't reloaded");
			f.statics.iter().map(|local| local.name.clone()).collect()
		};
		assert_eq!(statics(&changes.plan), ["kept", "added"]);

		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		assert_eq!(statics(&sent.plan), ["added"]);
		let procs = |plan: &dmasm::reload::Plan| plan.reloads.iter().map(|reload| reload.proc.to_string()).collect::<Vec<_>>();
		assert_eq!(procs(&sent.plan), procs(&changes.plan));
		assert_eq!(sent.plan.removed_vars, changes.plan.removed_vars);
		assert_eq!(sent.plan.removed_vars.len(), 1);
		assert_eq!(sent.plan.len(), changes.plan.len());
		assert!(sent.resources.is_empty() && sent.resource_dirs.is_empty());
	}

	#[test]
	fn every_proc_whose_static_shares_a_root_variables_name_is_listed() {
		let source = "var/N = 5\nvar/x = 1\n/proc/a()\n\treturn N\n/proc/b()\n\tvar/static/N = 7\n\treturn N\n/proc/c()\n\tif \
		              (prob(50))\n\t\tvar/const/N = 8\n\t\treturn N\n/proc/d()\n\tvar/static/N = 9\n\treturn N + \
		              global.N\n/proc/e()\n\tvar/static/M = 1\n\treturn M\n/proc/q()\n\treturn 1\n";
		let (old, changes) = edited("shadowing", source, &source.replace("\treturn 1\n", "\treturn 2\n"));
		assert!(changes.plan.redeclared.is_empty(), "{:?}", changes.plan);
		let sent = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false);
		let procs: Vec<String> = sent
			.shadowing_procs
			.iter()
			.map(|p| format!("{} {} {:?}", p.global, p.proc.path, p.reads))
			.collect();
		assert_eq!(procs, ["N /b [Some(0)]", "N /c [Some(0)]", "N /d [Some(0), None]"]);
		let names = source_globals(&old).names;
		assert!(
			names.iter().any(|name| name == "N") && names.iter().any(|name| name == "x"),
			"{:?}",
			names
		);
		assert!(!names.iter().any(|name| name == "M"), "{:?}", names);
	}

	#[test]
	fn a_proc_whose_old_code_does_not_compile_is_listed_with_its_parsed_reads() {
		let source = "var/N = 5\n/datum/t/proc/f()\n\treturn 0\n/datum/t/f()\n\treturn 1\n/datum/t/f()\n\treturn 2\n/proc/p()\n\tvar/static/N = \
		              2\n\tN++\n\tif (/datum/t::f())\n\t\treturn N\n";
		let (old, _) = edited("shadowing-parsed", source, source);
		let listed = shadowing_procs(&old);
		assert_eq!(listed.len(), 1, "{:?}", listed);
		assert_eq!((listed[0].global.as_str(), listed[0].proc.path.as_str()), ("N", "/p"));
		assert!(listed[0].reads.is_empty(), "{:?}", listed[0]);
		assert!(
			!listed[0].parsed.is_empty() && listed[0].parsed.iter().all(|read| read.of == ReadOf::Local(0)),
			"{:?}",
			listed[0]
		);
	}

	#[test]
	fn the_global_init_proc_goes_to_a_world_that_restarted() {
		let (old, changes) = edited("global-init", "var/list/all = list(1)\n", "var/list/all = list(2)\n");
		assert!(changes.global_init.is_some(), "{:?}", changes.deferred);
		assert!(request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), false)
			.global_init
			.is_none());
		let restarted = request(&changes, &old, shadowing_procs(&old), SourceGlobals::default(), true);
		assert_eq!(restarted.global_init, changes.global_init);
		assert!(changes.plan.is_empty() && !restarted.is_empty());
	}

	#[test]
	fn merged_changes_reload_a_proc_once() {
		let before = "/proc/f()\n\treturn 1\n/proc/g()\n\treturn 1\n";
		let (_, mut changes) = edited("merge-f", before, &before.replace("/proc/f()\n\treturn 1", "/proc/f()\n\treturn 2"));
		let (_, both) = edited("merge-both", before, &before.replace("return 1", "return 2"));
		merge(&mut changes, both);
		let mut procs: Vec<&str> = changes.plan.reloads.iter().map(|reload| reload.proc.path.as_str()).collect();
		procs.sort_unstable();
		assert_eq!(procs, ["/f", "/g"]);
	}

	#[test]
	fn built_statics_describes_unread_consts_and_initializer_order() {
		let source = [
			"#define PAIR if (1) { var/static/x = mk(1); } if (1) { var/static/x = mk(2); }",
			"/proc/mk(n)",
			"\treturn n",
			"var/x = mk(10)",
			"/proc/p_mac()",
			"\tPAIR",
			"\tvar/const/c = 5",
			"\treturn 0",
			"/datum/a",
			"\tvar/static/x = 20",
			"\tproc/f()",
			"\t\tvar/static/x = mk(30)",
			"\t\treturn 0",
			"/datum/a/f()",
			"\tvar/static/x = mk(30)",
			"\treturn 0",
			""
		]
		.join("\n");
		let (old, _) = edited("built-statics", &source, &source);
		let manifest = built_statics(&old);

		let p_mac = manifest.procs.iter().find(|entry| entry.proc.path == "/p_mac").expect("p_mac listed");
		assert_eq!(
			p_mac
				.locals
				.iter()
				.map(|local| (local.name.as_str(), local.nth, local.constant))
				.collect::<Vec<_>>(),
			[("x", 0, false), ("x", 1, false), ("c", 0, true)]
		);
		assert!(p_mac.reads.is_empty(), "unread statics have no proc reads: {:?}", p_mac.reads);

		let x = manifest.names.iter().find(|entry| entry.name == "x").expect("x listed");
		assert_eq!(x.slots.len(), 6, "{:?}", x.slots);
		assert_eq!(x.inits.len(), 5, "{:?}", x.inits);
		assert_eq!(x.inits.iter().map(|init| &init.kind).collect::<Vec<_>>(), [
			&auxtools_protocol::BuiltStaticKind::Proc {
				proc: dmasm::reload::ProcKey {
					path: "/p_mac".to_owned(),
					override_id: 0
				},
				nth: 0
			},
			&auxtools_protocol::BuiltStaticKind::Proc {
				proc: dmasm::reload::ProcKey {
					path: "/p_mac".to_owned(),
					override_id: 0
				},
				nth: 1
			},
			&auxtools_protocol::BuiltStaticKind::Global,
			&auxtools_protocol::BuiltStaticKind::Proc {
				proc: dmasm::reload::ProcKey {
					path: "/datum/a/f".to_owned(),
					override_id: 0
				},
				nth: 0
			},
			&auxtools_protocol::BuiltStaticKind::Proc {
				proc: dmasm::reload::ProcKey {
					path: "/datum/a/f".to_owned(),
					override_id: 1
				},
				nth: 0
			}
		]);
		assert!(x.inits.iter().all(|init| init.code_hash.is_some()), "{:?}", x.inits);
		assert_ne!(x.inits[0].code_hash, x.inits[1].code_hash);
		assert_eq!(x.inits[3].code_hash, x.inits[4].code_hash);
		let c = manifest.names.iter().find(|entry| entry.name == "c").expect("c listed");
		assert_eq!(c.slots.len(), 1);
		assert_eq!(c.slots[0].literal, Some(auxtools_protocol::BuiltStaticValue::Number(5.0f32.to_bits())));
		let type_x = x
			.slots
			.iter()
			.find(|slot| matches!(&slot.kind, auxtools_protocol::BuiltStaticKind::Type(path) if path == "/datum/a"))
			.expect("type x listed");
		assert_eq!(type_x.literal, Some(auxtools_protocol::BuiltStaticValue::Number(20.0f32.to_bits())));
	}

	#[test]
	fn source_globals_lists_local_scopes_only_for_procs_with_duplicate_names() {
		let source = "\
/proc/unique(a)
\tvar/first = 1
\tvar/second = 2
\treturn first + second
/proc/shared(a, b)
\tvar/outer = 0
\tif (a)
\t\tvar/twin = 1
\t\touter += twin
\tif (b)
\t\tvar/twin = 2
\t\touter += twin
\treturn outer
";
		let (old, _) = edited("local-scopes", source, source);
		let globals = source_globals(&old);
		assert_eq!(globals.local_scopes.len(), 1, "{:?}", globals.local_scopes);
		let entry = &globals.local_scopes[0];
		assert_eq!(entry.proc.path, "/shared");
		assert_eq!(entry.files, ["code.dm"]);
		let names: Vec<&str> = entry.declarations.iter().map(|decl| decl.name.as_str()).collect();
		assert_eq!(names, ["outer", "twin", "twin"]);
	}

	#[test]
	fn source_globals_updates_local_scopes_across_incremental_file_reload() {
		let dir = std::env::temp_dir().join(format!("auxtools-reload-with-kept-scopes-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		std::fs::write(dir.join("world.dme"), "#include \"code.dm\"\n").unwrap();
		std::fs::write(
			dir.join("code.dm"),
			"/proc/p(a)\n\tif (a)\n\t\tvar/x = 1\n\t\treturn x\n\tif (!a)\n\t\tvar/x = 2\n\t\treturn x\n"
		)
		.unwrap();
		let mut snapshot = Snapshot::parse(&dir.join("world.dme"), &ParseOptions::default()).unwrap();
		let initial = source_globals(&snapshot);
		assert_eq!(
			initial.local_scopes[0]
				.declarations
				.iter()
				.map(|decl| (decl.name.as_str(), decl.line))
				.collect::<Vec<_>>(),
			[("x", 3), ("x", 6)]
		);

		std::fs::write(
			dir.join("code.dm"),
			"\n\n/proc/p(a)\n\tvar/lead = 0\n\tif (a)\n\t\tvar/x = 1\n\t\treturn x + lead\n\tif (!a)\n\t\tvar/x = 2\n\t\treturn x + lead\n"
		)
		.unwrap();
		let reload = snapshot.reload_files(&dir, &[Path::new("code.dm")]).unwrap();
		let updated = snapshot.with_kept(&reload, source_globals);
		assert_eq!(
			updated.local_scopes[0]
				.declarations
				.iter()
				.map(|decl| (decl.name.as_str(), decl.line))
				.collect::<Vec<_>>(),
			[("lead", 4), ("x", 6), ("x", 9)]
		);
		let _ = std::fs::remove_dir_all(&dir);
	}
}

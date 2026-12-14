use std::{
	collections::{BTreeMap, BTreeSet},
	sync::Mutex
};

use auxtools::{
	internals::{procs::ProcInternals, raw_types},
	*
};

#[derive(Default)]
pub struct AssembleEnv {
	strings: CodeStrings
}

#[derive(Default, Clone)]
pub struct CodeStrings {
	held: BTreeMap<u32, StringRef>,
	outlives_run: bool
}

static KEPT_FOR_WORLD: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

static HELD_BY_INSTALLED: Mutex<BTreeMap<u32, Vec<u32>>> = Mutex::new(BTreeMap::new());

impl CodeStrings {
	pub fn intern(&mut self, string: &[u8]) -> Option<u32> {
		let string = crate::byond().string_ref_bytes(string).ok()?;
		let id = string.id().index();
		self.held.entry(id).or_insert(string);
		Some(id)
	}

	pub fn extend(&mut self, other: CodeStrings) {
		self.held.extend(other.held);
		self.outlives_run |= other.outlives_run;
	}

	pub fn keep_for_world(self) {
		let mut kept = KEPT_FOR_WORLD.lock().unwrap();
		for (id, string) in self.held {
			if kept.insert(id) {
				std::mem::forget(string);
			}
		}
	}

	pub const fn outlives_run(&self) -> bool {
		self.outlives_run
	}

	fn hold_while_installed(&self, proc: &Proc) {
		let held = self
			.held
			.iter()
			.map(|(&id, string)| {
				std::mem::forget(string.clone());
				id
			})
			.collect();
		let replaced = HELD_BY_INSTALLED.lock().unwrap().insert(proc.id().index(), held);
		for id in replaced.into_iter().flatten() {
			release_string(id);
		}
	}

	pub fn after_run(self, finished: bool) {
		if !finished || self.outlives_run {
			self.keep_for_world();
		}
	}

	pub const fn forget(self) {
		std::mem::forget(self);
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

#[shutdown(world)]
fn forget_kept_strings(_: auxtools::Byond) {
	KEPT_FOR_WORLD.lock().unwrap().clear();
	HELD_BY_INSTALLED.lock().unwrap().clear();
}

#[derive(Clone)]
pub struct Assembled {
	pub bytecode: Vec<u32>,
	pub strings: CodeStrings
}

impl Assembled {
	pub fn install(self, proc: &Proc) -> Result<CodeStrings, String> {
		unsafe { proc.set_bytecode(self.bytecode) }.map_err(|e| e.to_string())?;
		self.strings.hold_while_installed(proc);
		Ok(self.strings)
	}
}

pub fn assemble(nodes: &[dmasm::Node]) -> Result<Assembled, dmasm::assembler::AssembleError> {
	let mut env = AssembleEnv::default();
	let bytecode = dmasm::assembler::assemble(nodes, &mut env)?;
	let mut strings = env.strings;
	strings.outlives_run = nodes
		.iter()
		.any(|node| matches!(node, dmasm::Node::Instruction(dmasm::Instruction::Spawn(_), _)));
	Ok(Assembled { bytecode, strings })
}

pub fn variable_name_index(name: &[u8]) -> Option<u32> {
	let id = crate::byond().string_ref_bytes(name).ok()?.id();
	unsafe {
		let names = *raw_types::funcs::VARIABLE_NAME_ENTRIES;
		(0..*raw_types::funcs::VARIABLE_NAME_COUNT).find(|&i| *names.add(i as usize) == id)
	}
}

impl AssembleEnv {
	pub fn type_value(path: &str) -> Option<(u8, u32)> {
		match path {
			"/list" => return Some((raw_types::values::ValueTag::ListTypepath.0, 0)),
			"/savefile" => return Some((raw_types::values::ValueTag::SaveFileTypepath.0, 0)),
			"/client" => return Some((raw_types::values::ValueTag::ClientTypepath.0, 0)),
			_ => {}
		}

		if let Some(res) = Self::eval_with_name("text2path(name)", path) {
			return Some((res.raw().tag.0, unsafe { res.raw().data.id }));
		}
		if let Some(id) = crate::hot_reload::image_type(path) {
			return Some((raw_types::values::ValueTag::ImageTypepath.0, id));
		}
		added_type(path)
	}

	fn eval_with_name(code: &str, arg: &str) -> Option<Value> {
		let arg = crate::byond().string(arg).ok()?;
		Self::eval_with(code, &[("name", &arg)])
	}

	fn eval_with(code: &str, params: &[(&str, &Value)]) -> Option<Value> {
		let names: Vec<&str> = params.iter().map(|(name, _)| *name).collect();
		let values: Vec<&Value> = params.iter().map(|(_, value)| *value).collect();
		let expr = dmasm::compiler::compile_expr_for(code, &names, crate::world_byond()).unwrap();
		let assembled = assemble(&expr).unwrap();

		let proc = crate::byond().proc("/proc/auxtools_expr_stub")?;
		let returned = match crate::server::Evaluation::run_stub(&proc, assembled, &[], &values, |call| call()).ok()? {
			crate::server::StubRun::Returned(returned) => returned,
			crate::server::StubRun::WorldEnded => std::panic::resume_unwind(Box::new(crate::WorldEnded)),
			_ => return None
		};
		let res = returned.result();

		if res == crate::byond().null() {
			return None;
		}

		Some(res)
	}

	pub fn has_proc(object: &Value, name: &str) -> bool {
		let Ok(name) = crate::byond().string(name) else {
			return false;
		};
		Self::eval_with("hascall(object, name)", &[("object", object), ("name", &name)]).is_some_and(|has| has.is_truthy())
	}
}

fn last_definition(path: &str) -> Option<Proc> {
	let mut last = None;
	let mut n = 0;
	while let Some(proc) = crate::byond().proc_override(path, n) {
		last = Some(proc);
		n += 1;
	}
	last
}

fn declaration(path: &str) -> Option<Proc> {
	let overrides = crate::byond().proc_overrides(path);
	overrides.iter().find(|proc| declares(proc)).or_else(|| overrides.first()).cloned()
}

fn declares(proc: &Proc) -> bool {
	let path = entry_path(proc);
	path.contains("/proc/") || path.contains("/verb/")
}

pub fn entry_path(proc: &Proc) -> String {
	String::from(unsafe { StringRef::from_id((*proc.entry()).path) })
}

pub fn first_override(path: &str) -> Option<Proc> {
	crate::byond().proc_overrides(path).into_iter().find(|proc| entry_path(proc) == path)
}

fn added_type(path: &str) -> Option<(u8, u32)> {
	let id = crate::hot_reload::type_id(path)?;
	let tag = ancestry(path)
		.iter()
		.skip(1)
		.find_map(|parent| AssembleEnv::eval_with_name("text2path(name)", parent))?
		.raw()
		.tag
		.0;
	Some((tag, id))
}

fn ancestry(ty: &str) -> Vec<String> {
	let ty = ty.trim_end_matches('/');
	if let Some(paths) = crate::hot_reload::ancestry(ty) {
		return paths;
	}
	let mut paths = vec![];
	let mut at = ty;
	while !at.is_empty() {
		paths.push(at.to_owned());
		at = at.rsplit_once('/').map_or("", |(parent, _)| parent);
	}
	paths
}

fn found(proc: Proc, warning: Option<String>) -> dmasm::compiler::FoundProc {
	dmasm::compiler::FoundProc {
		tag: raw_types::values::ValueTag::ProcRef.0,
		data: proc.id().index(),
		warning
	}
}

fn visible_ancestors<'a>(builtins: &dreammaker::objtree::ObjectTree, ancestors: &'a [String], name: &str) -> Vec<&'a str> {
	let mut out = Vec::new();
	let mut hide_procs = false;
	for at in ancestors {
		let hidden = hide_procs
			&& builtins
				.find(at)
				.and_then(|ty| ty.get_proc_declaration(name))
				.is_some_and(|decl| decl.location.is_builtins());
		if !hidden {
			out.push(at.as_str());
		}
		if builtins.find(at).is_some_and(|ty| ty.hides_builtin_procs()) {
			hide_procs = true;
		}
	}
	out
}

pub fn type_proc(ty: &str, name: &str) -> Result<dmasm::compiler::FoundProc, String> {
	if AssembleEnv::type_of(ty).is_none() {
		return Err(format!("type {} not found in the running world", ty));
	}
	let builtins = dmasm::compiler::builtin_object_tree(crate::world_byond());
	let ancestors = ancestry(ty);
	visible_ancestors(builtins, &ancestors, name)
		.into_iter()
		.find_map(|at| last_definition(&format!("{}/{}", at, name)))
		.map(|proc| found(proc, None))
		.ok_or_else(|| format!("{} has no proc named {}", ty, name))
}

pub fn proc_path(path: &str) -> Option<dmasm::compiler::FoundProc> {
	let (ty, name) = path.rsplit_once("/proc/").or_else(|| path.rsplit_once("/verb/"))?;
	if name.is_empty() || name.contains('/') {
		return None;
	}
	if ty.is_empty() {
		return declaration(path).map(|proc| found(proc, None));
	}
	let builtins = dmasm::compiler::builtin_object_tree(crate::world_byond());
	let ancestors = ancestry(ty);
	let (at, proc) = visible_ancestors(builtins, &ancestors, name)
		.into_iter()
		.filter_map(|at| declaration(&format!("{}/{}", at, name)).map(|proc| (at, proc)))
		.next_back()?;
	let warning = (at != ty).then(|| {
		format!(
			"{}: DreamMaker does not accept this path because {} is not declared on {}. Use {}/proc/{} instead",
			path, name, ty, at, name
		)
	});
	Some(found(proc, warning))
}

impl AssembleEnv {
	pub fn proc_index(path: &str) -> Option<u32> {
		let proc = if path.contains("/proc/") || path.contains("/verb/") {
			declaration(path)
		} else {
			crate::byond().proc(path)
		};
		proc.map(|p| p.id().index())
	}

	pub fn type_of(path: &str) -> Option<(u8, u32)> {
		Self::type_value(path).or_else(|| first_override(path).map(|proc| (raw_types::values::ValueTag::ProcRef.0, proc.id().index())))
	}

	pub fn resource_index(path: &str) -> Option<u32> {
		if !crate::world_resources::is_loaded() {
			return crate::world_resources::built_id(&resource_file(path)?);
		}
		let res = resource_paths(path).find_map(|path| {
			Self::eval_with_name("fcopy_rsc(name)", &path).or_else(|| Self::eval_with_name("fcopy_rsc(name)", &case_insensitive_path(&path)?))
		})?;

		if res.raw().tag != raw_types::values::ValueTag::Resource {
			return None;
		}

		Some(unsafe { res.raw().data.id })
	}
}

impl dmasm::assembler::AssembleEnv for AssembleEnv {
	fn get_string_index(&mut self, string: &[u8]) -> Option<u32> {
		self.strings.intern(string)
	}

	fn get_variable_name_index(&mut self, name: &[u8]) -> Option<u32> {
		variable_name_index(name)
	}

	fn get_proc_index(&mut self, path: &str) -> Option<u32> {
		Self::proc_index(path)
	}

	fn get_type(&mut self, path: &str) -> Option<(u8, u32)> {
		Self::type_of(path)
	}

	fn get_resource_index(&mut self, path: &str) -> Option<u32> {
		Self::resource_index(path)
	}

	fn has_caller_and_callee(&self) -> bool {
		crate::has_caller_and_callee()
	}
}

pub(crate) static RESOURCE_DIRS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);

fn resource_paths(path: &str) -> impl Iterator<Item = String> + '_ {
	let dirs = RESOURCE_DIRS.lock().map(|dirs| dirs.clone()).unwrap_or_default();
	std::iter::once(path.to_owned()).chain(dirs.into_iter().map(move |dir| format!("{}/{}", dir.trim_end_matches('/'), path)))
}

pub(crate) fn resource_file(path: &str) -> Option<std::path::PathBuf> {
	resource_paths(path).find_map(|path| {
		let file = std::path::Path::new(&path);
		if file.is_file() {
			return Some(file.to_owned());
		}
		case_insensitive_path(&path).map(Into::into)
	})
}

fn case_insensitive_path(path: &str) -> Option<String> {
	use std::path::{Component, Path, PathBuf};

	if Path::new(path).exists() {
		return None;
	}
	let mut found = PathBuf::new();
	for component in Path::new(path).components() {
		let Component::Normal(part) = component else {
			found.push(component);
			continue;
		};
		let exact = found.join(part);
		if exact.symlink_metadata().is_ok() {
			found = exact;
			continue;
		}
		let part = part.to_str()?;
		let dir = if found.as_os_str().is_empty() { Path::new(".") } else { found.as_path() };
		let mut names: Vec<String> = std::fs::read_dir(dir)
			.ok()?
			.filter_map(|entry| entry.ok()?.file_name().into_string().ok())
			.filter(|name| name.eq_ignore_ascii_case(part))
			.collect();
		names.sort();
		found.push(names.into_iter().next()?);
	}
	found.to_str().map(|found| found.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
	use super::visible_ancestors;

	#[test]
	fn visible_ancestors_hide_builtin_procs_on_1643_only() {
		let b1643 = dmasm::compiler::builtin_object_tree(dmasm::ByondVersion::new(515, 1643));
		let b1644 = dmasm::compiler::builtin_object_tree(dmasm::ByondVersion::new(515, 1644));
		let b516 = dmasm::compiler::builtin_object_tree(dmasm::ByondVersion::new(516, 1689));

		let ma: Vec<String> = ["/mutable_appearance", "/image", "/datum"].into_iter().map(str::to_owned).collect();
		let ma_sub: Vec<String> = ["/mutable_appearance/sub", "/mutable_appearance", "/image", "/datum"]
			.into_iter()
			.map(str::to_owned)
			.collect();

		assert_eq!(visible_ancestors(b1643, &ma, "Bump"), vec!["/mutable_appearance", "/datum"]);
		assert_eq!(visible_ancestors(b1643, &ma, "New"), vec!["/mutable_appearance"]);
		assert_eq!(visible_ancestors(b1643, &ma, "custom"), vec!["/mutable_appearance", "/image", "/datum"]);
		assert_eq!(visible_ancestors(b1643, &ma_sub, "Bump"), vec![
			"/mutable_appearance/sub",
			"/mutable_appearance",
			"/datum"
		]);
		assert_eq!(visible_ancestors(b1643, &ma_sub, "New"), vec![
			"/mutable_appearance/sub",
			"/mutable_appearance"
		]);

		for builtins in [b1644, b516] {
			assert_eq!(visible_ancestors(builtins, &ma, "Bump"), vec!["/mutable_appearance", "/image", "/datum"]);
			assert_eq!(visible_ancestors(builtins, &ma, "New"), vec!["/mutable_appearance", "/image", "/datum"]);
		}
	}
}

use std::{
	path::{Path, PathBuf},
	sync::{
		mpsc::{self, Receiver, TryRecvError},
		Arc
	}
};

use crate::cli::Result;

pub struct TypeInfo {
	pub path: String,
	pub parent: Option<String>,
	pub vars: Vec<(String, Option<String>, bool)>
}

#[derive(Default)]
pub struct Table {
	pub types: Vec<TypeInfo>,
	pub procs: Vec<String>
}

enum State {
	Missing(String),
	Loading(Receiver<std::result::Result<Table, String>>),
	Ready(Arc<Table>),
	Failed(String)
}

pub struct Symbols {
	dme: Option<PathBuf>,
	load: u32,
	state: State
}

impl Default for Symbols {
	fn default() -> Self {
		Self {
			dme: None,
			load: 0,
			state: State::Missing("no world is attached".to_owned())
		}
	}
}

impl Symbols {
	pub fn load(&mut self, dme: Option<PathBuf>, byond: Option<(u32, u32)>, defines: &[String], load: u32) {
		if dme == self.dme && load == self.load && !matches!(self.state, State::Missing(_)) {
			return;
		}
		self.dme = dme.clone();
		self.load = load;
		let Some(dme) = dme else {
			self.state = State::Missing("no .dme was found beside the world's .dmb; pass --dme to read the project's types and procs".to_owned());
			return;
		};
		let defines = defines.to_vec();
		let (sender, receiver) = mpsc::channel();
		let started = std::thread::Builder::new().name("repl symbols".to_owned()).spawn(move || {
			let _ = sender.send(parse(&dme, byond, &defines));
		});
		self.state = match started {
			Ok(_) => State::Loading(receiver),
			Err(e) => State::Failed(e.to_string())
		};
	}

	pub fn dme(&self) -> Option<&Path> {
		self.dme.as_deref()
	}

	fn table(&mut self) -> Option<Arc<Table>> {
		if let State::Loading(receiver) = &self.state {
			self.state = match receiver.try_recv() {
				Ok(Ok(table)) => State::Ready(Arc::new(table)),
				Ok(Err(why)) => State::Failed(why),
				Err(TryRecvError::Empty) => return None,
				Err(TryRecvError::Disconnected) => State::Failed("the source reader stopped".to_owned())
			};
		}
		match &self.state {
			State::Ready(table) => Some(table.clone()),
			_ => None
		}
	}

	pub fn why_missing(&mut self) -> String {
		let _ = self.table();
		match &self.state {
			State::Missing(why) => why.clone(),
			State::Loading(_) => "the project's symbols are still being read".to_owned(),
			State::Failed(why) => format!("the project could not be read: {}", why),
			State::Ready(_) => "the type is not in the project".to_owned()
		}
	}

	fn need(&mut self) -> Result<Arc<Table>> {
		match self.table() {
			Some(table) => Ok(table),
			None => Err(format!("Symbols are unavailable: {}.", self.why_missing()).into())
		}
	}

	pub fn functions(&mut self, pattern: &str) -> Result<Vec<String>> {
		let table = self.need()?;
		Ok(table.procs.iter().filter(|proc| matches(pattern, proc)).cloned().collect())
	}

	pub fn types(&mut self, pattern: &str) -> Result<Vec<String>> {
		let table = self.need()?;
		Ok(table
			.types
			.iter()
			.map(|t| &t.path)
			.filter(|path| matches(pattern, path))
			.cloned()
			.collect())
	}

	pub fn starting(&mut self, prefix: &str) -> Vec<String> {
		let Some(table) = self.table() else {
			return vec![];
		};
		let mut found: Vec<String> = table
			.types
			.iter()
			.map(|t| &t.path)
			.chain(table.procs.iter())
			.filter(|path| path.starts_with(prefix))
			.map(|path| {
				let rest = &path[prefix.len()..];
				match rest.find('/') {
					Some(at) if at > 0 => format!("{}{}/", prefix, &rest[..at]),
					_ => path.clone()
				}
			})
			.collect();
		found.sort();
		found.dedup();
		found.truncate(500);
		found
	}

	pub fn describe_type(&mut self, path: &str) -> Option<Vec<String>> {
		let table = self.table()?;
		let find = |path: &str| table.types.iter().find(|t| t.path == path);
		let found = find(path)?;
		let mut lines = vec![format!("type = {}", found.path)];
		let mut chain = vec![];
		let mut at = found.parent.clone();
		while let Some(parent) = at {
			chain.push(parent.clone());
			at = find(&parent).and_then(|t| t.parent.clone());
		}
		if !chain.is_empty() {
			lines.push(format!("  parents: {}", chain.join(" → ")));
		}
		let mut shown = std::collections::BTreeMap::new();
		let mut level = Some(found);
		let mut depth = 0;
		while let Some(ty) = level {
			for (name, value, declared) in &ty.vars {
				shown.entry(name.clone()).or_insert((value.clone(), *declared, ty.path.clone(), depth));
			}
			level = ty.parent.as_deref().and_then(find);
			depth += 1;
			if depth > 3 {
				break;
			}
		}
		if shown.is_empty() {
			lines.push("  (no vars declared or overridden in the project)".to_owned());
		} else {
			lines.push("  vars (declared or overridden here and up to 3 parents; `::` gives the default):".to_owned());
			for (name, (value, declared, owner, _)) in shown {
				let how = if declared { "var/" } else { "" };
				let from = if owner == found.path {
					String::new()
				} else {
					format!("  (from {})", owner)
				};
				lines.push(format!("    {}{} = {}{}", how, name, value.unwrap_or_else(|| "null".to_owned()), from));
			}
		}
		Some(lines)
	}
}

pub fn matches(pattern: &str, text: &str) -> bool {
	if !pattern.contains(['*', '?']) {
		return text.contains(pattern);
	}
	fn glob(p: &[u8], t: &[u8]) -> bool {
		match (p.first(), t.first()) {
			(None, None) => true,
			(Some(b'*'), _) => glob(&p[1..], t) || (!t.is_empty() && glob(p, &t[1..])),
			(Some(b'?'), Some(_)) => glob(&p[1..], &t[1..]),
			(Some(a), Some(b)) if a == b => glob(&p[1..], &t[1..]),
			_ => false
		}
	}
	glob(pattern.as_bytes(), text.as_bytes())
}

fn parse(dme: &Path, byond: Option<(u32, u32)>, defines: &[String]) -> std::result::Result<Table, String> {
	use dreammaker::{ast::ProcDeclKind, Context, Preprocessor};
	let ctx = Context::default();
	if let Some((major, build)) = byond {
		dmasm::ByondVersion::new(major, build).read_as(&ctx);
	}
	let mut pp = Preprocessor::new(&ctx, dme.to_owned()).map_err(|e| format!("could not read {}: {}", dme.display(), e))?;
	let mut prelude = String::from("#undef SPACEMAN_DMM\n");
	if let Some((version, build)) = byond {
		prelude += &format!(
			"#undef DM_VERSION\n#define DM_VERSION {}\n#undef DM_BUILD\n#define DM_BUILD {}\n",
			version, build
		);
	}
	for define in defines {
		let (name, value) = crate::code::parse_define(define);
		prelude += &format!("#define {} {}\n", name, value.as_deref().unwrap_or(""));
	}
	pp.push_file(PathBuf::from("<auxtools defines>"), std::io::Cursor::new(prelude.into_bytes()))
		.map_err(|e| e.to_string())?;
	let tree = dreammaker::Parser::new(&ctx, &mut pp).parse_object_tree();
	let root = dme.parent().map(Path::to_owned).unwrap_or_default();
	let mut texts: std::collections::HashMap<dreammaker::FileId, Option<Vec<String>>> = std::collections::HashMap::new();
	let mut default_of = |location: dreammaker::Location| -> Option<String> {
		let text = texts
			.entry(location.file)
			.or_insert_with(|| {
				let path = ctx.file_path(location.file).to_owned();
				std::fs::read_to_string(root.join(path))
					.ok()
					.map(|t| t.lines().map(str::to_owned).collect())
			})
			.as_ref()?;
		let line = text.get(location.line.checked_sub(1)? as usize)?;
		let (_, value) = line.split_once('=')?;
		let value = value.split("//").next().unwrap_or(value).trim();
		(!value.is_empty()).then(|| value.to_owned())
	};
	let mut table = Table::default();
	for ty in tree.iter_types() {
		let path = if ty.is_root() { String::new() } else { ty.path.clone() };
		let parent = ty.parent_type().filter(|p| !p.is_root()).map(|p| p.path.clone());
		let vars = if ty.is_root() {
			vec![]
		} else {
			ty.vars
				.iter()
				.filter(|(_, var)| var.value.location.file != dreammaker::FileId::BUILTINS)
				.map(|(name, var)| {
					let value = var.value.expression.as_ref().and_then(|_| default_of(var.value.location));
					(name.to_string(), value, var.declaration.is_some())
				})
				.collect()
		};
		for name in ty.procs.keys() {
			let kind = ty.get_proc_declaration(name).map_or(ProcDeclKind::Proc, |declaration| declaration.kind);
			let word = if kind == ProcDeclKind::Verb { "verb" } else { "proc" };
			table.procs.push(format!("{}/{}/{}", path, word, name));
		}
		if !ty.is_root() {
			table.types.push(TypeInfo { path, parent, vars });
		}
	}
	table.procs.sort();
	table.types.sort_by(|a, b| a.path.cmp(&b.path));
	Ok(table)
}

#[cfg(test)]
mod tests {
	use super::matches;

	#[test]
	fn a_pattern_is_a_glob_or_a_substring() {
		assert!(matches("/obj/machinery/*/proc/process", "/obj/machinery/power/apc/proc/process"));
		assert!(!matches("/obj/machinery/*/proc/process", "/obj/machinery/power/proc/process_atmos"));
		assert!(matches("breath", "/mob/living/proc/handle_breath"));
		assert!(matches("/mob/?iving*", "/mob/living/human"));
	}
}

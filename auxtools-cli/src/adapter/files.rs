use std::{
	collections::{HashMap, HashSet},
	fmt,
	path::{Component, Path, PathBuf},
	time::{Duration, Instant}
};

use auxtools_protocol::file_names;
use dmasm::debug_files;

const STALE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
	pub name: String,
	pub paths: Vec<PathBuf>
}

impl fmt::Display for Shared {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let paths: Vec<String> = self.paths.iter().map(|path| path.display().to_string()).collect();
		write!(
			f,
			"DreamMaker records {} as the file name for multiple files ({})",
			self.name,
			paths.join(", ")
		)
	}
}

struct Names {
	all: Vec<String>,
	by_name: HashMap<String, PathBuf>,
	by_path: HashMap<PathBuf, String>,
	shared: HashMap<String, Shared>,
	read: Instant
}

#[derive(Default)]
pub struct WorldFiles {
	dme: Option<PathBuf>,
	names: Option<Names>,
	reported: HashSet<String>,
	unreported: Vec<Shared>
}

impl WorldFiles {
	pub fn new(dme: Option<PathBuf>) -> Self {
		WorldFiles { dme, ..Default::default() }
	}

	pub fn dme(&self) -> Option<&Path> {
		self.dme.as_deref()
	}

	fn root(&self) -> Option<&Path> {
		self.dme.as_deref()?.parent()
	}

	fn read(&mut self) {
		let (Some(dme), Some(root)) = (&self.dme, self.root()) else { return };
		let mut all = vec![];
		let mut by_name = HashMap::new();
		let mut by_path = HashMap::new();
		let mut named: HashMap<String, Shared> = HashMap::new();
		for (name, path) in debug_files::names(dme, &|_| true) {
			let local = debug_files::normalize(&root.join(&path));
			let files = named.entry(file_names::normalized(&name)).or_insert_with(|| Shared {
				name: name.clone(),
				paths: vec![]
			});
			if !files.paths.iter().any(|seen| same_file(seen, &local)) {
				files.paths.push(local.clone());
			}
			all.push(name.clone());
			if Path::new(&name) != path {
				by_name.entry(name.clone()).or_insert(local);
			}
			by_path.entry(path).or_insert(name);
		}
		named.retain(|_, files| files.paths.len() > 1);
		let mut newly: Vec<&String> = named.keys().filter(|key| !self.reported.contains(*key)).collect();
		newly.sort();
		for key in newly {
			self.reported.insert(key.clone());
			self.unreported.push(named[key].clone());
		}
		self.names = Some(Names {
			all,
			by_name,
			by_path,
			shared: named,
			read: Instant::now()
		});
	}

	fn stale(&self) -> bool {
		self.names.as_ref().is_some_and(|names| names.read.elapsed() >= STALE)
	}

	fn shared(&self, name: &str) -> Option<&Shared> {
		self.names.as_ref()?.shared.get(&file_names::normalized(name))
	}

	fn shared_by_match(&self, name: &str) -> Option<&Shared> {
		let names = self.names.as_ref()?;
		let (Ok(candidates) | Err(file_names::Ambiguous(candidates))) = file_names::matching(name, names.all.iter().map(String::as_str));
		candidates.into_iter().find_map(|name| self.shared(name))
	}

	fn included(&self, name: &str) -> Option<Result<PathBuf, Shared>> {
		if let Some(shared) = self.shared(name) {
			return Some(Err(shared.clone()));
		}
		self.names.as_ref()?.by_name.get(name).cloned().map(Ok)
	}

	pub fn forget(&mut self) {
		self.names = None;
	}

	pub fn unreported(&mut self) -> Vec<Shared> {
		std::mem::take(&mut self.unreported)
	}

	pub fn path(&mut self, name: &str) -> Result<PathBuf, Shared> {
		let name = name.replace('\\', "/");
		let Some(root) = self.root().map(Path::to_owned) else {
			return Ok(PathBuf::from(name));
		};
		if is_absolute(&name) {
			let built = Path::new(&name);
			return Ok(match &self.dme {
				Some(dme) if !built.is_file() && name.rsplit('/').next() == dme.file_name().and_then(|file| file.to_str()) => dme.clone(),
				_ => built.to_owned()
			});
		}
		if self.names.is_none() {
			self.read();
		}
		let joined = debug_files::normalize(&root.join(&name));
		if self.included(&name).is_none() && !joined.is_file() && self.stale() {
			self.read();
		}
		self.included(&name).unwrap_or(Ok(joined))
	}

	pub fn name(&mut self, path: &str) -> Result<String, Shared> {
		let Some(root) = self.root().map(Path::to_owned) else {
			return Ok(path.to_owned());
		};
		if self.names.is_none() {
			self.read();
		}
		let name = self.named(&root, path);
		match self.shared_by_match(&name) {
			Some(shared) => Err(shared.clone()),
			None => Ok(name)
		}
	}

	fn named(&self, root: &Path, path: &str) -> String {
		let included = |relative: &Path| self.names.as_ref().and_then(|names| names.by_path.get(relative)).cloned();
		let given = Path::new(path);
		let relative = match given.strip_prefix(root) {
			_ if given.is_relative() => debug_files::normalize(given),
			Ok(inside) => debug_files::normalize(inside),
			Err(_) => match relative_to(root, given) {
				Some(outside) => outside,
				None => return path.to_owned()
			}
		};
		included(&relative).unwrap_or_else(|| relative.to_string_lossy().replace('\\', "/"))
	}
}

pub fn relative_to(root: &Path, path: &Path) -> Option<PathBuf> {
	let (root, path) = (debug_files::normalize(root), debug_files::normalize(path));
	if !root.is_absolute() || !path.is_absolute() {
		return None;
	}
	let shared = root.components().zip(path.components()).take_while(|(a, b)| a == b).count();
	if !root.components().take(shared).any(|part| matches!(part, Component::RootDir)) {
		return None;
	}
	let mut relative = PathBuf::new();
	for _ in root.components().skip(shared) {
		relative.push("..");
	}
	relative.extend(path.components().skip(shared));
	Some(relative)
}

fn same_file(one: &Path, other: &Path) -> bool {
	one == other || matches!((std::fs::canonicalize(one), std::fs::canonicalize(other)), (Ok(one), Ok(other)) if one == other)
}

fn is_absolute(name: &str) -> bool {
	let bytes = name.as_bytes();
	name.starts_with('/') || (bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/')
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_and_paths() {
		let dir = std::env::temp_dir().join(format!("auxtools-world-files-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let write = |path: &str, text: &str| {
			let path = dir.join(path);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(path, text).unwrap();
		};
		write("world.dme", "#include \"code\\map.dm\"\n#include \"_std\\__std.dme\"\n");
		write("code/map.dm", "");
		write("_std/__std.dme", "#include \"map.dm\"\n#include \"macros\\dir.dm\"\n");
		write("_std/map.dm", "");
		write("_std/macros/dir.dm", "");
		let mut files = WorldFiles::new(Some(dir.join("world.dme")));

		assert_eq!(files.path("code/map.dm").unwrap(), dir.join("code/map.dm"));
		assert_eq!(files.path("map.dm").unwrap(), dir.join("_std/map.dm"));
		assert_eq!(files.path("macros/dir.dm").unwrap(), dir.join("_std/macros/dir.dm"));
		assert_eq!(files.path("_std/__std.dme").unwrap(), dir.join("_std/__std.dme"));
		assert_eq!(files.path("code\\gone.dm").unwrap(), dir.join("code/gone.dm"));
		assert_eq!(files.path("code/sub/../map.dm").unwrap(), dir.join("code/map.dm"));
		assert_eq!(files.path("/build/somewhere/world.dme").unwrap(), dir.join("world.dme"));
		assert_eq!(files.path("C:\\build\\world.dme").unwrap(), dir.join("world.dme"));
		assert_eq!(files.path("/build/somewhere/other.dme").unwrap(), Path::new("/build/somewhere/other.dme"));

		let name = |files: &mut WorldFiles, path: &str| files.name(&dir.join(path).to_string_lossy()).unwrap();
		assert_eq!(name(&mut files, "code/map.dm"), "code/map.dm");
		assert_eq!(name(&mut files, "_std/map.dm"), "map.dm");
		assert_eq!(name(&mut files, "_std/macros/dir.dm"), "macros/dir.dm");
		assert_eq!(name(&mut files, "_std/__std.dme"), "_std/__std.dme");
		assert_eq!(
			files
				.name(&dir.with_file_name("elsewhere").join("code/map.dm").to_string_lossy())
				.unwrap(),
			"../elsewhere/code/map.dm"
		);

		assert_eq!(files.name(&dir.join("code/../code/map.dm").to_string_lossy()).unwrap(), "code/map.dm");

		let mut none = WorldFiles::default();
		assert_eq!(none.path("code\\map.dm").unwrap(), Path::new("code/map.dm"));
		assert_eq!(none.name("/elsewhere/code/map.dm").unwrap(), "/elsewhere/code/map.dm");
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn files_included_from_outside_the_project() {
		let dir = std::env::temp_dir().join(format!("auxtools-world-files-outside-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let write = |path: &str, text: &str| {
			let path = dir.join(path);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(path, text).unwrap();
		};
		write(
			"game/world.dme",
			"#include \"code\\map.dm\"\n#include \"..\\testing\\testing.dm\"\n#include \"sub\\sub.dme\"\n"
		);
		write("game/code/map.dm", "");
		write("testing/testing.dm", "");
		write("game/sub/sub.dme", "#include \"..\\..\\shared\\tools.dm\"\n");
		write("shared/tools.dm", "");
		write("shared/unlisted.dm", "");
		let mut files = WorldFiles::new(Some(dir.join("game/world.dme")));
		let at = |path: &str| dir.join(path).to_string_lossy().into_owned();

		assert_eq!(files.name(&at("testing/testing.dm")).unwrap(), "../testing/testing.dm");
		assert_eq!(files.name(&at("game/../testing/testing.dm")).unwrap(), "../testing/testing.dm");
		assert_eq!(files.name(&at("shared/tools.dm")).unwrap(), "../../shared/tools.dm");
		assert_eq!(files.name(&at("shared/unlisted.dm")).unwrap(), "../shared/unlisted.dm");
		assert_eq!(files.name(&at("game/code/map.dm")).unwrap(), "code/map.dm");

		assert_eq!(files.path("../testing/testing.dm").unwrap(), dir.join("testing/testing.dm"));
		assert_eq!(files.path("..\\testing\\testing.dm").unwrap(), dir.join("testing/testing.dm"));
		assert_eq!(files.path("../../shared/tools.dm").unwrap(), dir.join("shared/tools.dm"));
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn names_included_files_share() {
		let dir = std::env::temp_dir().join(format!("auxtools-world-files-shared-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let write = |path: &str, text: &str| {
			let path = dir.join(path);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(path, text).unwrap();
		};
		write(
			"world.dme",
			"#include \"map.dm\"\n#include \"code\\map.dm\"\n#include \"_std\\__std.dme\"\n#include \"code\\tool.dm\"\n#include \"b\\map.dm\"\n"
		);
		write("map.dm", "");
		write("b/map.dm", "");
		write("code/map.dm", "");
		write("code/tool.dm", "");
		write(
			"_std/__std.dme",
			"#include \"map.dm\"\n#include \"Code\\Map.dm\"\n#include \"macros\\dir.dm\"\n"
		);
		write("_std/map.dm", "");
		write("_std/Code/Map.dm", "");
		write("_std/macros/dir.dm", "");
		write("unlisted/map.dm", "");
		let mut files = WorldFiles::new(Some(dir.join("world.dme")));
		let at = |path: &str| dir.join(path).to_string_lossy().into_owned();
		let map = Shared {
			name: "map.dm".to_owned(),
			paths: vec![dir.join("map.dm"), dir.join("_std/map.dm")]
		};
		let code_map = Shared {
			name: "code/map.dm".to_owned(),
			paths: vec![dir.join("code/map.dm"), dir.join("_std/Code/Map.dm")]
		};

		assert_eq!(files.path("map.dm"), Err(map.clone()));
		assert_eq!(files.path("Code\\Map.dm"), Err(code_map.clone()));
		assert_eq!(files.name(&at("map.dm")), Err(map.clone()));
		assert_eq!(files.name(&at("_std/map.dm")), Err(map.clone()));
		assert_eq!(files.name(&at("_std/Code/Map.dm")), Err(code_map.clone()));
		assert_eq!(files.name(&at("code/map.dm")), Err(code_map.clone()));

		assert_eq!(files.path("code/tool.dm"), Ok(dir.join("code/tool.dm")));
		assert_eq!(files.path("macros/dir.dm"), Ok(dir.join("_std/macros/dir.dm")));
		assert_eq!(files.name(&at("_std/macros/dir.dm")), Ok("macros/dir.dm".to_owned()));
		assert_eq!(files.name(&at("unlisted/map.dm")), Err(map.clone()));
		assert_eq!(files.name(&at("a/b/map.dm")), Err(map.clone()));
		assert_eq!(files.name(&at("b/map.dm")), Ok("b/map.dm".to_owned()));
		assert_eq!(files.name("_std/map.dm"), Err(map.clone()));
		assert_eq!(files.name("unlisted\\map.dm"), Err(map.clone()));
		assert_eq!(files.name("_std/Code/Map.dm"), Err(code_map.clone()));
		assert_eq!(files.name("_std/macros/dir.dm"), Ok("macros/dir.dm".to_owned()));
		assert_eq!(files.name("macros/dir.dm"), Ok("macros/dir.dm".to_owned()));
		assert_eq!(files.name("code/tool.dm"), Ok("code/tool.dm".to_owned()));
		assert_eq!(files.name(&at("unlisted/tool.dm")), Ok("unlisted/tool.dm".to_owned()));

		assert_eq!(files.unreported(), [code_map, map.clone()]);
		assert_eq!(files.unreported(), []);
		files.read();
		assert_eq!(files.unreported(), []);

		std::fs::rename(dir.join("_std/map.dm"), dir.join("_std/std_map.dm")).unwrap();
		write(
			"_std/__std.dme",
			"#include \"std_map.dm\"\n#include \"Code\\Map.dm\"\n#include \"macros\\dir.dm\"\n"
		);
		assert_eq!(files.name(&at("map.dm")), Err(map.clone()));
		files.forget();
		assert_eq!(files.name(&at("map.dm")), Ok("map.dm".to_owned()));
		assert_eq!(files.path("map.dm"), Ok(dir.join("map.dm")));
		assert_eq!(files.unreported(), []);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[cfg(unix)]
	#[test]
	fn one_file_included_by_two_names_is_not_shared() {
		let dir = std::env::temp_dir().join(format!("auxtools-world-files-same-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(dir.join("code")).unwrap();
		std::fs::write(dir.join("world.dme"), "#include \"code\\map.dm\"\n#include \"lib\\lib.dme\"\n").unwrap();
		std::fs::write(dir.join("code/map.dm"), "").unwrap();
		std::os::unix::fs::symlink(dir.join("code"), dir.join("lib")).unwrap();
		std::fs::write(dir.join("code/lib.dme"), "#include \"code\\map.dm\"\n").unwrap();
		std::fs::create_dir_all(dir.join("code/code")).unwrap();
		std::os::unix::fs::symlink(dir.join("code/map.dm"), dir.join("code/code/map.dm")).unwrap();
		let mut files = WorldFiles::new(Some(dir.join("world.dme")));

		assert_eq!(files.name(&dir.join("code/map.dm").to_string_lossy()), Ok("code/map.dm".to_owned()));
		let real = |path: PathBuf| path.canonicalize().unwrap();
		assert_eq!(files.path("code/map.dm").map(real), Ok(real(dir.join("code/map.dm"))));
		assert_eq!(files.unreported(), []);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn relative_paths_between_absolute_ones() {
		let at = |path: &str| PathBuf::from(format!("{}{}", if cfg!(windows) { "C:\\" } else { "/" }, path));
		let relative = |root: &Path, path: &Path| relative_to(root, path);
		assert_eq!(relative(&at("a/game"), &at("a/testing/t.dm")), Some(PathBuf::from("../testing/t.dm")));
		assert_eq!(
			relative(&at("a/game"), &at("a/game/../testing/t.dm")),
			Some(PathBuf::from("../testing/t.dm"))
		);
		assert_eq!(relative(&at("a/game"), &at("a/game/code/t.dm")), Some(PathBuf::from("code/t.dm")));
		assert_eq!(relative(&at("a/b/game"), &at("c/t.dm")), Some(PathBuf::from("../../../c/t.dm")));
		assert_eq!(relative(&at("a/game"), Path::new("testing/t.dm")), None);
		assert_eq!(relative(Path::new("game"), &at("a/testing/t.dm")), None);
		#[cfg(windows)]
		assert_eq!(relative(Path::new("C:\\a\\game"), Path::new("D:\\a\\testing\\t.dm")), None);
	}
}

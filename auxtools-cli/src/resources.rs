use std::{
	collections::{BTreeMap, HashMap},
	path::{Path, PathBuf}
};

use auxtools_dm::dmb_tables::{self, byond_crc};

#[derive(Debug, Clone, Default)]
pub struct File {
	pub names: Vec<String>,
	pub ids: Vec<u32>,
	pub current: Vec<u32>,
	pub crc: u32,
	pub built: u32
}

#[derive(Debug, Default)]
pub struct Resources {
	pub files: BTreeMap<PathBuf, File>,
	pub dirs: Vec<String>
}

impl Resources {
	pub fn read(root: &Path, dmb: &Path, sources: &[PathBuf]) -> Result<Resources, String> {
		let dirs = file_dirs(root, sources);
		let rsc = dmb.with_extension("rsc");
		let dmb_data = std::fs::read(dmb).map_err(|e| format!("could not read {}: {}", dmb.display(), e))?;
		let rsc_data = match std::fs::read(&rsc) {
			Ok(data) => data,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Resources { dirs, ..Default::default() }),
			Err(e) => return Err(format!("could not read {}: {}", rsc.display(), e))
		};
		let names = rsc_names(&rsc_data);
		let crcs = dmb_tables::resource_crcs(&dmb_data).map_err(|e| format!("could not read resources from {}: {}", dmb.display(), e))?;
		let mut files: BTreeMap<PathBuf, File> = BTreeMap::new();
		for (crc, spellings) in &names {
			let ids: Vec<u32> = crcs.iter().enumerate().filter(|(_, c)| *c == crc).map(|(id, _)| id as u32).collect();
			if ids.is_empty() {
				continue;
			}
			for name in spellings {
				if [".dmf", ".dms"].iter().any(|extension| name.to_ascii_lowercase().ends_with(extension)) {
					continue;
				}
				let Some(path) = resolve(root, &dirs, name) else {
					continue;
				};
				let file = files.entry(path).or_insert_with(|| File {
					crc: *crc,
					built: *crc,
					..Default::default()
				});
				if !file.names.contains(name) {
					file.names.push(name.clone());
				}
				for id in &ids {
					if !file.ids.contains(id) {
						file.ids.push(*id);
						file.current.push(*id);
					}
				}
			}
		}
		Ok(Resources { files, dirs })
	}

	pub fn changed<'a>(&self, root: &Path, files: impl IntoIterator<Item = &'a PathBuf>) -> Vec<(PathBuf, u32)> {
		files
			.into_iter()
			.filter_map(|path| {
				let file = self.files.get(path)?;
				let crc = byond_crc(&std::fs::read(root.join(path)).ok()?);
				(crc != file.crc).then(|| (path.clone(), crc))
			})
			.collect()
	}

	pub fn edited_since_built(&self, root: &Path) -> Vec<(PathBuf, u32)> {
		self.files
			.iter()
			.filter_map(|(path, file)| {
				let crc = byond_crc(&std::fs::read(root.join(path)).ok()?);
				(crc != file.built).then(|| (path.clone(), crc))
			})
			.collect()
	}

	pub fn reloaded(&mut self, path: &Path, id: u32, crc: u32) {
		if let Some(file) = self.files.get_mut(path) {
			if !file.ids.contains(&id) {
				file.ids.push(id);
			}
			file.current = vec![id];
			file.crc = crc;
		}
	}

	pub fn replaced(&self, path: &Path) -> (Vec<u32>, Vec<PathBuf>) {
		let Some(file) = self.files.get(path) else {
			return (vec![], vec![]);
		};
		let mut sharing = vec![];
		let mut ids = vec![];
		for &id in &file.current {
			let others: Vec<&PathBuf> = self
				.files
				.iter()
				.filter(|(other, f)| *other != path && f.ids.contains(&id))
				.map(|(other, _)| other)
				.collect();
			if others.is_empty() {
				ids.push(id);
			}
			for other in others {
				if !sharing.contains(other) {
					sharing.push(other.clone());
				}
			}
		}
		(ids, sharing)
	}

	pub fn shown(&mut self, path: &Path, crc: u32) {
		if let Some(file) = self.files.get_mut(path) {
			file.crc = crc;
		}
	}

	pub fn restarted(&mut self, built: &Resources) {
		for (path, file) in &mut self.files {
			match built.files.get(path) {
				Some(original) => {
					file.ids = original.ids.clone();
					file.current = original.ids.clone();
				}
				None => {
					file.ids.clear();
					file.current.clear();
				}
			}
			file.crc = file.built;
		}
	}

	pub fn named(&mut self, root: &Path, name: &str) -> Option<PathBuf> {
		let path = resolve(root, &self.dirs, name)?;
		if let Some(file) = self.files.get_mut(&path) {
			if !file.names.iter().any(|had| had == name) {
				file.names.push(name.to_owned());
			}
			return None;
		}
		let crc = byond_crc(&std::fs::read(root.join(&path)).ok()?);
		self.files.insert(path.clone(), File {
			names: vec![name.to_owned()],
			crc,
			..Default::default()
		});
		Some(path)
	}
}

fn file_dirs(root: &Path, sources: &[PathBuf]) -> Vec<String> {
	let mut dirs = vec![];
	for source in sources {
		let Ok(text) = std::fs::read_to_string(root.join(source)) else {
			continue;
		};
		for line in text.lines() {
			let line = line.trim_start();
			let Some(rest) = line.strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("define")) else {
				continue;
			};
			let mut words = rest.split_whitespace();
			if words.next() != Some("FILE_DIR") {
				continue;
			}
			let dir = words.collect::<Vec<_>>().join(" ").trim_matches('"').replace('\\', "/");
			if !dir.is_empty() && !dirs.contains(&dir) {
				dirs.push(dir);
			}
		}
	}
	dirs
}

fn resolve(root: &Path, dirs: &[String], name: &str) -> Option<PathBuf> {
	let name = name.replace('\\', "/");
	std::iter::once(".")
		.chain(dirs.iter().map(String::as_str))
		.map(|dir| Path::new(dir).join(&name))
		.find_map(|candidate| existing(root, &candidate))
}

fn existing(root: &Path, path: &Path) -> Option<PathBuf> {
	use std::path::Component;
	let mut found = PathBuf::new();
	for part in path.components() {
		let part = match part {
			Component::Normal(part) => part,
			Component::CurDir => continue,
			kept => {
				found.push(kept);
				continue;
			}
		};
		let exact = found.join(part);
		if root.join(&exact).exists() {
			found = exact;
			continue;
		}
		let part = part.to_str()?;
		let mut names: Vec<String> = std::fs::read_dir(root.join(&found))
			.ok()?
			.filter_map(|entry| entry.ok()?.file_name().into_string().ok())
			.filter(|name| name.eq_ignore_ascii_case(part))
			.collect();
		names.sort();
		found.push(names.into_iter().next()?);
	}
	root.join(&found).is_file().then_some(found)
}

fn rsc_names(data: &[u8]) -> HashMap<u32, Vec<String>> {
	let mut names: HashMap<u32, Vec<String>> = HashMap::new();
	for entry in auxtools_dm::rsc::names(data) {
		names.entry(entry.crc).or_default().push(entry.name);
	}
	names
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rsc_records_in_use_name_their_crcs() {
		let record = |used: u8, crc: u32, name: &str| {
			let mut r = vec![used, 3];
			r.extend(crc.to_le_bytes());
			r.extend([0; 12]);
			r.extend(name.as_bytes());
			r.push(0);
			r.extend([1, 2, 3]);
			let mut out = ((r.len() - 1) as u32).to_le_bytes().to_vec();
			out.extend(r);
			out
		};
		let mut rsc = record(1, 7, "a.dmi");
		rsc.extend(record(0, 8, "old.dmi"));
		rsc.extend(record(1, 7, "icons/a.dmi"));
		let names = rsc_names(&rsc);
		assert_eq!(names.get(&7), Some(&vec!["a.dmi".to_owned(), "icons/a.dmi".to_owned()]));
		assert_eq!(names.get(&8), None);
	}

	#[test]
	fn a_file_dir_outside_the_project_directory_is_searched_there() {
		let top = std::env::temp_dir().join(format!("auxtools-resources-{}", std::process::id()));
		let project = top.join("project");
		std::fs::create_dir_all(project.join("shared")).unwrap();
		std::fs::create_dir_all(top.join("shared")).unwrap();
		std::fs::write(top.join("shared/a.dmi"), "outside").unwrap();
		std::fs::write(top.join("shared/b.dmi"), "outside").unwrap();
		std::fs::write(project.join("shared/b.dmi"), "inside").unwrap();
		let absolute = top.join("shared").to_string_lossy().replace('\\', "/");
		let found = (
			resolve(&project, &["../shared".to_owned()], "a.dmi"),
			resolve(&project, &["../shared".to_owned()], "b.dmi"),
			resolve(&project, std::slice::from_ref(&absolute), "a.dmi")
		);
		std::fs::remove_dir_all(&top).unwrap();
		assert_eq!(
			found,
			(
				Some(PathBuf::from("../shared/a.dmi")),
				Some(PathBuf::from("../shared/b.dmi")),
				Some(Path::new(&absolute).join("a.dmi"))
			)
		);
	}

	#[test]
	fn a_resource_another_file_shares_isnt_replaced() {
		let file = |ids: &[u32]| File {
			ids: ids.to_vec(),
			current: ids.to_vec(),
			..Default::default()
		};
		let mut resources = Resources::default();
		resources.files.insert("a.dmi".into(), file(&[3]));
		resources.files.insert("b.dmi".into(), file(&[3]));
		resources.files.insert("c.dmi".into(), file(&[4]));
		assert_eq!(resources.replaced(Path::new("a.dmi")), (vec![], vec![PathBuf::from("b.dmi")]));
		assert_eq!(resources.replaced(Path::new("c.dmi")), (vec![4], vec![]));

		resources.reloaded(Path::new("c.dmi"), 9, 0xC);
		assert_eq!(resources.replaced(Path::new("c.dmi")), (vec![9], vec![]));
		resources.reloaded(Path::new("c.dmi"), 3, 0xA);
		assert_eq!(
			resources.replaced(Path::new("c.dmi")),
			(vec![], vec![PathBuf::from("a.dmi"), PathBuf::from("b.dmi")])
		);
	}
}

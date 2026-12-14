#[derive(Debug, PartialEq, Eq)]
pub struct Ambiguous<'a>(pub Vec<&'a str>);

pub fn normalized(name: &str) -> String {
	name.replace('\\', "/").to_ascii_lowercase()
}

pub fn matching<'a>(wanted: &str, names: impl IntoIterator<Item = &'a str>) -> Result<Vec<&'a str>, Ambiguous<'a>> {
	let wanted = normalized(wanted);
	let names: Vec<(&str, String)> = names.into_iter().map(|name| (name, normalized(name))).collect();
	let same: Vec<&str> = names.iter().filter(|(_, name)| *name == wanted).map(|(name, _)| *name).collect();
	if !same.is_empty() {
		return Ok(same);
	}
	let ends_in = |longer: &str, shorter: &str| longer.strip_suffix(shorter).is_some_and(|rest| rest.ends_with('/'));
	let mut alike: Vec<&(&str, String)> = names
		.iter()
		.filter(|(_, name)| ends_in(name, &wanted) || ends_in(&wanted, name))
		.collect();
	alike.sort_by(|(_, a), (_, b)| a.cmp(b));
	let mut files = alike.clone();
	files.dedup_by(|(_, a), (_, b)| a == b);
	if files.len() > 1 {
		return Err(Ambiguous(files.into_iter().map(|(name, _)| *name).collect()));
	}
	Ok(alike.into_iter().map(|(name, _)| *name).collect())
}

#[cfg(test)]
mod tests {
	use super::*;

	const WORLD: [&str; 5] = ["code/map.dm", "_std/map.dm", "tool.dm", "sub/tool.dm", "/build/game/world.dme"];

	fn matched(wanted: &str) -> Result<Vec<&'static str>, Ambiguous<'static>> {
		matching(wanted, WORLD)
	}

	#[test]
	fn an_exact_name_wins_over_names_it_ends() {
		assert_eq!(matched("tool.dm"), Ok(vec!["tool.dm"]));
		assert_eq!(matched("Sub\\Tool.dm"), Ok(vec!["sub/tool.dm"]));
		assert_eq!(matching("map.dm", ["Map.dm", "map.dm", "code/map.dm"]), Ok(vec!["Map.dm", "map.dm"]));
	}

	#[test]
	fn one_name_that_ends_the_same_way_is_matched() {
		assert_eq!(matched("game/_std/map.dm"), Ok(vec!["_std/map.dm"]));
		assert_eq!(matched("world.dme"), Ok(vec!["/build/game/world.dme"]));
		assert_eq!(matched("/home/me/game/code/map.dm"), Ok(vec!["code/map.dm"]));
		assert_eq!(matched("../elsewhere/lib/tool.dm"), Ok(vec!["tool.dm"]));
		assert_eq!(
			matching("map.dm", ["code/map.dm", "Code\\Map.dm"]),
			Ok(vec!["code/map.dm", "Code\\Map.dm"])
		);
	}

	#[test]
	fn several_names_that_end_the_same_way_are_refused() {
		assert_eq!(matched("map.dm"), Err(Ambiguous(vec!["_std/map.dm", "code/map.dm"])));
		assert_eq!(matched("../elsewhere/sub/tool.dm"), Err(Ambiguous(vec!["sub/tool.dm", "tool.dm"])));
		assert_eq!(
			matching("map.dm", ["a/map.dm", "A/Map.dm", "b/map.dm"]),
			Err(Ambiguous(vec!["a/map.dm", "b/map.dm"]))
		);
	}

	#[test]
	fn names_that_only_share_letters_are_not_matched() {
		assert_eq!(matched("ap.dm"), Ok(vec![]));
		assert_eq!(matched("std/map.dm"), Ok(vec![]));
		assert_eq!(matched("xtool.dm"), Ok(vec![]));
		assert_eq!(matched("nowhere.dm"), Ok(vec![]));
	}
}

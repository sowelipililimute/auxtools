use serde_json::json;

use crate::{ok, paths, world::World};

fn script(world: &mut World) -> (String, Vec<String>, String) {
	let shown = world.eval_global("#script");
	let mut lines = shown.splitn(3, '\n');
	let text = lines
		.next()
		.and_then(|line| line.strip_prefix("text "))
		.unwrap_or_else(|| panic!("{}", shown));
	let files = lines
		.next()
		.and_then(|line| line.strip_prefix("files"))
		.unwrap_or_else(|| panic!("{}", shown));
	(
		text.to_owned(),
		files.split_whitespace().map(str::to_owned).collect(),
		lines.next().unwrap_or_default().to_owned()
	)
}

fn told(world: &mut World) {
	world.wait_output("Hot reload: client script updated.");
	let event = world.event("auxtoolsScript");
	assert_eq!(event["body"], json!({ "clients": 0, "hosted": false }), "{}", event);
}

pub fn run() {
	let copy = super::reloading::copy_of_the_world("scripts");
	let dir = super::reloading::long_name(copy.to_path_buf());
	std::fs::write(dir.join("x.dms"), "<style>x {}</style>\n").unwrap();
	std::fs::write(dir.join("a.css"), "<style>a {}</style>\n").unwrap();
	std::fs::write(dir.join("script.dm"), "/client/script = \"<style>first {}</style>\"\n").unwrap();
	let dme = dir.join("dap_test_host.dme");
	let source = std::fs::read_to_string(&dme).unwrap();
	std::fs::write(&dme, source + "#include \"x.dms\"\n#include \"script.dm\"\n").unwrap();
	paths::compile(&dme);

	let mut world = World::launch_in(dir.clone(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");
	let (text, files, full) = script(&mut world);
	assert_ne!(text, "none");
	assert_eq!(files.len(), 1, "{:?}", files);
	assert_eq!(full, "<style>x {}</style>\n\n<style>first {}</style>");
	ok("built client script");

	world.marks.edit("script.dm", "first", "second");
	told(&mut world);
	let (_, again, full) = script(&mut world);
	assert_eq!(again, files);
	assert_eq!(full, "<style>x {}</style>\n\n<style>second {}</style>");
	ok("client script text reload");

	world.marks.edit("script.dm", "\"<style>second {}</style>\"", "'a.css'");
	world.wait_output("client script not reloaded: client/script references resource file 'a.css'");
	assert_eq!(script(&mut world).2, full);
	let problems = world.problems_until("for the resource-file script", |problems| !problems.is_empty());
	assert!(
		problems.len() == 1 && problems[0]["until"] == "rebuild" && problems[0]["message"].as_str().is_some_and(|said| said.contains("'a.css'")),
		"{:?}",
		problems
	);
	ok("resource-file script requires rebuild");

	world.marks.edit("script.dm", "'a.css'", "null");
	told(&mut world);
	world.problems_until("cleared by a reloadable script", <[_]>::is_empty);
	let (text, back, full) = script(&mut world);
	assert_eq!((text.as_str(), &back), ("none", &files));
	assert_eq!(full, "<style>x {}</style>\n\n");
	ok("client script removal");

	world.marks.edit("script.dm", "null", "\"<style>third {}</style>\"");
	told(&mut world);
	assert_eq!(script(&mut world).2, "<style>x {}</style>\n\n<style>third {}</style>");
	ok("client script restoration");

	std::fs::write(dir.join("x.dms"), "<style>y {}</style>\n").unwrap();
	let problems = world.problems_until("for the edited .dms script", |problems| !problems.is_empty());
	assert!(
		problems.len() == 1 && problems[0]["until"] == "rebuild" && problems[0]["file"].as_str().is_some_and(|file| file.ends_with("x.dms")),
		"{:?}",
		problems
	);
	assert_eq!(script(&mut world).2, "<style>x {}</style>\n\n<style>third {}</style>");
	std::fs::write(dir.join("x.dms"), "<style>x {}</style>\n").unwrap();
	world.problems_until("cleared by putting the .dms script back", <[_]>::is_empty);
	ok("edited .dms script requires rebuild");

	world.drop_events("auxtoolsReload");
	world.run("reboot");
	world.wait_count("dap: world/New", 2);
	world.reloaded("client script");
	world.wait_output("Reconnected to the world");
	assert_eq!(script(&mut world).2, "<style>x {}</style>\n\n<style>third {}</style>");
	ok("client script reload after reboot");

	world.end();
}

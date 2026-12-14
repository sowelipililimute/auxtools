use std::path::Path;

use serde_json::json;

use crate::{ok, paths, world::World};

const SKIN: &str = "macro \"default\"\n\telem \"k_f\"\n\t\tname = \"F\"\n\t\tcommand = \"say \\\"f\\\"\"\n\nwindow \"mainwindow\"\n\telem \
                    \"mainwindow\"\n\t\ttype = MAIN\n\t\tsize = 640x480\n\t\tis-default = true\n\t\ttitle = \"first\"\n\telem \"label\"\n\t\ttype = \
                    LABEL\n\t\tpos = 0,0\n\t\tsize = 100x20\n\t\timage = 'built.png'\n";

fn skin(world: &mut World) -> (String, String) {
	let shown = world.eval_global("#skin");
	let (resource, text) = shown.split_once('\n').unwrap_or((&shown, ""));
	assert!(resource.starts_with("resource "), "{}", shown);
	(resource.to_owned(), text.to_owned())
}

fn text_of(dir: &Path, file: &str) -> String {
	std::fs::read_to_string(dir.join(file)).unwrap()
}

pub fn run() {
	let copy = super::reloading::copy_of_the_world("skins");
	let dir = super::reloading::long_name(copy.to_path_buf());
	std::fs::write(dir.join("skin.dmf"), SKIN).unwrap();
	std::fs::write(dir.join("built.png"), b"\x89PNG\r\n\x1a\n").unwrap();
	let dme = dir.join("dap_test_host.dme");
	let source = std::fs::read_to_string(&dme).unwrap();
	std::fs::write(&dme, source + "#include \"skin.dmf\"\n").unwrap();
	paths::compile(&dme);

	let mut world = World::launch_in(dir.clone(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");
	let (first, text) = skin(&mut world);
	assert_eq!(text, SKIN);
	ok("built skin");

	let port: u16 = world.eval_global("world.port").parse().unwrap();
	let _waker = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
	let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
	while world.eval_global("var/n = 0\nfor(var/client/C)\n\tn++\nn") != "1" {
		assert!(std::time::Instant::now() < deadline, "the world made no client for a connection");
		std::thread::sleep(std::time::Duration::from_millis(200));
	}

	world
		.marks
		.edit("skin.dmf", "title = \"first\"", "title = \"second\"\n\t\timage = 'new.png'");
	world.wait_output("Hot reload: skin skin.dmf updated.");
	let told = world.event("auxtoolsSkin");
	assert_eq!(told["body"], json!({ "file": "skin.dmf", "clients": 0, "hosted": false }), "{}", told);
	let (second, text) = skin(&mut world);
	assert_ne!(second, first);
	assert_eq!(text, text_of(&dir, "skin.dmf"));
	ok("skin reload");
	world.wait_output("'new.png' is not in the built skin and requires a rebuild.");
	let problems = world.problems_until("for the new skin image", |problems| !problems.is_empty());
	let line = text_of(&dir, "skin.dmf").lines().position(|line| line.contains("'new.png'")).unwrap() + 1;
	assert!(
		problems.len() == 1
			&& problems[0]["until"] == "rebuild"
			&& problems[0]["line"] == line
			&& problems[0]["file"].as_str().is_some_and(|file| file.ends_with("skin.dmf"))
			&& problems[0]["message"].as_str().is_some_and(|said| said.contains("'new.png'")),
		"{:?}",
		problems
	);
	ok("new skin image warnings");

	let reconnected = world.request("auxtoolsReconnect", json!({}));
	assert_eq!(reconnected, json!({ "reconnected": 0 }));
	ok("reconnect skips unlogged connections");

	world.drop_events("auxtoolsReload");
	world.run("reboot");
	world.wait_count("dap: world/New", 2);
	loop {
		let restored = world.event("auxtoolsReload");
		let body = &restored["body"];
		if body["summary"] == "skin skin.dmf" && body["state"] == "refused" && body["problems"].as_array().is_some_and(|problems| problems.len() == 1)
		{
			break;
		}
	}
	world.wait_output("Reconnected to the world");
	let (_, text) = skin(&mut world);
	assert_eq!(text, text_of(&dir, "skin.dmf"));
	assert!(
		!world.output.contains("reloaded skin.dmf") && !world.output.contains("doesn't have (skin.dmf)"),
		"the skin was reloaded as a resource file:\n{}",
		world.output
	);
	ok("skin reload after reboot");

	std::fs::write(dir.join("other.dmf"), SKIN.replace("first", "other")).unwrap();
	world.marks.edit(
		"dap_test_host.dme",
		"#include \"skin.dmf\"\n",
		"#include \"skin.dmf\"\n#include \"other.dmf\"\n"
	);
	world.wait_output("Hot reload: skin other.dmf updated.");
	let (_, text) = skin(&mut world);
	assert_eq!(text, text_of(&dir, "other.dmf"));
	ok("last included skin");

	world.end();
}

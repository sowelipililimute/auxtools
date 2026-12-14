use serde_json::json;

use crate::{ok, paths, world::World};

pub fn run() {
	before_the_world_runs();
	placing();
	locations();
	hitting();
	files_with_one_name();
}

fn before_the_world_runs() {
	let mut world = World::launch(json!({}));
	world.catch_runtimes(false);
	world.break_on(&["early_value", "tooled", "sub_tool", "world_new"]);
	world.request("configurationDone", json!({}));

	let tool = world.marks.file("sub/tool.dm");
	let (tooled, early_value, sub_tool) = (world.marks.line("tooled"), world.marks.line("early_value"), world.marks.line("sub_tool"));
	let path = |frame: &serde_json::Value| std::path::PathBuf::from(frame["source"]["path"].as_str().unwrap_or_default());
	let mut seen = vec![];
	for _ in 0..3 {
		let stop = world.stop();
		assert_eq!(stop.reason, "breakpoint");
		let thread = world.thread;
		let frames = world.frames(thread);
		match stop.proc.as_str() {
			"/early_value" => assert_eq!(stop.line, early_value),
			"/sub_tool" => {
				assert_eq!(stop.line, sub_tool);
				assert_eq!(
					(frames[1]["line"].as_u64(), path(&frames[1])),
					(Some(tooled), tool.clone()),
					"{}",
					frames[1]
				);
			}
			_ => assert_eq!((stop.line, path(&frames[0])), (tooled, tool.clone()), "{}", frames[0])
		}
		seen.push(stop.proc);
		world.resume();
	}
	seen.sort();
	seen.dedup();
	assert_eq!(seen.len(), 3, "{:?}", seen);
	ok("breakpoint in global initializer");
	ok("breakpoint in later initializer source");
	ok("initializer frame source location");
	world.stop_on("breakpoint", "/world/New", "world_new");
	ok("breakpoint in world/New");
	world.resume();
	world.end();
}

fn placing() {
	let mut world = World::start();
	let at = world.marks.clone();
	let stepping = at.file("stepping.dm");
	let (leaf_1, leaf_2) = (at.line("leaf_1"), at.line("leaf_2"));

	let set = world.set_breakpoints(&stepping, json!([leaf_2]));
	assert_eq!((&set[0]["verified"], &set[0]["line"]), (&json!(true), &json!(leaf_2)), "{}", set[0]);
	assert!(set[0]["id"].is_number(), "a breakpoint with no id: {}", set[0]);
	ok("executable line verification");

	let declaration = at.line_starting("stepping.dm", "/proc/leaf(x)");
	let set = world.set_breakpoints(&stepping, json!([declaration, declaration - 1, 1]));
	for breakpoint in &set {
		assert_eq!(
			(&breakpoint["verified"], &breakpoint["line"]),
			(&json!(true), &json!(leaf_1)),
			"{}",
			breakpoint
		);
	}
	ok("non-executable line remapping");

	let set = world.set_breakpoints(&stepping, json!([99_999]));
	assert_eq!(set[0]["verified"], false);
	assert_eq!(set[0]["message"], "no executable code at or after this line");
	let elsewhere = at.dir.join("not_in_the_world.dm");
	let set = world.set_breakpoints(&elsewhere, json!([3]));
	assert_eq!(set[0]["verified"], false);
	assert_eq!(set[0]["message"], "no executable code at or after this line");
	ok("invalid source breakpoint diagnostics");

	let outside = at.dir.parent().unwrap().join("elsewhere").join("sub").join("tool.dm");
	let set = world.set_breakpoints(&outside, json!([3]));
	assert_eq!(set[0]["verified"], false, "{}", set[0]);
	assert_eq!(
		set[0]["message"],
		"../elsewhere/sub/tool.dm matches multiple files in the world: sub/tool.dm, tool.dm"
	);
	world.set_breakpoints(&outside, json!([]));
	ok("ambiguous file name diagnostic");

	let first = world.set_breakpoints(&stepping, json!([leaf_1, leaf_2]));
	let second = world.set_breakpoints(&at.file("errors.dm"), json!([at.line("fail_null")]));
	let mut ids: Vec<u64> = first.iter().chain(&second).map(|b| b["id"].as_u64().unwrap()).collect();
	ids.sort_unstable();
	ids.dedup();
	assert_eq!(ids.len(), 3, "breakpoints share ids");
	ok("unique breakpoint IDs");

	let why = world.refused(
		"setBreakpoints",
		json!({ "source": { "name": "stepping.dm" }, "breakpoints": [{ "line": leaf_1 }] })
	);
	assert_eq!(why, "breakpoint source is missing a path");
	ok("missing source path diagnostic");
	world.set_breakpoints(&stepping, json!([]));
	world.set_breakpoints(&at.file("errors.dm"), json!([]));

	let tool = at.file("sub/tool.dm");
	let (var, first, second) = (at.line("declares_var"), at.line("declares_first"), at.line("declares_second"));
	let set = world.set_breakpoints(&tool, json!([var]));
	assert_eq!((&set[0]["verified"], &set[0]["line"]), (&json!(true), &json!(var)), "{}", set[0]);
	world.run("declares");
	world.stop_at("breakpoint", "/sub_declares", var);
	world.step_to("next", "/sub_declares", first);
	world.step_to("next", "/sub_declares", second);
	world.resume_through("declares");
	ok("uninitialized declaration breakpoint and stepping");

	let set = world.set_breakpoints(&tool, json!([var, first]));
	for (breakpoint, line) in set.iter().zip([var, first]) {
		assert_eq!(
			(&breakpoint["verified"], &breakpoint["line"]),
			(&json!(true), &json!(line)),
			"{}",
			breakpoint
		);
	}
	world.run("declares");
	world.stop_at("breakpoint", "/sub_declares", var);
	world.resume();
	world.stop_at("breakpoint", "/sub_declares", first);
	world.set_breakpoints(&tool, json!([]));
	world.resume_through("declares");
	ok("adjacent declaration breakpoint");
	world.end();
}

fn locations_in(world: &mut World, file: &std::path::Path, line: u64, end_line: Option<u64>) -> Vec<u64> {
	let mut arguments = json!({ "source": { "path": file }, "line": line });
	if let Some(end_line) = end_line {
		arguments["endLine"] = json!(end_line);
	}
	let answer = world.request("breakpointLocations", arguments);
	answer["breakpoints"]
		.as_array()
		.unwrap()
		.iter()
		.map(|location| {
			assert!(location.get("column").is_none(), "a location with a column: {}", location);
			location["line"].as_u64().unwrap()
		})
		.collect()
}

fn locations() {
	let mut world = World::start();
	let at = world.marks.clone();
	let stepping = at.file("stepping.dm");

	let lines = locations_in(&mut world, &stepping, 1, Some(at.line("sc_middle_2")));
	let marked: Vec<u64> = ["leaf_1", "leaf_2", "middle_1", "middle_2", "middle_3", "sc_middle_1", "sc_middle_2"]
		.iter()
		.map(|name| at.line(name))
		.collect();
	assert_eq!(lines, marked);
	ok("executable locations in a range");

	let leaf_2 = at.line("leaf_2");
	assert_eq!(locations_in(&mut world, &stepping, leaf_2, None), [leaf_2]);
	assert_eq!(locations_in(&mut world, &stepping, leaf_2, Some(leaf_2)), [leaf_2]);
	let declaration = at.line_starting("stepping.dm", "/proc/leaf(x)");
	assert_eq!(locations_in(&mut world, &stepping, declaration, None), Vec::<u64>::new());
	ok("single-line executable locations");

	let elsewhere = at.dir.join("not_in_the_world.dm");
	assert_eq!(locations_in(&mut world, &elsewhere, 1, Some(100)), Vec::<u64>::new());
	assert_eq!(locations_in(&mut world, &stepping, 99_999, Some(100_000)), Vec::<u64>::new());
	ok("missing source locations");
	world.end();
}

fn hitting() {
	let mut world = World::start();

	world.break_on(&["leaf_1", "middle_3"]);
	world.run("middle");
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.resume();
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.resume();
	world.stop_on("breakpoint", "/middle", "middle_3");
	world.resume_through("middle");
	ok("breakpoints set while running");

	world.break_on(&["middle_3"]);
	world.run("middle");
	world.stop_on("breakpoint", "/middle", "middle_3");
	ok("replacement removes omitted breakpoints");

	world.break_on(&["middle_3", "sc_middle_2"]);
	world.resume();
	world.stop_on("breakpoint", "/sc_middle", "sc_middle_2");
	world.resume_through("middle");
	ok("breakpoints set while paused");

	world.break_on(&[]);
	world.run_through("middle");
	ok("clearing all breakpoints");

	world.break_on(&["spawner_body"]);
	world.run("spawner");
	world.stop_on("breakpoint", "/spawner", "spawner_body");
	assert_eq!(world.local("count"), "0", "the spawned block has its own copy of the proc's locals");
	world.resume_through("spawner");
	ok("breakpoint in spawned code");

	world.break_on(&["shout"]);
	world.run("verb");
	world.stop_on("breakpoint", "/mob/player/shout", "shout");
	world.resume_through("verb");
	ok("breakpoint in a verb");

	world.break_on(&["sub_bump_1", "bump_1"]);
	world.run("parent");
	world.stop_on("breakpoint", "/datum/thing/sub/bump", "sub_bump_1");
	world.resume();
	world.stop_on("breakpoint", "/datum/thing/bump", "bump_1");
	world.resume_through("parent");
	ok("breakpoints across override calls");

	world.break_on(&["recurse_1"]);
	world.run("recurse");
	for depth in ["3", "2", "1", "0"] {
		world.stop_on("breakpoint", "/recurse", "recurse_1");
		assert_eq!(world.argument("depth"), depth);
		world.resume();
	}
	world.finish("recurse");
	ok("recursive breakpoint hits");
	world.end();
}

fn files_with_one_name() {
	let copy = super::reloading::copy_of_the_world("one_name");
	let dir = super::reloading::long_name(copy.to_path_buf());
	let (top, lib) = (dir.join("twin.dm"), dir.join("lib").join("twin.dm"));
	std::fs::write(&top, "/proc/sc_twin()\n\tworld.log << \"dap: twin [twin_value()]\" // @twin_top\n").unwrap();
	std::fs::write(&lib, "/proc/twin_value()\n\treturn 3 // @twin_lib\n").unwrap();
	for dme in [dir.join("dap_test_host.dme"), dir.join("lib").join("lib.dme")] {
		let source = std::fs::read_to_string(&dme).unwrap();
		std::fs::write(&dme, source + "#include \"twin.dm\"\n").unwrap();
	}
	paths::compile(&dir.join("dap_test_host.dme"));

	let mut world = World::launch_in(dir.clone(), json!({}));
	world.catch_runtimes(false);
	world.configure();
	let shared = format!(
		"DreamMaker records twin.dm as the file name for multiple files ({}, {})",
		lib.display(),
		top.display()
	);
	let mut refused = vec![];
	for (file, marker) in [(&top, "twin_top"), (&lib, "twin_lib")] {
		let line = world.marks.line(marker);
		let set = world.set_breakpoints(file, json!([line]));
		assert_eq!((&set[0]["verified"], &set[0]["message"]), (&json!(false), &json!(shared)), "{}", set[0]);
		refused.push(set[0]["id"].clone());
	}
	let unlisted = dir.join("other").join("twin.dm");
	let set = world.set_breakpoints(&unlisted, json!([2]));
	assert_eq!((&set[0]["verified"], &set[0]["message"]), (&json!(false), &json!(shared)), "{}", set[0]);
	world.set_breakpoints(&unlisted, json!([]));
	ok("breakpoints refused in files with one name");

	assert_eq!(locations_in(&mut world, &top, 1, Some(10)), Vec::<u64>::new());
	let sources = world.request("loadedSources", json!({}))["sources"].clone();
	for file in [&top, &lib] {
		assert!(
			sources.as_array().unwrap().iter().any(|source| source["path"] == json!(file)),
			"{} is not a loaded source: {}",
			file.display(),
			sources
		);
	}
	ok("locations and loaded sources of files with one name");
	let told = format!(
		"{}. Breakpoints and source locations are unavailable for these files. Rename one of the files or change how it is included to resolve this.",
		shared
	);
	assert_eq!(world.output.matches(&told).count(), 1, "{}", world.output);
	ok("files with one name reported once");

	world.function_breakpoints(&["/proc/twin_value"]);
	world.run("twin");
	world.stop_on("breakpoint", "/twin_value", "twin_lib");
	let thread = world.thread;
	let frames = world.frames(thread);
	for frame in &frames[..2] {
		assert_eq!(
			(&frame["source"]["name"], &frame["source"]["path"]),
			(&json!("twin.dm"), &json!(null)),
			"{}",
			frame
		);
	}
	world.function_breakpoints(&[]);
	world.resume_through("twin");
	ok("frames in files with one name show no source file");

	world.set_breakpoints(&lib, json!([]));
	std::fs::rename(&lib, dir.join("lib").join("twin_lib.dm")).unwrap();
	let lib_dme = dir.join("lib").join("lib.dme");
	let source = std::fs::read_to_string(&lib_dme).unwrap();
	std::fs::write(&lib_dme, source.replace("#include \"twin.dm\"\n", "#include \"twin_lib.dm\"\n")).unwrap();
	paths::compile(&dir.join("dap_test_host.dme"));
	world.drop_events("breakpoint");
	world.run("reboot");
	world.wait_count("dap: world/New", 2);
	world.wait_count("Reconnected to the world", 1);
	let told = loop {
		let event = world.event("breakpoint")["body"]["breakpoint"].clone();
		if event["id"] == refused[0] {
			break event;
		}
	};
	let line = world.marks.line("twin_top");
	assert_eq!((&told["verified"], &told["line"]), (&json!(true), &json!(line)), "{}", told);
	world.run("twin");
	world.stop_on("breakpoint", "/sc_twin", "twin_top");
	assert_eq!(world.top_frame()["source"]["path"], json!(top));
	world.set_breakpoints(&top, json!([]));
	world.resume_through("twin");
	ok("files with one name map again after a rebuild and reboot");
	world.end();
}

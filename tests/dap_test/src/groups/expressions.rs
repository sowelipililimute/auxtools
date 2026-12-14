use serde_json::{json, Value};
use test_support::dap::{named, value_of};

use crate::{ok, world::World};

fn offered(world: &mut World, text: &str, frame: Option<&serde_json::Value>) -> Vec<(String, String)> {
	let targets = world.request(
		"completions",
		json!({ "frameId": frame, "text": text, "column": text.encode_utf16().count() + 1 })
	);
	targets["targets"]
		.as_array()
		.unwrap()
		.iter()
		.map(|t| (t["label"].as_str().unwrap().to_owned(), t["type"].as_str().unwrap().to_owned()))
		.collect()
}

fn completions(world: &mut World) {
	let frame = world.frame_id();
	let names = |world: &mut World, text: &str| -> Vec<String> { offered(world, text, Some(&frame)).into_iter().map(|(name, _)| name).collect() };
	let pair = |name: &str, kind: &str| (name.to_owned(), kind.to_owned());

	assert_eq!(offered(world, "by", Some(&frame)), [pair("by", "variable")]);
	assert_eq!(names(world, "loc"), ["local_list"]);
	let all = offered(world, "", Some(&frame));
	for expected in [
		pair("by", "variable"),
		pair("local_list", "variable"),
		pair("src", "variable"),
		pair("usr", "variable"),
		pair("args", "variable"),
		pair("n", "variable"),
		pair("items", "variable"),
		pair("bump", "function"),
		pair("inside", "function"),
		pair("global_number", "variable"),
		pair("leaf", "function"),
		pair("middle", "function"),
		pair("world", "variable")
	] {
		assert!(
			offered(world, &expected.0, Some(&frame)).contains(&expected),
			"{:?} isn't offered",
			expected
		);
	}
	assert!(!all.iter().any(|(name, _)| name.contains("auxtools") || name.contains('(')), "{:?}", all);
	ok("frame-scope completion");

	let members = offered(world, "src.", Some(&frame));
	for expected in [
		pair("n", "property"),
		pair("name", "property"),
		pair("other", "property"),
		pair("shared", "property"),
		pair("type", "property"),
		pair("bump", "method"),
		pair("inside", "method")
	] {
		assert!(members.contains(&expected), "{:?} isn't offered", expected);
	}
	assert!(
		!members.iter().any(|(name, _)| name == "by" || name == "leaf" || name == "hp"),
		"{:?}",
		members
	);
	assert_eq!(names(world, "src.o"), ["other"]);
	assert_eq!(names(world, "x + src.BU"), ["bump"]);
	assert_eq!(names(world, "world.max"), ["maxx", "maxy", "maxz"]);
	ok("case-insensitive member completion");

	let mob = names(world, "new /mob/player(null).");
	assert_eq!(mob, Vec::<String>::new(), "completion must not evaluate a call");
	assert_eq!(names(world, "src.other."), Vec::<String>::new());
	assert_eq!(names(world, "nowhere_at_all."), Vec::<String>::new());
	assert_eq!(names(world, "\"some te"), Vec::<String>::new());
	assert_eq!(names(world, "local_list[1]."), Vec::<String>::new());
	for _ in 0..3 {
		names(world, "local_list[n++].");
	}
	assert_eq!(world.eval("n"), "1");
	for _ in 0..3 {
		for text in [
			"counted[1].re",
			"counted_in[counted + 0].re",
			"counted_in[counted[1]].re",
			"counted_in[counted_keys[counted + 0]].re"
		] {
			assert_eq!(names(world, text), Vec::<String>::new(), "{}", text);
		}
	}
	assert_eq!(world.eval("counted.reads"), "0");
	assert_eq!(names(world, "counted_in[1].re"), ["reads"]);
	assert_eq!(names(world, "counted_in[counted_keys[1]].re"), ["reads"]);
	assert_eq!(names(world, "counted_in[counted_keys[src.n]].re"), ["reads"]);
	for text in [
		"registry[/datum/counted].re",
		"counted_in?[1].re",
		"slots[\"slot (left)\"].re",
		"::registry[/datum/counted].re"
	] {
		assert_eq!(names(world, text), ["reads"], "{}", text);
	}
	assert_eq!(offered(world, "::regi", Some(&frame)), [pair("registry", "variable")]);
	assert_eq!(offered(world, "::bum", Some(&frame)), [pair("bump", "function")]);
	assert_eq!(names(world, "::amou"), ["amount"]);
	ok("completion rejects unsafe or invalid receivers");

	let targets = world.request("completions", json!({ "frameId": frame, "text": "leaf(by) + n", "column": 8 }));
	assert_eq!(targets["targets"][0]["label"], "by");
	assert_eq!(
		(&targets["targets"][0]["start"], &targets["targets"][0]["length"]),
		(&json!(6), &json!(2))
	);
	let prefix = "\"\u{1F600}\" + src.";
	let token = "na";
	let text = format!("{}{}", prefix, token);
	let start = prefix.encode_utf16().count() + 1;
	let column = text.encode_utf16().count() + 1;
	let length = token.encode_utf16().count();
	let targets = world.request("completions", json!({ "frameId": frame, "text": text, "column": column }));
	assert_eq!(targets["targets"][0]["label"], "name");
	assert_eq!(
		(&targets["targets"][0]["start"], &targets["targets"][0]["length"]),
		(&json!(start), &json!(length))
	);
	for text in ["src.na\nloc", "src.na\r\nloc"] {
		let targets = world.request("completions", json!({ "frameId": frame, "text": text, "line": 2, "column": 4 }));
		assert_eq!(targets["targets"][0]["label"], "local_list", "{:?}", text);
		assert_eq!(
			(&targets["targets"][0]["start"], &targets["targets"][0]["length"]),
			(&json!(1), &json!(3))
		);
	}
	let targets = world.request("completions", json!({ "frameId": frame, "text": "loc\nsrc.na", "line": 2, "column": 7 }));
	assert_eq!(targets["targets"][0]["label"], "name");
	assert_eq!(
		(&targets["targets"][0]["start"], &targets["targets"][0]["length"]),
		(&json!(5), &json!(2))
	);
	ok("completion replacement range");

	assert_eq!(offered(world, "#d", Some(&frame)), [
		pair("dis", "keyword"),
		pair("disassemble", "keyword")
	]);
	assert_eq!(offered(world, "#", Some(&frame)).len(), 3);
	assert_eq!(offered(world, "#s", Some(&frame)), Vec::<(String, String)>::new());
	ok("command completion");

	let global = offered(world, "glo", None);
	assert_eq!(global, [
		pair("global", "variable"),
		pair("global_list", "variable"),
		pair("global_number", "variable")
	]);
	assert_eq!(offered(world, "by", None), Vec::<(String, String)>::new());
	ok("global-scope completion");
}

fn bodies(world: &mut World) {
	let gives = |world: &mut World, cases: &[(&str, &str)]| {
		for (body, expected) in cases {
			assert_eq!(world.eval(body), *expected, "{}", body);
		}
	};
	gives(world, &[
		("var/n = 0; for(var/i in 1 to 3) n += i; n", "6"),
		("var/total = 0\nfor(var/x in local_list)\n\ttotal += x\ntotal", "61"),
		("return by * 2", "8"),
		("if(by > 3)\n\treturn \"big\"\nreturn \"small\"", "\"big\""),
		("var/list/L = list()\nfor(var/i in 1 to by)\n\tL += i\nL.Join(\",\")", "\"1,2,3,4\""),
		("var/i = 0\nwhile(i < 10)\n\ti++\n\tif(i == 5) break\ni", "5"),
		("\t\tvar/x = by\n\t\tx * 3", "12")
	]);
	ok("proc-body evaluation");

	gives(world, &[
		("var/x = n + by + global_number\nx", "10"),
		("var/r = leaf(1)\nr", "4"),
		("var/got = bump(1)\nn = 1\ngot", "4"),
		("var/list/got = local_list\ngot.len", "3")
	]);
	ok("body name resolution");

	gives(world, &[("by = 9\nlocal_list[1] = 12\nvar/unused = 0", "null")]);
	assert_eq!(world.argument("by"), "9");
	assert_eq!(world.eval("local_list[1]"), "12");
	gives(world, &[("by = 4; local_list[1] = 11; by", "4"), ("var/q = 3", "null")]);
	assert_eq!(world.argument("by"), "4");
	let frame = world.frame_id();
	let why = world.refused("evaluate", json!({ "expression": "q", "frameId": frame, "context": "repl" }));
	assert_eq!(why, "undefined variable: q");
	ok("body writes frame variables");

	let frame = world.frame_id();
	let fails = |world: &mut World, cases: &[(&str, &str)]| {
		for (body, expected) in cases {
			for context in ["repl", "watch"] {
				let why = world.refused("evaluate", json!({ "expression": body, "frameId": frame, "context": context }));
				assert!(why.starts_with(expected), "unexpected result for {} in {}: {:?}", body, context, why);
			}
		}
	};
	fails(world, &[
		("var/x = 1\nx = nowhere", "line 2: undefined variable: nowhere"),
		("var/x = 1\nx +", "parse error: 2:"),
		("var/x = 0\nreturn by / x", "runtime error: Division by zero"),
		("var/x = 1\nreturn src.other.name", "runtime error: Cannot read null.name"),
		("var/x = by\nsleep(1)\nreturn x", "evaluation aborted: the code slept")
	]);
	assert_eq!(world.eval("by"), "4");
	assert_eq!(world.frames(0).len(), 3);
	ok("body compile, runtime and sleep errors");

	let result = world.evaluate_in(&frame, "var/datum/thing/t = src\nt", "watch");
	assert_eq!(result["result"], "S");
	let inside = world.variables(&result["variablesReference"].clone());
	let n = inside.iter().find(|v| v["name"] == "n").unwrap();
	assert_eq!((&n["value"], &n["evaluateName"]), (&json!("1"), &Value::Null), "{}", n);
	for body in ["again:\ngoto again", "var/x = n\nx", "return n"] {
		let why = world.refused("evaluate", json!({ "expression": body, "frameId": frame, "context": "hover" }));
		assert_eq!(why, "hover requires a single expression", "{}", body);
	}
	ok("body watch results and hover rejection");

	assert_eq!(world.eval_global("var/t = 0\nfor(var/i in 1 to 4) t += i\nt"), "10");
	assert_eq!(
		world.eval_global("global_number = 7\nvar/was = global_number\nglobal_number = 5\nwas"),
		"7"
	);
	let why = world.refused("evaluate", json!({ "expression": "var/x = by\nx", "context": "repl" }));
	assert_eq!(why, "line 1: undefined variable: by");
	ok("body evaluation without a frame");
}

fn smaller_things(world: &mut World) {
	let gives = |world: &mut World, cases: &[(&str, &str)]| {
		for (expression, expected) in cases {
			assert_eq!(world.eval(expression), *expected, "{}", expression);
		}
	};
	gives(world, &[
		("*(&by)", "4"),
		("*(&by) = 6", "6"),
		("by", "6"),
		("var/p = &by\n*p = 4\n*(&by)", "4")
	]);
	assert_eq!(world.argument("by"), "4");
	ok("pointer reads and writes");

	gives(world, &[
		("/datum/thing::name", "\"thing\""),
		("/datum/thing::n + 1", "2"),
		("/datum/thing/sub::name", "\"thing\""),
		("initial(/datum/thing::n)", "1"),
		("src::name", "\"thing\""),
		("initial(src::n)", "1"),
		("/datum/thing::shared", "9"),
		("initial(/datum/thing::shared)", "9"),
		("var/x = /datum/thing::n\nreturn x + initial(src::n)", "2")
	]);
	ok("type defaults in expressions and bodies");
}

pub fn run() {
	let mut world = World::start();
	world.run_to("inside", "/datum/thing/inside", "inside_stop");
	let gives = |world: &mut World, cases: &[(&str, &str)]| {
		for (expression, expected) in cases {
			assert_eq!(world.eval(expression), *expected, "{}", expression);
		}
	};

	gives(&mut world, &[
		("1 + 2 * 3", "7"),
		("7 % 4", "3"),
		("2 ** 10", "1024"),
		("\"a\" + \"b\"", "\"ab\""),
		("1 && 0", "0"),
		("!0", "1"),
		("by > 3 ? \"big\" : \"small\"", "\"big\""),
		("5 & 3", "1")
	]);
	ok("arithmetic and logical evaluation");

	gives(&mut world, &[
		("by", "4"),
		("by * 2", "8"),
		("local_list[2]", "20"),
		("length(local_list)", "3"),
		("src", "S"),
		("usr", "null")
	]);
	ok("frame variable evaluation");

	let line = world.marks.line("inside_stop");
	gives(&mut world, &[
		("__LINE__", &line.to_string()),
		("__FILE__", "\"values.dm\""),
		("\"[__FILE__]:[__LINE__]\"", &format!("\"values.dm:{}\"", line))
	]);
	ok("__FILE__ and __LINE__ from the paused frame");

	gives(&mut world, &[
		("src.n", "1"),
		("src.name", "\"S\""),
		("src.items[1]", "\"x\""),
		("src.other", "null"),
		("src.type", "/datum/thing/sub"),
		("src.vars[\"n\"]", "1"),
		("initial(src.n)", "1")
	]);
	ok("object, list and initial-value access");

	gives(&mut world, &[
		("global_number", "5"),
		("global.global_number", "5"),
		("global_list[2]", "\"two\""),
		("src.shared", "9"),
		("src.K", "4"),
		("world.maxx", "3")
	]);
	ok("global, static and const evaluation");

	gives(&mut world, &[
		("TILE_BOUND | COLORSPACE_HSV", "257"),
		("length(REGEX_QUOTE(\"a.b\"))", "4")
	]);
	ok("stddef.dm macro evaluation");

	gives(&mut world, &[
		("leaf(4)", "10"),
		("middle(1)", "14"),
		("recurse(3)", "5"),
		("text2num(\"12\") + 1", "13"),
		("istype(src, /datum/thing)", "1"),
		("locate(1, 1, 1)", "turf"),
		("\"[src.name]-[by]\"", "\"S-4\"")
	]);
	ok("proc calls and string interpolation");

	gives(&mut world, &[
		("n", "1"),
		("name", "\"S\""),
		("items[1]", "\"x\""),
		("length(items)", "2"),
		("other", "null"),
		("type", "/datum/thing/sub"),
		("vars[\"n\"]", "1"),
		("n + by", "5"),
		("\"[name] has [n]\"", "\"S has 1\"")
	]);
	gives(&mut world, &[
		("n = 50", "50"),
		("src.n", "50"),
		("n++", "50"),
		("n", "51"),
		("n -= 50", "1")
	]);
	ok("bare src variable reads and writes");

	gives(&mut world, &[
		("ticks > 0", "1"),
		("early_global", "5"),
		("global_number = 6", "6"),
		("global.global_number", "6"),
		("global_number -= 1", "5"),
		("shared", "9"),
		("K", "4")
	]);
	ok("bare global reads and writes");

	gives(&mut world, &[
		("bump(1)", "4"),
		("n", "3"),
		("n = 1", "1"),
		("inside(0)", "/list {len = 3}")
	]);
	ok("bare src proc calls");

	gives(&mut world, &[("args[1]", "4"), ("length(args)", "1"), ("args", "/list {len = 1}")]);
	ok("args resolves to selected frame");

	gives(&mut world, &[("src.bump(1)", "4"), ("src.n", "3"), ("src.n = 1", "1")]);
	ok("object proc side effects");

	gives(&mut world, &[
		("new /datum/thing(\"E\")", "E"),
		("list(1, 2, 3)", "/list {len = 3}"),
		("/datum/thing", "/datum/thing"),
		("src?.other?.n", "null"),
		("isnull(src.other)", "1"),
		("null", "null")
	]);
	ok("constructors, paths and safe access");

	gives(&mut world, &[("by = 9", "9"), ("by", "9")]);
	assert_eq!(world.argument("by"), "9");
	gives(&mut world, &[("by++", "9"), ("by", "10"), ("by -= 6", "4")]);
	assert_eq!(world.argument("by"), "4");
	ok("argument assignment and compound operations");

	gives(&mut world, &[("local_list[1] = 11", "11"), ("local_list[1]", "11")]);
	let list = world.variable("Locals", "local_list");
	assert_eq!(world.children(&list)[0].1, "11");
	gives(&mut world, &[("src.n = 50", "50"), ("src.n", "50"), ("src.n = 1", "1")]);
	gives(&mut world, &[
		("global_number = 6", "6"),
		("global_number", "6"),
		("global_number = 5", "5")
	]);
	ok("list, object and global assignment");

	let frame = world.frame_id();
	for context in ["repl", "watch", "hover"] {
		let watched = world.evaluate_in(&frame, "src", context);
		assert_eq!(watched["result"], "S");
		let inside = named(&world.variables(&watched["variablesReference"].clone()));
		assert_eq!(value_of(&inside, "n"), "1", "{}", context);
		let watched = world.evaluate_in(&frame, "local_list", context);
		assert_eq!(world.variables(&watched["variablesReference"].clone()).len(), 3);
		let watched = world.evaluate_in(&frame, "by", context);
		assert_eq!((&watched["result"], &watched["variablesReference"]), (&json!("4"), &json!(0)));
	}
	ok("expandable evaluation results");

	let result = world.evaluate_in(&frame, "src", "watch");
	assert_eq!(result["type"], "/datum/thing/sub");
	let inside = world.variables(&result["variablesReference"].clone());
	let n = inside.iter().find(|v| v["name"] == "n").unwrap();
	assert_eq!(n["evaluateName"], "(src).n");
	assert_eq!(world.evaluate_in(&frame, "(src).n + 1", "watch")["result"], "2");
	let result = world.evaluate_in(&frame, "local_list", "watch");
	assert_eq!((&result["type"], &result["indexedVariables"]), (&json!("/list"), &json!(3)));
	assert_eq!(world.evaluate_in(&frame, "by", "watch")["type"], "num");
	assert_eq!(world.evaluate_in(&frame, "name", "watch")["type"], "text");
	ok("result type and access expressions");

	for (expression, shown) in [
		("n", "1"),
		("src.items[2]", "\"y\""),
		("\"(a = b)\"", "\"(a = b)\""),
		("counted_in[counted_keys[1]]", "/datum/counted"),
		("global.counted_in[1].reads", "0"),
		("registry[/datum/counted]", "/datum/counted"),
		("amount", "1"),
		("::amount", "3")
	] {
		assert_eq!(world.evaluate_in(&frame, expression, "hover")["result"], shown, "{}", expression);
	}
	for _ in 0..3 {
		for expression in [
			"bump(1)",
			"src.bump(1)",
			"n = 5",
			"n += 1",
			"n++",
			"leaf(n)",
			"\"[bump(1)]\"",
			"by == 4 && n <= 1",
			"counted[1]",
			"counted + 1",
			"counted_in[counted[1]]",
			"new /datum/thing"
		] {
			let why = world.refused("evaluate", json!({ "expression": expression, "frameId": frame, "context": "hover" }));
			assert_eq!(why, "expression may run code, so it must be evaluated explicitly", "{}", expression);
		}
	}
	assert_eq!(world.eval("n"), "1");
	assert_eq!(world.eval("counted.reads"), "0");
	ok("hover rejects side effects");

	completions(&mut world);

	let caller = world.frames(0)[1]["id"].clone();
	assert_eq!(world.evaluate_in(&caller, "in_caller", "watch")["result"], "77");
	assert_eq!(world.evaluate_in(&caller, "in_caller = 78", "repl")["result"], "78");
	assert_eq!(world.evaluate_in(&caller, "s.name", "watch")["result"], "\"S\"");
	let why = world.refused("evaluate", json!({ "expression": "n", "frameId": caller, "context": "watch" }));
	assert_eq!(why, "undefined variable: n");
	ok("caller-frame name resolution");

	assert_eq!(world.eval_global("global_number"), "5");
	assert_eq!(world.eval_global("leaf(1)"), "4");
	let why = world.refused("evaluate", json!({ "expression": "by", "context": "repl" }));
	assert_eq!(why, "undefined variable: by");
	ok("global evaluation while paused");

	let made = crate::world::host_file("eval_made.txt");
	let _ = std::fs::remove_file(&made);
	let missing = json!({ "expression": "'eval_made.txt'", "context": "repl" });
	assert!(!world.refused("evaluate", missing.clone()).is_empty());
	std::fs::write(&made, "made after the evaluation\n").unwrap();
	let found = world.request("evaluate", missing);
	std::fs::remove_file(&made).unwrap();
	assert_eq!(found["result"], "eval_made.txt");
	ok("an evaluation finds a resource made after it failed");

	world.break_on(&["leaf_1"]);
	assert_eq!(world.eval("leaf(1)"), "4");
	assert_eq!(world.eval("middle(1)"), "14");
	assert!(!world.has_event("stopped"), "a breakpoint in an evaluated proc stopped the world");
	world.break_on(&[]);
	ok("no breakpoint stops during evaluation");

	bodies(&mut world);
	smaller_things(&mut world);

	let fails = |world: &mut World, cases: &[(&str, &str)]| {
		let frame = world.frame_id();
		for (expression, expected) in cases {
			for context in ["repl", "watch"] {
				let why = world.refused("evaluate", json!({ "expression": expression, "frameId": frame, "context": context }));
				assert!(
					why.starts_with(expected),
					"unexpected result for {} in {}: {:?}",
					expression,
					context,
					why
				);
			}
		}
	};
	fails(&mut world, &[
		("1 +", "parse error: "),
		("", "parse error: "),
		("by by", "unexpected trailing code"),
		("5 = by", "expected an assignable expression")
	]);
	ok("expression parse diagnostics");

	fails(&mut world, &[
		("not_a_name_anywhere", "undefined variable: not_a_name_anywhere"),
		("hp", "undefined variable: hp"),
		("hp = 3", "undefined variable: hp"),
		("not_a_proc_anywhere(1)", "proc not found: /proc/not_a_proc_anywhere"),
		(
			"src.not_a_name_anywhere",
			"runtime error: undefined variable /datum/thing/sub/var/not_a_name_anywhere"
		),
		("/datum/not_a_type", "type not found: /datum/not_a_type"),
		("sleep(1)", "evaluation aborted: the code slept"),
		("..()", "`.()` and `..()` calls are not supported in debugger expressions")
	]);
	ok("unresolved and unsupported expression diagnostics");

	fails(&mut world, &[
		("src.other.name", "runtime error: Cannot read null.name"),
		("1 / 0", "runtime error: Division by zero"),
		("local_list[9]", "runtime error: list index out of bounds"),
		("src.shared.len", "runtime error: Cannot read 9.len"),
		("CRASH(\"no\")", "runtime error: no"),
		("sleeper(1)", "evaluation aborted: the code slept")
	]);
	assert_eq!(world.eval("by"), "4");
	assert_eq!(world.frames(0).len(), 3);
	ok("runtime failure preserves pause state");

	let stale = world.try_request("evaluate", json!({ "expression": "by", "frameId": 99, "context": "watch" }));
	assert_eq!(stale["success"], false, "{}", stale);
	assert!(stale["message"].as_str().unwrap().starts_with("frame 99 does not exist"), "{}", stale);
	assert!(
		!world.output.contains("frame 99"),
		"the debug server had something to say in the console:\n{}",
		world.output
	);
	ok("stale frame errors stay in the response");

	let disassembly = world.eval("#dis");
	assert!(
		disassembly.starts_with("Disassembly for Proc(\"/datum/thing/proc/inside\")") && disassembly.contains("DbgLine"),
		"#dis said {}",
		disassembly
	);
	let disassembly = world.eval("#dis /proc/leaf");
	assert!(
		disassembly.contains("/proc/leaf") && disassembly.contains("DbgFile \"stepping.dm\""),
		"#dis said {}",
		disassembly
	);
	let help = world.eval("#help");
	assert!(
		help.contains("disassemble") && !help.contains("skin") && !help.contains("script"),
		"#help said {}",
		help
	);
	ok("console disassembly commands");

	let requests: Vec<(&str, serde_json::Value)> = (0..100)
		.map(|i| {
			(
				"evaluate",
				json!({ "expression": format!("by + {}", i), "frameId": frame, "context": "watch" })
			)
		})
		.collect();
	let responses = world.pipeline(&requests);
	for (i, response) in responses.iter().enumerate() {
		assert_eq!(response["body"]["result"], (4 + i).to_string(), "{}", response);
	}
	ok("ordered responses to consecutive evaluations");
	world.resume_through("inside");

	assert_eq!(world.eval_global("global_number + 1"), "6");
	assert_eq!(world.eval_global("global_number = 8"), "8");
	assert_eq!(world.eval_global("global_number"), "8");
	assert_eq!(world.eval_global("leaf(2)"), "6");
	for location in ["__FILE__", "__LINE__"] {
		let unavailable = "Requires a paused stack frame with debug information (build with #define DEBUG)";
		let why = world.refused("evaluate", json!({ "expression": location, "context": "repl" }));
		assert_eq!(why, format!("undefined variable: {location}. {unavailable}"));
		let body = format!("var/x = {location}\nx");
		let why = world.refused("evaluate", json!({ "expression": body, "context": "repl" }));
		assert_eq!(why, format!("undefined variable: {location}. {unavailable}"));
	}
	assert!(!world.has_event("stopped"));
	world.run_through("plain");
	ok("evaluation while running");

	world.run_to("caught", "/caught_inside", "caught_stop");
	let frame = world.frame_id();
	for context in ["repl", "watch"] {
		let why = world.refused("evaluate", json!({ "expression": "text + 1", "frameId": frame, "context": context }));
		assert!(
			why.starts_with("runtime error: type mismatch"),
			"unexpected result in {}: {:?}",
			context,
			why
		);
	}
	world.resume_through("caught");
	assert!(
		world.output.contains("dap: caught_inside gave a\n") && !world.output.contains("dap: sc_caught caught"),
		"evaluation changed the paused caller's control flow:\n{}",
		world.output
	);
	ok("evaluation error isolation");

	world.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.frame_id();
	for (context, expr) in [
		(Some("watch"), "list()[1]"),
		(Some("hover"), "local_list[99]"),
		(Some("clipboard"), "list()[1]"),
		(Some("variables"), "list()[1]"),
		(None, "list()[1]"),
		(Some("repl"), "not_a_name_anywhere"),
		(Some("repl"), "1 +")
	] {
		let mut args = json!({ "expression": expr, "frameId": frame });
		if let Some(context) = context {
			args["context"] = json!(context);
		}
		assert!(!world.refused("evaluate", args).is_empty());
		assert!(
			!world.has_event("stopped"),
			"non-interactive or failed evaluate ({:?}, {}) stopped",
			context,
			expr
		);
	}
	let arguments = world.scope(&frame, "Arguments");
	assert!(!world
		.refused(
			"setVariable",
			json!({ "variablesReference": arguments, "name": "x", "value": "list()[1]" })
		)
		.is_empty());
	assert!(!world
		.refused("setExpression", json!({ "expression": "x", "value": "list()[1]", "frameId": frame }))
		.is_empty());
	assert!(!world.has_event("stopped"), "setVariable or setExpression stopped on evalRuntimes");
	world.exception_filters(&["runtimes"], &[]);
	world.resume_through("middle");
	ok("non-repl evaluations never pause on evalRuntimes");
	world.end();
}

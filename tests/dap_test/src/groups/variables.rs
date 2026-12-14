use serde_json::{json, Value};
use test_support::dap::{named, value_of};

use crate::{ok, world::World};

fn kinds_and_expressions(world: &mut World, locals: &[Value], version: u64) {
	let of = |name: &str| locals.iter().find(|v| v["name"] == name).unwrap().clone();
	for (name, kind) in [
		("whole", "num"),
		("text", "text"),
		("nothing", "null"),
		("path", "path"),
		("proc_path", "proc"),
		("file", "file"),
		("named", "/datum/thing"),
		("T", "/turf"),
		("M", "/mob/player"),
		("the_world", "/world"),
		("plain", "/list"),
		("mx", "/matrix"),
		("pointer", "pointer"),
		("deleted", "null")
	] {
		assert_eq!(of(name)["type"], kind, "{}", name);
	}
	if version >= 516 {
		assert_eq!(of("pairs")["type"], "/alist");
		assert_eq!(of("vec")["type"], "/vector");
	}
	ok("variable type labels");

	let frame = world.frame_id();
	for local in locals {
		let (name, value) = (local["name"].as_str().unwrap(), local["value"].as_str().unwrap());
		assert_eq!(local["evaluateName"], name);
		assert_eq!(world.evaluate_in(&frame, name, "watch")["result"], value, "{}", name);
	}
	ok("local access expressions");

	let inside = world.variables(&of("named")["variablesReference"].clone());
	for child in &inside {
		let expression = child["evaluateName"].as_str().unwrap();
		assert_eq!(expression, format!("named.{}", child["name"].as_str().unwrap()));
		assert_eq!(world.evaluate_in(&frame, expression, "watch")["result"], child["value"], "{}", expression);
	}
	let other = inside.iter().find(|v| v["name"] == "other").unwrap();
	let inside = world.variables(&other["variablesReference"].clone());
	let name = inside.iter().find(|v| v["name"] == "name").unwrap();
	assert_eq!(name["evaluateName"], "named.other.name");
	assert_eq!(world.evaluate_in(&frame, "named.other.name", "watch")["result"], "\"B\"");

	let inside = world.variables(&of("plain")["variablesReference"].clone());
	assert_eq!(inside[1]["evaluateName"], "plain[2]");
	assert_eq!(world.evaluate_in(&frame, "plain[2]", "watch")["result"], "\"b\"");
	let inside = world.variables(&of("assoc")["variablesReference"].clone());
	assert_eq!(inside[1]["evaluateName"], "assoc[\"b\"]");
	assert_eq!(world.evaluate_in(&frame, "assoc[\"b\"]", "watch")["result"], "A");
	let pair = world.variables(&inside[1]["variablesReference"].clone());
	assert!(pair[0]["evaluateName"].is_null());
	assert_eq!(pair[1]["evaluateName"], "assoc[\"b\"]");
	let inside = world.variables(&of("nested")["variablesReference"].clone());
	let inner = world.variables(&inside[1]["variablesReference"].clone());
	let innermost = world.variables(&inner[0]["variablesReference"].clone());
	let last = world.variables(&innermost[1]["variablesReference"].clone());
	assert_eq!(last[0]["evaluateName"], "nested[2][\"x\"][1]");
	assert_eq!(world.evaluate_in(&frame, "nested[2][\"x\"][1]", "watch")["result"], "3");
	ok("nested access expressions");

	let inside = world.variables(&of("keyed")["variablesReference"].clone());
	let expressions: Vec<&str> = inside.iter().map(|v| v["evaluateName"].as_str().unwrap()).collect();
	assert_eq!(expressions[..3], ["keyed[\"a\\[b\\]\"]", "keyed[keyed[2]]", "keyed[keyed[3]]"]);
	assert!(expressions[3].starts_with("keyed[locate(\"\\[0x"), "{}", expressions[3]);
	for (entry, value) in inside.iter().zip(["1", "2", "3", "4"]) {
		let expression = entry["evaluateName"].as_str().unwrap();
		assert_eq!(world.evaluate_in(&frame, expression, "watch")["result"], value, "{}", expression);
		if value != "4" {
			assert_eq!(world.evaluate_in(&frame, expression, "hover")["result"], value, "hovering {}", expression);
		}
		let pair = world.variables(&entry["variablesReference"].clone());
		assert_eq!(pair[1]["evaluateName"], expression);
	}
	if version >= 516 {
		let inside = world.variables(&of("keyed_pairs")["variablesReference"].clone());
		assert!(inside[0]["evaluateName"].is_null(), "{}", inside[0]);
		let expression = inside[1]["evaluateName"].as_str().unwrap();
		assert_eq!(world.evaluate_in(&frame, expression, "watch")["result"], "2", "{}", expression);
	}
	ok("access expressions for awkward keys");

	let arguments = world.scope(&frame, "Arguments");
	let arguments = world.variables(&arguments);
	let expressions: Vec<&str> = arguments.iter().map(|v| v["evaluateName"].as_str().unwrap()).collect();
	assert_eq!(expressions, ["src", "usr", "first", "second", "args[3]"]);
	assert_eq!(world.evaluate_in(&frame, "args[3]", "watch")["result"], "3");
	let globals = world.scope(&frame, "Globals");
	let globals = world.variables(&globals);
	let number = globals.iter().find(|v| v["name"] == "global_number").unwrap();
	assert_eq!(number["evaluateName"], "global.global_number");
	assert_eq!(world.evaluate_in(&frame, "global.global_number", "watch")["result"], "5");
	ok("argument and global access expressions");
}

fn pieces_and_hex(world: &mut World, big: &Value, locals: &Value) {
	assert_eq!(big["indexedVariables"], 3000);
	let piece = |world: &mut World, start: u64, count: u64| -> Vec<String> {
		let vars = world.request(
			"variables",
			json!({ "variablesReference": big["variablesReference"], "filter": "indexed", "start": start, "count": count })
		);
		vars["variables"]
			.as_array()
			.unwrap()
			.iter()
			.map(|v| v["name"].as_str().unwrap().to_owned())
			.collect()
	};
	let first = piece(world, 0, 100);
	assert_eq!((first.len(), first[0].as_str(), first[99].as_str()), (100, "[1]", "[100]"));
	let last = piece(world, 2950, 100);
	assert_eq!((last.len(), last[0].as_str(), last[49].as_str()), (50, "[2951]", "[3000]"));
	assert_eq!(piece(world, 3000, 100).len(), 0);
	assert_eq!(piece(world, 5000, 100).len(), 0);
	assert_eq!(piece(world, 0, 0).len(), 3000);
	ok("list length and pagination");

	let vars = world.request("variables", json!({ "variablesReference": locals, "format": { "hex": true } }));
	let vars = named(vars["variables"].as_array().unwrap());
	assert_eq!(value_of(&vars, "whole"), "0x2A");
	assert_eq!(value_of(&vars, "past_24_bits"), "0x1000000");
	assert_eq!(value_of(&vars, "fraction"), "1.5");
	assert_eq!(value_of(&vars, "nothing"), "null");
	let frame = world.frame_id();
	let result = world.request(
		"evaluate",
		json!({ "expression": "whole + 213", "frameId": frame, "context": "watch", "format": { "hex": true } })
	);
	assert_eq!(result["result"], "0xFF");
	ok("hexadecimal number formatting");
}

fn set(world: &mut World, inside: &Value, name: &str, value: &str) -> Value {
	world.request("setVariable", json!({ "variablesReference": inside, "name": name, "value": value }))
}

fn cannot_set(world: &mut World, inside: &Value, name: &str, value: &str) -> String {
	world.refused("setVariable", json!({ "variablesReference": inside, "name": name, "value": value }))
}

fn setting(world: &mut World, version: u64) {
	let frame = world.frame_id();
	let locals = world.scope(&frame, "Locals");
	let arguments = world.scope(&frame, "Arguments");
	let inside = |world: &mut World, name: &str| -> Value { world.variable("Locals", name)["variablesReference"].clone() };

	let now = set(world, &locals, "whole", "50");
	assert_eq!((&now["value"], &now["type"]), (&json!("50"), &json!("num")));
	assert_eq!(world.local("whole"), "50");
	assert_eq!(world.eval("whole + 1"), "51");
	assert_eq!(set(world, &locals, "fraction", "whole * 2 + length(args)")["value"], "103");
	assert_eq!(set(world, &locals, "text", "\"new [whole]\"")["value"], "\"new 50\"");
	assert_eq!(set(world, &locals, "nothing", "named")["value"], "A");
	assert_ne!(world.variable("Locals", "nothing")["variablesReference"], 0);
	assert_eq!(set(world, &locals, ".", "list(1, 2)")["indexedVariables"], 2);
	assert_eq!(world.eval("length(.)"), "2");
	ok("local and return-value assignment");

	assert_eq!(set(world, &arguments, "first", "9")["value"], "9");
	assert_eq!(set(world, &arguments, "extra argument #1", "\"third\"")["value"], "\"third\"");
	assert_eq!(world.eval("\"[first] [args[3]]\""), "\"9 third\"");
	assert_eq!(set(world, &arguments, "usr", "M")["value"], "player");
	assert_eq!(world.eval("usr.hp"), "10");
	set(world, &arguments, "usr", "null");
	ok("argument and usr assignment");

	let watched = world.request(
		"dataBreakpointInfo",
		json!({ "variablesReference": arguments, "name": "extra argument #1" })
	);
	assert_eq!(
		(&watched["description"], watched["dataId"].is_string()),
		(&json!("extra argument #1"), true),
		"{}",
		watched
	);
	ok("an extra argument as a watch target");

	let named = inside(world, "named");
	assert_eq!(set(world, &named, "n", "7")["value"], "7");
	assert_eq!(set(world, &named, "name", "\"renamed\"")["value"], "\"renamed\"");
	assert_eq!(world.eval("\"[named.name] [named.n]\""), "\"renamed 7\"");
	assert_eq!(world.local("named"), "renamed");
	let children = world.variables(&named);
	let other = children.iter().find(|v| v["name"] == "other").unwrap()["variablesReference"].clone();
	assert_eq!(set(world, &other, "n", "named.n + 1")["value"], "8");
	assert_eq!(world.eval("named.other.n"), "8");
	let mob = inside(world, "M");
	assert_eq!(set(world, &mob, "hp", "3")["value"], "3");
	assert_eq!(set(world, &mob, "name", "\"Bob\"")["value"], "\"Bob\"");
	assert_eq!(world.local("M"), "Bob");
	ok("object variable assignment");

	let plain = inside(world, "plain");
	assert_eq!(set(world, &plain, "[2]", "\"z\"")["value"], "\"z\"");
	assert_eq!(world.eval("plain[2]"), "\"z\"");
	let why = cannot_set(world, &plain, "[9]", "1");
	assert_eq!(why, "the list has no entry [9]");
	let assoc = inside(world, "assoc");
	assert_eq!(set(world, &assoc, "[1]", "5")["value"], "\"a\" = 5");
	assert_eq!(world.eval("assoc[\"a\"]"), "5");
	let entries = world.variables(&assoc);
	let entry = entries[1]["variablesReference"].clone();
	assert_eq!(set(world, &entry, "value", "6")["value"], "6");
	assert_eq!(world.eval("assoc[\"b\"]"), "6");
	let pair = world.variables(&entry);
	assert_eq!(pair[1]["value"], "6");
	let why = cannot_set(world, &entry, "key", "\"c\"");
	assert!(why.starts_with("list keys cannot be edited"), "{}", why);
	if version >= 516 {
		let pairs = inside(world, "pairs");
		let listed = world.variable("Locals", "pairs");
		let entries = world.children(&listed);
		let first = entries.iter().position(|(_, value)| value == "\"a\" = 1").unwrap();
		assert_eq!(set(world, &pairs, &format!("[{}]", first + 1), "11")["value"], "\"a\" = 11");
		assert_eq!(world.eval("pairs[\"a\"]"), "11");
	}
	ok("list entry assignment");

	let globals = world.scope(&frame, "Globals");
	assert_eq!(set(world, &globals, "global_number", "whole")["value"], "50");
	assert_eq!(world.eval("global_number"), "50");
	set(world, &globals, "global_number", "5");
	let constants = world.variable("Globals", "(BYOND built-ins)")["variablesReference"].clone();
	assert_eq!(cannot_set(world, &constants, "NORTH", "2"), "BYOND built-in constants cannot be modified");
	ok("global assignment and immutable builtins");

	for (inside, name, value, why) in [
		(&locals, "whole", "1 +", "parse error: "),
		(&locals, "whole", "nowhere_at_all", "undefined variable: nowhere_at_all"),
		(&locals, "whole", "1 / 0", "runtime error: Division by zero"),
		(&locals, "not_a_local", "1", "frame has no local variable named not_a_local"),
		(&arguments, "third", "1", "frame has no argument named third"),
		(&named, "not_a_var", "1", "runtime error: ")
	] {
		let said = cannot_set(world, inside, name, value);
		assert!(said.starts_with(why), "unexpected assignment result for {} = {}: {:?}", name, value, said);
	}
	assert_eq!(world.local("whole"), "50");
	ok("assignment diagnostics");

	let now = world.request(
		"setExpression",
		json!({ "expression": "named.n", "value": "whole + 1", "frameId": frame })
	);
	assert_eq!((&now["value"], &now["type"]), (&json!("51"), &json!("num")));
	assert_eq!(world.eval("named.n"), "51");
	let now = world.request(
		"setExpression",
		json!({ "expression": "plain[1]", "value": "list(\"x\")", "frameId": frame })
	);
	assert_eq!(now["indexedVariables"], 1);
	assert_eq!(world.eval("plain[1][1]"), "\"x\"");
	let why = world.refused("setExpression", json!({ "expression": "whole + 1", "value": "3", "frameId": frame }));
	assert_eq!(why, "expected an assignable expression");
	ok("setExpression target validation");

	world.step("next");
	assert_eq!(
		cannot_set(world, &locals, "whole", "1"),
		"variable reference expired after execution resumed"
	);
	ok("stale assignment references");
}

fn setting_in_a_caller(world: &mut World) {
	let caller = world.frames(0)[1]["id"].clone();
	let locals = world.scope(&caller, "Locals");
	let locals = world.variables(&locals);
	let s = locals.iter().find(|v| v["name"] == "s").unwrap()["variablesReference"].clone();
	assert_eq!(set(world, &s, "n", "amount")["value"], "2");
	assert_eq!(world.eval("n"), "2");
	let fields = world.variables(&s);
	let items = fields.iter().find(|v| v["name"] == "items").unwrap()["variablesReference"].clone();
	assert_eq!(set(world, &items, "[1]", "amount")["value"], "2");
	assert_eq!(world.eval("items[1]"), "2");
	let evaluated = world.evaluate_in(&caller, "s", "repl")["variablesReference"].clone();
	assert_eq!(set(world, &evaluated, "n", "amount + 10")["value"], "12");
	let globals = world.scope(&caller, "Globals");
	assert_eq!(set(world, &globals, "global_number", "amount")["value"], "2");
	assert_eq!(world.eval("global_number"), "2");
	set(world, &globals, "global_number", "5");
	set(world, &s, "n", "1");
	ok("assignment in a caller's frame");
}

const FIRST_BUILD_WITH_FILTERS_AS_LIST: u64 = 1652;
const BUILDS_WITH_UNREADABLE_IMAGE_VARS: std::ops::RangeInclusive<u64> = 1665..=1668;
const IMAGE_VARS_BY_POSITION: &str = "BYOND 516.1665 to 516.1668 cannot index an image's vars list by position";
const IMAGE_VAR_UNREADABLE: &str = "BYOND 516.1665 to 516.1668 cannot read this variable";

fn byond_version(world: &mut World) -> u64 {
	world.eval_global("world.byond_version").parse().unwrap()
}

fn byond_build(world: &mut World) -> u64 {
	world.eval_global("world.byond_build").parse().unwrap()
}

fn inspect_database_stop(world: &mut World, query_var: &str, query_ready: bool, query_executed: bool) {
	let frame = world.frame_id();
	let locals_ref = world.scope(&frame, "Locals");
	let first = world.variables(&locals_ref);
	let second = world.variables(&locals_ref);
	assert_eq!(first, second, "repeated Locals variables request differed");

	let find = |name: &str| -> Value {
		first
			.iter()
			.find(|v| v["name"] == name)
			.unwrap_or_else(|| panic!("no {} in Locals: {:?}", name, named(&first)))
			.clone()
	};

	let db = find("db");
	assert_eq!(db["type"], "/database", "db variable: {}", db);
	assert_ne!(db["variablesReference"], 0, "db should be expandable: {}", db);
	assert_eq!(world.evaluate_in(&frame, "db", "watch")["result"], db["value"]);
	assert_eq!(world.evaluate_in(&frame, "db.type", "watch")["result"], "/database");
	let fields = world.variables(&db["variablesReference"].clone());
	let pairs = named(&fields);
	assert_eq!(value_of(&pairs, "type"), "/database");
	let db_binobj = fields
		.iter()
		.find(|v| v["name"] == "_binobj")
		.unwrap_or_else(|| panic!("db fields missing _binobj: {:?}", pairs));
	if db_binobj["variablesReference"] != 0 {
		world.variables(&db_binobj["variablesReference"].clone());
	}
	assert_eq!(world.evaluate_in(&frame, "db._binobj", "watch")["result"], value_of(&pairs, "_binobj"));

	let q = find(query_var);
	if query_ready {
		assert_eq!(q["type"], "/database/query", "{} variable: {}", query_var, q);
		assert_ne!(q["variablesReference"], 0, "{} should be expandable: {}", query_var, q);
		assert_eq!(world.evaluate_in(&frame, query_var, "watch")["result"], q["value"]);
		assert_eq!(
			world.evaluate_in(&frame, &format!("{}.type", query_var), "watch")["result"],
			"/database/query"
		);
		let fields = world.variables(&q["variablesReference"].clone());
		let pairs = named(&fields);
		assert_eq!(value_of(&pairs, "type"), "/database/query");
		let q_binobj = fields
			.iter()
			.find(|v| v["name"] == "_binobj")
			.unwrap_or_else(|| panic!("{} fields missing _binobj: {:?}", query_var, pairs));
		if q_binobj["variablesReference"] != 0 {
			world.variables(&q_binobj["variablesReference"].clone());
		}
		assert!(pairs.iter().any(|(name, _)| name == "database"), "{} fields: {:?}", query_var, pairs);
		let db_field = value_of(&pairs, "database");
		if query_executed {
			assert_eq!(db_field, db["value"].as_str().unwrap());
		}
		assert_eq!(world.evaluate_in(&frame, &format!("{}.database", query_var), "watch")["result"], db_field);
		assert_eq!(
			world.evaluate_in(&frame, &format!("{}._binobj", query_var), "watch")["result"],
			value_of(&pairs, "_binobj")
		);
	} else {
		assert_eq!(q["value"], "null", "{} before construction: {}", query_var, q);
	}
}

fn check_database_row(world: &mut World, row_var: &str) {
	let row = world.variable("Locals", row_var);
	assert_eq!(row["value"], "/list {len = 1}", "{} variable: {}", row_var, row);
	assert_eq!(world.children(&row), [("[1]".to_owned(), "\"answer\" = \"test\"".to_owned())]);
	assert_eq!(world.eval(&format!("{}[\"answer\"]", row_var)), "\"test\"");
}

fn step_into_mark(world: &mut World, proc: &str, mark: &str) {
	let target_line = world.marks.line(mark);
	for _ in 0..32 {
		let stop = world.step("stepIn");
		assert_eq!(stop.reason, "step", "stepIn to {} stopped for {:?}", mark, stop);
		if stop.proc == proc && stop.line == target_line {
			return;
		}
		let _ = world.scope_values("Arguments");
		let _ = world.scope_values("Locals");
	}
	panic!("stepIn did not return to {} line {} ({}) within 32 steps", proc, target_line, mark);
}

fn database_query(world: &mut World) {
	let expected_output = "dap: database_query test test 1\n";

	let before = world.count(expected_output);
	world.run_to("database_query", "/sc_database_query", "db_query_new");
	inspect_database_stop(world, "q", false, false);
	world.step_on("next", "/sc_database_query", "db_query_exec");
	inspect_database_stop(world, "q", true, false);
	world.step_on("next", "/sc_database_query", "db_query_row");
	inspect_database_stop(world, "q", true, true);
	world.step_on("next", "/sc_database_query", "db_query_after");
	inspect_database_stop(world, "q", true, true);
	check_database_row(world, "row");
	world.step_on("next", "/sc_database_query", "db_query_close");
	world.step_on("next", "/sc_database_query", "db_split_new");
	inspect_database_stop(world, "q", true, false);
	inspect_database_stop(world, "split_q", false, false);
	world.step_on("next", "/sc_database_query", "db_split_exec");
	inspect_database_stop(world, "split_q", true, false);
	world.step_on("next", "/sc_database_query", "db_split_next");
	inspect_database_stop(world, "split_q", true, true);
	world.step_on("next", "/sc_database_query", "db_split_if");
	world.step_on("next", "/sc_database_query", "db_split_row");
	inspect_database_stop(world, "split_q", true, true);
	world.step_on("next", "/sc_database_query", "db_split_after");
	inspect_database_stop(world, "split_q", true, true);
	check_database_row(world, "split_row");
	world.resume_through("database_query");
	assert_eq!(world.count(expected_output), before + 1, "output:\n{}", world.output);
	assert_eq!(world.eval_global("1 + 1"), "2");
	ok("stepping over /database/query");

	let before = world.count(expected_output);
	world.run_to("database_query", "/sc_database_query", "db_query_new");
	inspect_database_stop(world, "q", false, false);
	step_into_mark(world, "/sc_database_query", "db_query_exec");
	inspect_database_stop(world, "q", true, false);
	step_into_mark(world, "/sc_database_query", "db_query_row");
	inspect_database_stop(world, "q", true, true);
	step_into_mark(world, "/sc_database_query", "db_query_after");
	inspect_database_stop(world, "q", true, true);
	check_database_row(world, "row");
	step_into_mark(world, "/sc_database_query", "db_query_close");
	step_into_mark(world, "/sc_database_query", "db_split_new");
	inspect_database_stop(world, "q", true, false);
	inspect_database_stop(world, "split_q", false, false);
	step_into_mark(world, "/sc_database_query", "db_split_exec");
	inspect_database_stop(world, "split_q", true, false);
	step_into_mark(world, "/sc_database_query", "db_split_next");
	inspect_database_stop(world, "split_q", true, true);
	step_into_mark(world, "/sc_database_query", "db_split_if");
	step_into_mark(world, "/sc_database_query", "db_split_row");
	inspect_database_stop(world, "split_q", true, true);
	step_into_mark(world, "/sc_database_query", "db_split_after");
	inspect_database_stop(world, "split_q", true, true);
	check_database_row(world, "split_row");
	world.resume_through("database_query");
	assert_eq!(world.count(expected_output), before + 1, "output:\n{}", world.output);
	assert_eq!(world.eval_global("2 + 2"), "4");
	ok("stepping into /database/query");

	let before = world.count(expected_output);
	world.break_on(&[
		"db_query_new",
		"db_query_exec",
		"db_query_row",
		"db_query_after",
		"db_split_new",
		"db_split_exec",
		"db_split_next",
		"db_split_row",
		"db_split_after"
	]);
	world.run("database_query");
	for (mark, query_var, ready, executed) in [
		("db_query_new", "q", false, false),
		("db_query_exec", "q", true, false),
		("db_query_row", "q", true, true),
		("db_query_after", "q", true, true),
		("db_split_new", "split_q", false, false),
		("db_split_exec", "split_q", true, false),
		("db_split_next", "split_q", true, true),
		("db_split_row", "split_q", true, true),
		("db_split_after", "split_q", true, true)
	] {
		world.stop_on("breakpoint", "/sc_database_query", mark);
		inspect_database_stop(world, query_var, ready, executed);
		if mark == "db_query_after" {
			check_database_row(world, "row");
		}
		if mark == "db_split_after" {
			check_database_row(world, "split_row");
		}
		if mark != "db_split_after" {
			world.resume();
		}
	}
	world.break_on(&[]);
	world.resume_through("database_query");
	assert_eq!(world.count(expected_output), before + 1, "output:\n{}", world.output);
	assert_eq!(world.eval_global("3 + 3"), "6");
	assert!(!world.output.contains("BUG:"), "BYOND complained:\n{}", world.output);
	ok("continuing across /database/query breakpoints");
}

pub fn run() {
	let mut world = World::start();
	let version = byond_version(&mut world);
	let build = byond_build(&mut world);

	for (mark, value) in [("twin_1", "1"), ("twin_2", "2")] {
		world.run_to("values", "/values", mark);
		let frame = world.frame_id();
		assert_eq!(world.evaluate_in(&frame, "twin", "hover")["result"], value, "hovering in {}", mark);
		let twins: Vec<(String, String)> = world
			.scope_values("Locals")
			.into_iter()
			.filter(|(name, _)| name.starts_with("twin"))
			.collect();
		assert_eq!(twins, [("twin".to_owned(), value.to_owned())], "at {}", mark);
		world.resume_through("values");
	}
	ok("a local's name means the one in use");

	world.run_to("values", "/values", "values_stop");

	let frame = world.frame_id();
	let scopes = world.request("scopes", json!({ "frameId": frame }));
	let names: Vec<&str> = scopes["scopes"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
	assert_eq!(names, ["Locals", "Arguments", "Globals"]);
	ok("frame variable scopes");

	let locals_reference = world.scope(&frame, "Locals");
	let variables = world.variables(&locals_reference);
	let locals = named(&variables);
	let local = |name: &str| value_of(&locals, name).to_owned();
	let variable = |name: &str| -> Value { variables.iter().find(|v| v["name"] == name).unwrap().clone() };
	let opens = |name: &str| variable(name)["variablesReference"] != 0;

	assert_eq!(locals[0], (".".to_owned(), "\"dot\"".to_owned()));
	assert_eq!(locals[1].0, "whole");
	ok("local declaration order");

	assert_eq!(local("whole"), "42");
	assert_eq!(local("fraction"), "1.5");
	assert_eq!(local("negative"), "-0.25");
	assert_eq!(local("past_24_bits"), "16777216");
	assert_eq!(local("huge"), "1000000000000000000000000000000");
	assert_eq!(local("infinite"), "inf");
	ok("numeric value formatting");

	assert_eq!(local("text"), r#""hello \"quoted\"\nline two""#);
	assert_eq!(local("empty_text"), r#""""#);
	ok("escaped string formatting");

	assert_eq!(local("nothing"), "null");
	assert_eq!(local("deleted"), "null");
	assert!(!opens("nothing") && !opens("whole") && !opens("text"));
	ok("null and deleted object values");

	assert_eq!(local("path"), "/datum/thing");
	assert_eq!(local("proc_path"), "/proc/leaf");
	assert_eq!(local("file"), "values.dm");
	assert!(!opens("path") && !opens("proc_path") && !opens("file"));
	ok("non-expandable paths and resources");

	assert_eq!(local("named"), "A");
	assert_eq!(local("unnamed"), "/datum/made");
	let inside = world.children(&variable("named"));
	assert_eq!(inside[0], ("type".to_owned(), "/datum/thing".to_owned()));
	let children = world.variables(&variable("named")["variablesReference"].clone());
	assert_eq!(children[0]["variablesReference"], 0, "an object's type opens");
	let names: Vec<String> = inside[1..].iter().map(|(name, _)| name.to_lowercase()).collect();
	let mut sorted = names.clone();
	sorted.sort();
	assert_eq!(names, sorted, "an object's vars aren't sorted");
	assert_eq!(value_of(&inside, "name"), "\"A\"");
	assert_eq!(value_of(&inside, "n"), "1");
	assert_eq!(value_of(&inside, "other"), "B");
	assert_eq!(value_of(&inside, "items"), "/list {len = 3}");
	assert_eq!(value_of(&inside, "K"), "4");
	ok("datum variables sorted by name");

	let children = world.variables(&variable("named")["variablesReference"].clone());
	let other = children.iter().find(|v| v["name"] == "other").unwrap();
	let inside = world.children(other);
	assert_eq!(inside[0], ("type".to_owned(), "/datum/thing/sub".to_owned()));
	assert_eq!(value_of(&inside, "name"), "\"B\"");
	ok("nested object expansion");

	for (name, text, type_path) in [
		("T", "turf", "/turf"),
		("O", "obj", "/obj"),
		("M", "player", "/mob/player"),
		("A", "area", "/area")
	] {
		assert_eq!(local(name), text);
		let inside = world.children(&variable(name));
		assert_eq!(inside[0], ("type".to_owned(), type_path.to_owned()));
	}
	let mob = world.children(&variable("M"));
	assert_eq!(value_of(&mob, "hp"), "10");
	assert_eq!(value_of(&mob, "loc"), "turf");
	ok("atom built-in and user variables");

	assert_eq!(local("the_world"), "world");
	let inside = world.children(&variable("the_world"));
	assert_eq!(value_of(&inside, "maxx"), "3");
	assert_eq!(value_of(&inside, "byond_version"), version.to_string());
	ok("world variable expansion");

	assert_eq!(local("empty"), "/list {len = 0}");
	assert_eq!(world.children(&variable("empty")).len(), 0);
	assert_eq!(local("plain"), "/list {len = 4}");
	let plain: Vec<(&str, &str)> = vec![("[1]", "1"), ("[2]", "\"b\""), ("[3]", "null"), ("[4]", "A")];
	let inside = world.children(&variable("plain"));
	assert_eq!(inside.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect::<Vec<_>>(), plain);
	ok("one-based list entries");

	let children = world.variables(&variable("assoc")["variablesReference"].clone());
	assert_eq!(named(&children), [
		("[1]".to_owned(), "\"a\" = 1".to_owned()),
		("[2]".to_owned(), "\"b\" = A".to_owned()),
		("[3]".to_owned(), "\"c\"".to_owned())
	]);
	assert_eq!(world.children(&children[1]), [
		("key".to_owned(), "\"b\"".to_owned()),
		("value".to_owned(), "A".to_owned())
	]);
	ok("associative entry expansion");

	let children = world.variables(&variable("nested")["variablesReference"].clone());
	assert_eq!(world.children(&children[0]), [
		("[1]".to_owned(), "1".to_owned()),
		("[2]".to_owned(), "2".to_owned())
	]);
	let inner = world.variables(&children[1]["variablesReference"].clone());
	assert_eq!(named(&inner), [("[1]".to_owned(), "\"x\" = /list {len = 1}".to_owned())]);
	ok("nested lists");

	let inside = world.children(&variable("dupes"));
	assert_eq!(inside.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>(), ["\"a\"", "\"a\"", "1", "1"]);
	let inside = world.children(&variable("big"));
	assert_eq!(inside.len(), 3000);
	assert_eq!(inside[2999], ("[3000]".to_owned(), "null".to_owned()));
	ok("duplicate entries and large lists");

	let inside = world.children(&variable("var_list"));
	assert!(inside.iter().any(|(_, value)| value == "\"n\" = 1"), "{:?}", inside);
	assert!(inside.iter().any(|(_, value)| value == "\"name\" = \"A\""), "{:?}", inside);
	let inside = world.children(&variable("contents"));
	assert_eq!(inside.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>(), ["obj", "player"]);
	assert_eq!(local("overlays"), "/list {len = 0}");
	let inside = world.children(&variable("verbs"));
	assert_eq!(inside, [("[1]".to_owned(), "/mob/player/verb/shout".to_owned())]);
	assert_eq!(local("world_contents"), "/list {len = 13}");
	ok("BYOND built-in lists");

	let inside = world.children(&variable("mx"));
	assert_eq!(local("mx"), "/matrix");
	assert_eq!(["a", "b", "c", "d", "e", "f"].map(|name| value_of(&inside, name).to_owned()), [
		"1", "0", "0", "0", "1", "0"
	]);
	assert_eq!(local("re"), "a+");
	assert_eq!(value_of(&world.children(&variable("re")), "name"), "\"a+\"");
	assert_eq!(local("error"), "boom");
	let inside = world.children(&variable("error"));
	assert_eq!((value_of(&inside, "file"), value_of(&inside, "line")), ("\"file.dm\"", "3"));
	assert_eq!(local("img"), "/image");
	assert_eq!(local("drawn"), "/mutable_appearance");
	assert_eq!(local("tasted"), "/image/tasted");
	let image_vars_by_name = BUILDS_WITH_UNREADABLE_IMAGE_VARS.contains(&build);
	for (image, kind) in [("img", "/image"), ("drawn", "/mutable_appearance")] {
		let inside = world.children(&variable(image));
		assert_eq!(value_of(&inside, "type"), kind);
		assert_eq!(value_of(&inside, "alpha"), "255");
		if image_vars_by_name {
			assert_eq!(value_of(&inside, "pixloc"), IMAGE_VAR_UNREADABLE);
		}
	}
	if image_vars_by_name {
		assert_eq!(local("image_vars"), "/list {len = 60}");
		let inside = world.children(&variable("image_vars"));
		assert!(inside.iter().any(|(_, value)| value == "\"alpha\" = 255"), "{:?}", inside);
		assert!(inside.iter().any(|(_, value)| value == IMAGE_VAR_UNREADABLE), "{:?}", inside);
		let entries = variable("image_vars")["variablesReference"].clone();
		assert!(cannot_set(&mut world, &entries, "[1]", "1").contains(IMAGE_VARS_BY_POSITION));
		let watched = world.request("dataBreakpointInfo", json!({ "variablesReference": entries, "name": "[1]" }));
		let set = world.request(
			"setDataBreakpoints",
			json!({ "breakpoints": [{ "dataId": watched["dataId"], "accessType": "write" }] })
		);
		assert!(
			set["breakpoints"][0]["verified"] == false
				&& set["breakpoints"][0]["message"]
					.as_str()
					.is_some_and(|why| why.contains(IMAGE_VARS_BY_POSITION)),
			"{} {}",
			watched,
			set
		);
		world.request("setDataBreakpoints", json!({ "breakpoints": [] }));
	}
	assert_eq!(value_of(&world.children(&variable("tasted")), "flavour"), "\"sweet\"");
	let tasted_vars = world.children(&variable("tasted_vars"));
	assert_eq!(tasted_vars[0].1, "\"flavour\" = \"sweet\"", "{:?}", tasted_vars);
	let frame = world.frame_id();
	let offered = world.request("completions", json!({ "frameId": frame, "text": "img.render_", "column": 12 }));
	let labels: Vec<&str> = offered["targets"]
		.as_array()
		.unwrap()
		.iter()
		.map(|t| t["label"].as_str().unwrap())
		.collect();
	assert!(labels.contains(&"render_source") && labels.contains(&"render_target"), "{:?}", labels);
	assert_eq!(world.evaluate_in(&frame, "tasted.vars[1]", "hover")["result"], "\"flavour\"");
	assert_eq!(world.evaluate_in(&frame, "tasted.vars[tasted.vars[1]]", "hover")["result"], "\"sweet\"");
	assert_eq!(world.evaluate_in(&frame, "img.vars[\"alpha\"]", "hover")["result"], "255");
	let indexed = world.request("completions", json!({ "frameId": frame, "text": "tasted.vars[1].", "column": 16 }));
	assert_eq!(indexed["targets"].as_array().unwrap().len(), 0);
	assert_eq!(world.eval("img.alpha"), "255");
	assert_eq!(world.eval("drawn.alpha"), "255");
	assert_eq!(world.eval("tasted.flavour"), "\"sweet\"");
	assert_eq!(world.eval("img.vars[\"alpha\"]"), "255");
	let img_ref = variable("img")["variablesReference"].clone();
	assert_eq!(set(&mut world, &img_ref, "alpha", "128")["value"], "128");
	assert_eq!(world.eval("img.alpha"), "128");
	assert_eq!(set(&mut world, &img_ref, "alpha", "255")["value"], "255");
	assert_eq!(local("appearance"), "appearance");
	ok("matrix, regex and appearance variables");

	assert_eq!(local("save"), "dap_test.sav");
	let inside = world.children(&variable("save"));
	assert_eq!(inside[0], ("type".to_owned(), "/savefile".to_owned()));
	assert_eq!((value_of(&inside, "name"), value_of(&inside, "cd")), ("\"dap_test.sav\"", "\"/\""));
	assert_eq!(value_of(&inside, "dir"), "/list {len = 0}");
	assert!(!world.output.contains("BUG:"), "BYOND complained:\n{}", world.output);
	ok("savefile variables without reference errors");

	assert_eq!(local("pointer"), "&whole");
	ok("pointer display");

	if version >= 516 {
		assert_eq!(local("pairs"), "/alist {len = 2}");
		let mut inside: Vec<String> = world.children(&variable("pairs")).into_iter().map(|(_, value)| value).collect();
		inside.sort();
		assert_eq!(inside, ["\"a\" = 1", "7 = \"seven\""]);
		let entries = world.variables(&variable("pairs")["variablesReference"].clone());
		let seven = entries.iter().find(|entry| entry["value"] == "7 = \"seven\"").unwrap();
		assert_eq!(world.children(seven), [
			("key".to_owned(), "7".to_owned()),
			("value".to_owned(), "\"seven\"".to_owned())
		]);
		assert_eq!(local("vec"), "vector(1,2,3)");
		let inside = world.children(&variable("vec"));
		assert_eq!(
			inside[..4],
			[("x", "1"), ("y", "2"), ("z", "3"), ("len", "3")].map(|(n, v)| (n.to_owned(), v.to_owned()))
		);
		assert_eq!(local("pix"), "pixloc(1,1,1)");
		assert_eq!(value_of(&world.children(&variable("pix")), "loc"), "turf");
		let inside = world.children(&variable("this_proc"));
		assert_eq!(value_of(&inside, "proc"), "/proc/values");
		assert_eq!(value_of(&inside, "file"), "\"values.dm\"");
		let filters = if build >= FIRST_BUILD_WITH_FILTERS_AS_LIST {
			"/list {len = 0}"
		} else {
			"player.filters"
		};
		assert_eq!(local("filters"), filters);
		ok("516 value types");
	} else {
		println!("(BYOND {} has no alists, vectors, pixlocs or callees to show)", version);
	}

	let twins: Vec<(String, String)> = world
		.scope_values("Locals")
		.into_iter()
		.filter(|(name, _)| name.starts_with("twin"))
		.collect();
	assert_eq!(twins, [("twin".to_owned(), "2".to_owned())], "past both blocks");
	ok("duplicate local names");

	assert_eq!(world.scope_values("Arguments"), [
		("src".to_owned(), "null".to_owned()),
		("usr".to_owned(), "null".to_owned()),
		("first".to_owned(), "1".to_owned()),
		("second".to_owned(), "\"two\"".to_owned()),
		("extra argument #1".to_owned(), "3".to_owned())
	]);
	ok("src, usr and extra arguments");

	let globals = world.scope_values("Globals");
	assert_eq!(value_of(&globals, "global_number"), "5");
	assert_eq!(value_of(&globals, "global_list"), "/list {len = 3}");
	assert_eq!(value_of(&globals, "early_global"), "5");
	assert_eq!(value_of(&globals, "/datum/thing::shared"), "9");
	assert_eq!(value_of(&globals, "/datum/thing::K"), "4");
	assert!(!globals.iter().any(|(name, _)| name == "shared" || name == "K"), "{:?}", globals);
	ok("globals include type statics and consts under their types");

	assert!(!globals.iter().any(|(name, _)| name == "NORTH" || name == "MOB_LAYER"), "{:?}", globals);
	let last = world.variable("Globals", "(BYOND built-ins)");
	assert!(last["value"].as_str().unwrap().ends_with(" constants"), "{}", last);
	assert_eq!(globals.last().unwrap().0, "(BYOND built-ins)");
	let constants = world.children(&last);
	assert_eq!(value_of(&constants, "NORTH"), "1");
	assert_eq!(value_of(&constants, "MOB_LAYER"), "4");
	assert!(!constants.iter().any(|(name, _)| name == "global_number"));
	let scopes = world.request("scopes", json!({ "frameId": frame }));
	let expensive: Vec<bool> = scopes["scopes"].as_array().unwrap().iter().map(|s| s["expensive"] == true).collect();
	assert_eq!(expensive, [false, false, true], "expected only the globals scope to be lazy");
	ok("lazy globals and separate builtins");

	kinds_and_expressions(&mut world, &variables, version);
	pieces_and_hex(&mut world, &variable("big"), &locals_reference);

	for reference in [-5, 0, 99_999] {
		let vars = world.request("variables", json!({ "variablesReference": reference }));
		assert_eq!(vars["variables"].as_array().unwrap().len(), 0);
	}
	assert_eq!(world.local("whole"), "42");
	ok("unknown variable references");

	world.step("next");
	assert_eq!(world.local("whole"), "45");
	assert_eq!(world.eval("whole = 7"), "7");
	assert_eq!(world.local("whole"), "7");
	ok("updated locals after stepping and evaluation");

	setting(&mut world, version);
	let tasted_dels_before: u64 = world.eval("tasted_dels").parse().unwrap();
	world.resume_through("values");
	let tasted_dels_after: u64 = world.eval_global("tasted_dels").parse().unwrap();
	assert_eq!(tasted_dels_after, tasted_dels_before + 1);
	assert!(!world.output.contains("BUG:"), "BYOND complained:\n{}", world.output);
	ok("image inspection does not leak images");

	world.run_to("inside", "/datum/thing/inside", "inside_stop");
	let arguments = world.scope_values("Arguments");
	assert_eq!((value_of(&arguments, "src"), value_of(&arguments, "by")), ("S", "4"));
	let src = world.variable("Arguments", "src");
	let inside = world.children(&src);
	assert_eq!(inside[0], ("type".to_owned(), "/datum/thing/sub".to_owned()));
	assert_eq!(value_of(&inside, "items"), "/list {len = 2}");
	ok("src object expansion");

	let list = world.variable("Locals", "local_list");
	assert_eq!(world.children(&list).iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>(), [
		"10", "20", "30"
	]);
	world.eval("local_list += 40");
	let list = world.variable("Locals", "local_list");
	assert_eq!(list["value"], "/list {len = 4}");
	assert_eq!(world.children(&list)[3], ("[4]".to_owned(), "40".to_owned()));
	ok("list mutation reflected in inspection");

	setting_in_a_caller(&mut world);
	world.resume_through("inside");
	database_query(&mut world);

	duplicate_locals(&mut world);
	duplicate_uninit_and_edges(&mut world);
	duplicate_sleeping(&mut world);
	duplicate_passive_reboot(&mut world);
	world.end();

	duplicate_reload_and_reboot();
}

fn check_agreed(world: &mut World, frame: &Value, name: &str, expected: &str) {
	assert_eq!(world.local(name), expected, "variables view for {}", name);
	assert_eq!(world.evaluate_in(frame, name, "hover")["result"], expected, "hover for {}", name);
	assert_eq!(world.evaluate_in(frame, name, "repl")["result"], expected, "repl for {}", name);
}

fn duplicate_locals(world: &mut World) {
	world.break_on(&[
		"dup_loop_1",
		"dup_loop_2",
		"dup_switch_2",
		"dup_nested",
		"dup_outer_2",
		"dup_catch",
		"dup_after_catch",
		"dup_spawn"
	]);
	world.run("duplicate_locals");

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_loop_1");
	let frame = world.frame_id();
	check_agreed(world, &frame, "i", "1");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_loop_1");
	let frame = world.frame_id();
	check_agreed(world, &frame, "i", "2");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_loop_2");
	let frame = world.frame_id();
	check_agreed(world, &frame, "i", "10");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_loop_2");
	let frame = world.frame_id();
	check_agreed(world, &frame, "i", "11");
	world.resume();
	ok("duplicate sibling loop locals across backward jumps");

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_switch_2");
	let frame = world.frame_id();
	check_agreed(world, &frame, "picked", "\"two\"");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_nested");
	let frame = world.frame_id();
	check_agreed(world, &frame, "outer_dup", "\"outer_1\"");
	check_agreed(world, &frame, "inner_dup", "20");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_outer_2");
	let frame = world.frame_id();
	check_agreed(world, &frame, "outer_dup", "\"outer_2\"");
	world.resume();
	ok("duplicate locals in switch arms and nested siblings");

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_catch");
	let frame = world.frame_id();
	check_agreed(world, &frame, "err", "dup_boom");
	assert_eq!(world.evaluate_in(&frame, "err.name", "hover")["result"], "\"dup_boom\"");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_after_catch");
	let frame = world.frame_id();
	check_agreed(world, &frame, "err", "dup_boom");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_locals", "dup_spawn");
	let frame = world.frame_id();
	check_agreed(world, &frame, "tag", "\"inside_spawn\"");
	world.break_on(&[]);
	world.resume_through("duplicate_locals");
	ok("duplicate locals in catch parameters and spawn bodies");
}

fn duplicate_uninit_and_edges(world: &mut World) {
	world.break_on(&["dup_after_use", "dup_uninit"]);
	world.run("duplicate_uninit");

	world.stop_on("breakpoint", "/sc_duplicate_uninit", "dup_after_use");
	let frame = world.frame_id();
	check_agreed(world, &frame, "slot", "\"first\"");
	let locals_ref = world.scope(&frame, "Locals");
	let set = world.request(
		"setVariable",
		json!({ "variablesReference": locals_ref, "name": "slot", "value": "\"edited_first\"" })
	);
	assert_eq!(set["value"], "\"edited_first\"");
	check_agreed(world, &frame, "slot", "\"edited_first\"");

	let info = world.request("dataBreakpointInfo", json!({ "variablesReference": locals_ref, "name": "slot" }));
	let data_id = info["dataId"].as_str().unwrap().to_owned();
	let watched = world.request("setDataBreakpoints", json!({ "breakpoints": [{ "dataId": data_id }] }));
	assert_eq!(watched["breakpoints"][0]["verified"], true, "{}", watched);
	world.resume();

	world.stop_on("data breakpoint", "/sc_duplicate_uninit", "dup_after_watch");
	let frame = world.frame_id();
	check_agreed(world, &frame, "slot", "\"changed_first\"");
	world.request("setDataBreakpoints", json!({ "breakpoints": [] }));
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_uninit", "dup_uninit");
	let thread = world.thread;
	let top = world.frames(thread)[0].clone();
	let frame = top["id"].clone();
	let reference = u128::from_str_radix(top["instructionPointerReference"].as_str().unwrap().strip_prefix("0x").unwrap(), 16).unwrap();
	let listing = world.request(
		"disassemble",
		json!({ "memoryReference": format!("0x{:020X}", reference & !0xFFFFu128), "instructionOffset": 0, "instructionCount": 1000 })
	);
	let instructions: Vec<&str> = listing["instructions"]
		.as_array()
		.unwrap()
		.iter()
		.filter(|ins| ins["presentationHint"] != "invalid")
		.filter_map(|ins| ins["instruction"].as_str())
		.collect();
	assert!(instructions.iter().any(|text| text.contains("local(2)")), "{:?}", instructions);
	assert!(!instructions.iter().any(|text| text.contains("local(3)")), "{:?}", instructions);
	check_agreed(world, &frame, "slot", "null");
	world.break_on(&[]);
	world.resume_through("duplicate_uninit");
	ok("duplicate local after final use, assignment, data breakpoint, and operand-free uninitialized sibling");

	world.break_on(&["dup_nocode_before", "dup_nocode_after"]);
	world.run("duplicate_nocode_bp");

	world.stop_on("breakpoint", "/sc_duplicate_nocode_bp", "dup_nocode_before");
	let frame = world.frame_id();
	check_agreed(world, &frame, "twin", "\"first\"");
	let locals_ref = world.scope(&frame, "Locals");
	let set = world.request(
		"setVariable",
		json!({ "variablesReference": locals_ref, "name": "twin", "value": "\"edited_before\"" })
	);
	assert_eq!(set["value"], "\"edited_before\"");
	check_agreed(world, &frame, "twin", "\"edited_before\"");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_nocode_bp", "dup_nocode_after");
	let frame = world.frame_id();
	check_agreed(world, &frame, "twin", "\"second\"");
	world.break_on(&[]);
	world.resume_through("duplicate_nocode_bp");
	ok("breakpoint on a no-code line before a duplicate declaration keeps the preceding local");

	world.break_on(&["dup_multiline_cond", "dup_folded_uninit"]);
	world.run("duplicate_folded_and_multiline");

	world.stop_on("breakpoint", "/sc_duplicate_folded_and_multiline", "dup_multiline_cond");
	let frame = world.frame_id();
	check_agreed(world, &frame, "branch", "\"live_first\"");
	world.resume();

	world.stop_on("breakpoint", "/sc_duplicate_folded_and_multiline", "dup_folded_uninit");
	let frame = world.frame_id();
	check_agreed(world, &frame, "branch", "null");
	world.break_on(&[]);
	world.resume_through("duplicate_folded_and_multiline");
	ok("constant-folded dead branches and multiline conditions preserve duplicate local scopes");
}

fn duplicate_sleeping(world: &mut World) {
	world.run_to("duplicate_sleep", "/sc_duplicate_sleep", "dup_sleep_observe");
	let threads = world.threads();
	let sleeper = threads
		.iter()
		.find_map(|(id, name)| name.starts_with("/dup_sleeper  ").then_some(*id))
		.unwrap_or_else(|| panic!("no sleeping /dup_sleeper in {:?}", threads));
	let frame = world.frames(sleeper)[0]["id"].clone();
	let locals = world.scope(&frame, "Locals");
	let locals = named(&world.variables(&locals));
	assert_eq!(value_of(&locals, "nap"), "\"first_nap\"", "{:?}", locals);
	assert_eq!(world.evaluate_in(&frame, "nap", "hover")["result"], "\"first_nap\"");
	assert_eq!(world.evaluate_in(&frame, "nap", "repl")["result"], "\"first_nap\"");
	world.resume_through("duplicate_sleep");
	ok("duplicate local in a sleeping frame at block end");
}

fn duplicate_passive_reboot(world: &mut World) {
	let worlds = world.count("dap: world/New");
	world.run("reboot");
	world.wait_count("dap: world/New", worlds + 1);
	world.run_to("duplicate_uninit", "/sc_duplicate_uninit", "dup_uninit");
	let frame = world.frame_id();
	check_agreed(world, &frame, "slot", "null");
	world.resume_through("duplicate_uninit");
	ok("duplicate locals survive reboot without hot reload");
}

fn duplicate_reload_and_reboot() {
	let dir = super::reloading::copy_of_the_world("dup_locals");
	let mut world = World::launch_in(dir.to_path_buf(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");

	world.run_to("duplicate_reload", "/dup_reload_target", "dup_reload_old");
	let frame = world.frame_id();
	check_agreed(&mut world, &frame, "reordered", "\"old_first\"");

	super::reloading::edit(
		&mut world,
		"stepping.dm",
		"/proc/dup_reload_target(step_flag)\n\tvar/keep = 0\n\tif (step_flag)\n\t\tvar/reordered = \"old_first\"\n\t\tkeep += 1 // \
		 @dup_reload_old\n\tif (step_flag)\n\t\tvar/reordered = \"old_second\"\n\t\tkeep += 1 // @dup_reload_second",
		"/proc/dup_reload_target(step_flag)\n\tvar/added_first = \"new_lead\"\n\tvar/keep = 0\n\tif (step_flag)\n\t\tvar/reordered = \
		 \"new_first\"\n\t\tkeep += 1 // @dup_reload_old\n\tif (step_flag)\n\t\tvar/reordered = \"new_second\"\n\t\tkeep += 1 // @dup_reload_second"
	);
	let frame = world.frame_id();
	check_agreed(&mut world, &frame, "reordered", "\"old_first\"");
	world.resume_through("duplicate_reload");
	ok("paused old invocation keeps its duplicate local scopes across reload");

	world.run_to("duplicate_reload", "/dup_reload_target", "dup_reload_second");
	let frame = world.frame_id();
	check_agreed(&mut world, &frame, "reordered", "\"new_second\"");
	check_agreed(&mut world, &frame, "added_first", "\"new_lead\"");
	world.resume_through("duplicate_reload");

	let worlds = world.count("dap: world/New");
	let restarts = world.output.matches("Reconnected to the world").count();
	world.run("reboot");
	world.wait_count("dap: world/New", worlds + 1);
	world.wait_until("reloaded after reboot", |output| {
		output.matches("Reconnected to the world").count() > restarts
			&& output
				.rsplit("Reconnected to the world")
				.next()
				.is_some_and(|after| after.lines().any(|line| line.starts_with("Hot reload: ") && line.ends_with(" ms")))
	});

	world.run_to("duplicate_reload", "/dup_reload_target", "dup_reload_second");
	let frame = world.frame_id();
	check_agreed(&mut world, &frame, "reordered", "\"new_second\"");
	check_agreed(&mut world, &frame, "added_first", "\"new_lead\"");
	world.resume_through("duplicate_reload");
	ok("reloaded duplicate local scopes survive reboot");

	world.run("duplicate_removed_start");
	world.wait_output("dap: dup removed ready");
	super::reloading::edit(
		&mut world,
		"stepping.dm",
		"/proc/dup_removed_target()\n\tvar/cond = 1\n\tif (cond)\n\t\tvar/slot = \"first\"\n\t\tworld.log << \"dap: dup removed first \
		 [slot]\"\n\tif (cond)\n\t\tvar/slot\n\t\tworld.log << \"dap: dup removed ready\"\n\t\tsleep(100)\n\t\tworld.log << \"dap: dup removed \
		 woke\"\n\n/proc/sc_duplicate_removed_start()\n\tspawn (0)\n\t\tdup_removed_target()",
		"/proc/sc_duplicate_removed_start()\n\treturn 0"
	);
	world.run_to("duplicate_removed_observe", "/sc_duplicate_removed_observe", "dup_removed_observe");
	let threads = world.threads();
	let removed = threads
		.iter()
		.find_map(|(id, name)| name.starts_with("/dup_removed_target  ").then_some(*id))
		.unwrap_or_else(|| panic!("no sleeping /dup_removed_target in {:?}", threads));
	let frame = world.frames(removed)[0]["id"].clone();
	let locals = world.scope(&frame, "Locals");
	let locals = named(&world.variables(&locals));
	assert_eq!(value_of(&locals, "slot"), "null", "{:?}", locals);
	assert_eq!(world.evaluate_in(&frame, "slot", "hover")["result"], "null");
	assert_eq!(world.evaluate_in(&frame, "slot", "repl")["result"], "null");
	world.resume_through("duplicate_removed_observe");
	ok("sleeping frame in a removed proc keeps its duplicate local scopes");

	world.end();
}

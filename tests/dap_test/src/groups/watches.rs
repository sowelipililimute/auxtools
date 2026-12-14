use serde_json::{json, Value};

use crate::{ok, world::World};

fn info(world: &mut World, container: Option<&Value>, name: &str) -> Value {
	let frame = world.frame_id();
	match container {
		Some(container) => world.request("dataBreakpointInfo", json!({ "variablesReference": container, "name": name })),
		None => world.request("dataBreakpointInfo", json!({ "name": name, "frameId": frame }))
	}
}

fn watch(world: &mut World, wanted: &[(&Value, &str, &str)]) -> Vec<Value> {
	let breakpoints: Vec<Value> = wanted
		.iter()
		.map(|(data, condition, hit)| {
			let mut breakpoint = json!({ "dataId": data, "accessType": "write" });
			if !condition.is_empty() {
				breakpoint["condition"] = json!(condition);
			}
			if !hit.is_empty() {
				breakpoint["hitCondition"] = json!(hit);
			}
			breakpoint
		})
		.collect();
	let set = world.request("setDataBreakpoints", json!({ "breakpoints": breakpoints }));
	set["breakpoints"].as_array().unwrap().clone()
}

fn stops(world: &mut World, scenario: &str) -> Vec<(String, String, String, Vec<u64>)> {
	let mut seen = vec![];
	let over = format!("dap: finished {}\n", scenario);
	let finished = world.count(&over);
	world.resume();
	let deadline = std::time::Instant::now() + test_support::dap::TIMEOUT;
	loop {
		if let Some(event) = world.launcher.event_within("stopped", std::time::Duration::from_millis(20)) {
			let frame = world.top_frame();
			let ids = event["body"]["hitBreakpointIds"]
				.as_array()
				.map(|ids| ids.iter().filter_map(Value::as_u64).collect())
				.unwrap_or_default();
			seen.push((
				event["body"]["reason"].as_str().unwrap_or_default().to_owned(),
				format!("{}:{}", frame["name"].as_str().unwrap_or_default(), frame["line"]),
				event["body"]["description"].as_str().unwrap_or_default().to_owned(),
				ids
			));
			world.resume();
		} else if world.count(&over) > finished {
			return seen;
		}
		assert!(std::time::Instant::now() < deadline, "timed out waiting for {}", scenario);
	}
}

fn changed(world: &mut World) -> (u64, bool, String) {
	let event = world.event("breakpoint");
	assert_eq!(event["body"]["reason"], "changed", "{}", event);
	let breakpoint = &event["body"]["breakpoint"];
	(
		breakpoint["id"].as_u64().unwrap(),
		breakpoint["verified"].as_bool().unwrap(),
		breakpoint["message"].as_str().unwrap_or_default().to_owned()
	)
}

fn id(breakpoint: &Value) -> u64 {
	assert_eq!(breakpoint["verified"], true, "it wasn't set: {}", breakpoint);
	breakpoint["id"].as_u64().expect("a breakpoint with no id")
}

fn pointers(world: &mut World) {
	world.run_to("values", "/values", "values_stop");
	let pointer = world.variable("Locals", "pointer");
	assert_eq!((&pointer["value"], &pointer["type"]), (&json!("&whole"), &json!("pointer")));
	let inside = world.variables(&pointer["variablesReference"]);
	assert_eq!(inside.len(), 1, "{:?}", inside);
	assert_eq!(
		(&inside[0]["name"], &inside[0]["value"], &inside[0]["evaluateName"]),
		(&json!("*"), &json!("42"), &json!("*pointer"))
	);
	assert_eq!(world.eval("*pointer"), "42");
	assert_eq!(world.eval("*pointer + 1"), "43");
	ok("pointer expansion and evaluation");

	assert_eq!(world.eval("&named.n"), "&A (/datum/thing).n");
	assert_eq!(world.eval("&whole"), "pointer (target no longer exists)");
	world.resume_through("values");
	ok("pointer lifetime after evaluation");
}

pub fn run() {
	let mut world = World::start();
	let at = world.marks.clone();
	pointers(&mut world);

	world.run_to("watch", "/sc_watch", "watch_start");
	let frame = world.frame_id();
	let locals = world.scope(&frame, "Locals");
	let globals = world.scope(&frame, "Globals");
	let kept = world.variables(&locals).into_iter().find(|v| v["name"] == "kept").unwrap()["variablesReference"].clone();
	let asked = [
		info(&mut world, Some(&locals), "steps"),
		info(&mut world, Some(&globals), "watched_number"),
		info(&mut world, None, "watched_list[2]"),
		info(&mut world, None, "watched_pairs[\"two\"]"),
		info(&mut world, Some(&kept), "name"),
		info(&mut world, None, "kept.n")
	];
	let names: Vec<&str> = asked.iter().map(|a| a["description"].as_str().unwrap()).collect();
	assert_eq!(names, [
		"steps",
		"watched_number",
		"watched_list[2]",
		"watched_pairs[\"two\"]",
		"kept.name",
		"kept.n"
	]);
	for answer in &asked {
		assert!(answer["dataId"].is_string(), "{}", answer);
		assert_eq!(
			(&answer["accessTypes"], &answer["canPersist"]),
			(&json!(["write"]), &json!(false)),
			"{}",
			answer
		);
	}
	ok("supported watch targets");

	let constants = world.variables(&globals).into_iter().find(|v| v["name"] == "(BYOND built-ins)").unwrap()["variablesReference"].clone();
	for (container, name, why) in [
		(None, "src", "select a variable of this value to set a data breakpoint"),
		(Some(&constants), "NORTH", "BYOND built-in constants do not change"),
		(None, "steps + 1", ""),
		(None, "nothing_of_the_kind", "")
	] {
		let answer = info(&mut world, container, name);
		assert!(answer["dataId"].is_string() && answer["description"] == name, "{}: {}", name, answer);
		let set = watch(&mut world, &[(&answer["dataId"], "", "")]);
		let said = set[0]["message"].as_str().unwrap_or_default();
		assert!(
			set[0]["verified"] == false && !said.is_empty() && (why.is_empty() || said == why),
			"{}: {:?}",
			name,
			set
		);
		world.wait_output(&format!("Cannot break when {} changes: {}", name, said));
	}
	ok("invalid watch target diagnostics");

	let wanted: Vec<(&Value, &str, &str)> = asked.iter().map(|a| (&a["dataId"], "", "")).collect();
	let set = watch(&mut world, &wanted);
	let ids: Vec<u64> = set.iter().map(id).collect();
	let (steps, number, list, pair, name, n) = (ids[0], ids[1], ids[2], ids[3], ids[4], ids[5]);

	let seen = stops(&mut world, "watch");
	let stop = |proc: &str, marker: &str, what: &str, id: u64| {
		(
			"data breakpoint".to_owned(),
			format!("{}:{}", proc, at.line(marker)),
			what.to_owned(),
			vec![id]
		)
	};
	assert_eq!(seen, [
		stop("/sc_watch", "watch_call", "steps changed: null → 1", steps),
		stop("/change_number", "change_number_after", "watched_number changed: 1 → 3", number),
		stop("/sc_watch", "watch_pair", "watched_list[2] changed: \"b\" → \"B\"", list),
		stop("/sc_watch", "watch_object", "watched_pairs[\"two\"] changed: 2 → 22", pair),
		stop("/datum/thing/rename", "rename_after", "kept.name changed: \"kept\" → \"renamed\"", name),
		stop("/sc_watch", "watch_sleep", "steps changed: 1 → 11", steps),
		stop("/change_number", "change_number_after", "watched_number changed: 3 → 6", number),
		stop("/sc_watch", "watch_del", "steps changed: 11 → 111", steps)
	]);
	ok("stop after a watched value changes");
	ok("same-value writes do not stop");
	ok("frame watch survives sleep");
	assert!(
		world.output.contains("watched_number changed from 1 to 3\n"),
		"the console didn't say what changed"
	);

	let mut over = vec![changed(&mut world), changed(&mut world), changed(&mut world)];
	over.sort();
	let mut expected = vec![
		(steps, false, "target proc returned".to_owned()),
		(name, false, "target no longer exists".to_owned()),
		(n, false, "target no longer exists".to_owned()),
	];
	expected.sort();
	assert_eq!(over, expected);
	assert!(
		world.output.contains("Data breakpoint ended for steps: target proc returned"),
		"the console didn't say a watch was over"
	);
	ok("watch expiration notifications");

	assert_eq!(world.eval_global("watched_number = 1"), "1");
	assert!(!world.has_event("stopped"), "a value the debugger set paused the world");
	world.run_to("watch", "/sc_watch", "watch_start");
	let again = info(&mut world, None, "steps");
	let set = watch(&mut world, &[(&asked[1]["dataId"], "", ""), (&again["dataId"], "", "== 2")]);
	assert_eq!(id(&set[0]), number, "the watch that was there was set again");
	let steps = id(&set[1]);
	assert_eq!(stops(&mut world, "watch"), [
		stop("/change_number", "change_number_after", "watched_number changed: 1 → 3", number),
		stop("/sc_watch", "watch_sleep", "steps changed: 1 → 11", steps),
		stop("/change_number", "change_number_after", "watched_number changed: 3 → 6", number)
	]);
	assert_eq!(changed(&mut world), (steps, false, "target proc returned".to_owned()));
	ok("debugger writes, retained watches and hit counts");

	world.eval_global("watched_number = 1");
	let anywhere = world.request("dataBreakpointInfo", json!({ "name": "watched_number" }));
	assert_eq!(anywhere["description"], "watched_number");
	let set = watch(&mut world, &[(&anywhere["dataId"], "value > 4 && old == 3", "")]);
	let number = id(&set[0]);
	world.run("watch");
	let stop_now = world.stop();
	assert_eq!(
		(stop_now.reason.as_str(), stop_now.line, &stop_now.hit),
		("data breakpoint", at.line("change_number_after"), &vec![number])
	);
	assert_eq!(world.eval("watched_number"), "6");
	world.resume_through("watch");
	ok("global watch condition bindings");

	world.eval_global("watched_number = 1");
	watch(&mut world, &[(&anywhere["dataId"], "value.len > 0", "")]);
	world.run_through("watch");
	let said = "Data breakpoint on watched_number: condition `value.len > 0` failed: runtime error: Cannot read 3.len. Changes where the condition \
	            fails are skipped.";
	assert_eq!(world.count(said), 1, "expected exactly one diagnostic matching {:?}", said);
	assert_eq!(
		world.count("Changes where the condition fails are skipped."),
		1,
		"diagnostic was reported more than once"
	);
	ok("watch condition errors reported once");

	world.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	world.eval_global("watched_number = 1");
	watch(&mut world, &[(&anywhere["dataId"], "value.len > 0", "")]);
	world.run_through("watch");
	assert!(!world.has_event("stopped"), "data breakpoint condition error paused on evalRuntimes");

	world.eval_global("watched_number = 1");
	let watched = id(&watch(&mut world, &[(&anywhere["dataId"], "", "")])[0]);
	let eval_seq = world.send("evaluate", json!({ "expression": "list()[1]", "context": "repl" }));
	world.stopped("exception");
	let edit_watch = world.try_request(
		"setDataBreakpoints",
		json!({ "breakpoints": [{ "dataId": anywhere["dataId"], "condition": "value > 100" }] })
	);
	assert_eq!(edit_watch["success"], false, "editing watch during eval stop succeeded: {}", edit_watch);
	let clear_watch = world.try_request("setDataBreakpoints", json!({ "breakpoints": [] }));
	assert_eq!(
		clear_watch["success"], false,
		"clearing watch during eval stop succeeded: {}",
		clear_watch
	);
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	world.run("watch");
	let stop_now = world.stop();
	assert_eq!((stop_now.reason.as_str(), &stop_now.hit), ("data breakpoint", &vec![watched]));
	let unchanged = watch(&mut world, &[(&anywhere["dataId"], "", "")]);
	assert_eq!(
		(id(&unchanged[0]), &unchanged[0]["verified"], &unchanged[0]["message"]),
		(watched, &json!(true), &Value::Null)
	);
	watch(&mut world, &[]);
	world.resume_through("watch");

	let eval_seq = world.send("evaluate", json!({ "expression": "list()[1]", "context": "repl" }));
	world.stopped("exception");
	let new_watch = world.try_request("setDataBreakpoints", json!({ "breakpoints": [{ "dataId": anywhere["dataId"] }] }));
	assert_eq!(new_watch["success"], false, "adding watch during eval stop succeeded: {}", new_watch);
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	let retried = watch(&mut world, &[(&anywhere["dataId"], "", "")]);
	assert_eq!((&retried[0]["verified"], &retried[0]["message"]), (&json!(true), &Value::Null));
	watch(&mut world, &[]);
	world.exception_filters(&["runtimes"], &[]);
	ok("watch condition errors do not pause on evalRuntimes and refused watch changes stay clean");

	world.eval_global("watched_number = 1");
	watch(&mut world, &[(&anywhere["dataId"], "", "")]);
	world.run_to("watch", "/sc_watch", "watch_call");
	let stop_now = world.step("next");
	assert_eq!((stop_now.reason.as_str(), stop_now.proc.as_str()), ("data breakpoint", "/change_number"));
	watch(&mut world, &[]);
	world.resume_through("watch");
	world.run_through("watch");
	ok("watch interrupts step and can be removed");

	world.run_to("watch", "/sc_watch", "watch_start");
	let of_this_pause = info(&mut world, None, "steps");
	world.resume_through("watch");
	world.run_to("watch", "/sc_watch", "watch_start");
	let set = watch(&mut world, &[(&of_this_pause["dataId"], "", "")]);
	assert_eq!(set[0]["verified"], false);
	assert_eq!(
		set[0]["message"],
		"This data breakpoint target has expired. Set it again using Break on Value Change."
	);
	watch(&mut world, &[]);
	world.resume_through("watch");
	ok("pause-local watch target expiration");

	world.run_to("watch", "/sc_watch", "watch_start");
	let frame = world.frame_id();
	let locals = world.scope(&frame, "Locals");
	let local = info(&mut world, Some(&locals), "steps");
	let steps = id(&watch(&mut world, &[(&local["dataId"], "", "")])[0]);
	world.resume();
	let stop_now = world.stop();
	assert_eq!((stop_now.reason.as_str(), &stop_now.hit), ("data breakpoint", &vec![steps]));
	let set = watch(&mut world, &[(&local["dataId"], "value > 50", "")]);
	assert_eq!(id(&set[0]), steps);
	assert_eq!(stops(&mut world, "watch"), [stop(
		"/sc_watch",
		"watch_del",
		"steps changed: 11 → 111",
		steps
	)]);
	assert_eq!(changed(&mut world), (steps, false, "target proc returned".to_owned()));
	ok("local watch condition edited at its stop");

	world.eval_global("watched_number = 1");
	let number = id(&watch(&mut world, &[(&anywhere["dataId"], "", "")])[0]);
	let refused = watch(&mut world, &[(&anywhere["dataId"], "", "every other")]);
	assert_eq!(
		(&refused[0]["id"], &refused[0]["verified"]),
		(&json!(number), &json!(false)),
		"{}",
		refused[0]
	);
	assert!(
		refused[0]["message"].as_str().is_some_and(|why| why.starts_with("invalid hit count")),
		"{}",
		refused[0]
	);
	let restored = watch(&mut world, &[(&anywhere["dataId"], "", "")]);
	assert_eq!((id(&restored[0]), &restored[0]["message"]), (number, &Value::Null), "{}", restored[0]);
	world.run("watch");
	let stop_now = world.stop();
	assert_eq!((stop_now.reason.as_str(), &stop_now.hit), ("data breakpoint", &vec![number]));
	watch(&mut world, &[]);
	world.resume_through("watch");
	ok("refused watch edit keeps the watch as it was");

	world.run_to("watch_long", "/sc_watch_long", "watch_long_start");
	let patient = info(&mut world, None, "patient");
	let set = watch(&mut world, &[(&patient["dataId"], "", "")]);
	let patient = id(&set[0]);
	let seen = stops(&mut world, "watch_long");
	assert_eq!(seen.iter().map(|(_, _, what, _)| what.as_str()).collect::<Vec<_>>(), [
		"patient changed: null → 1",
		"patient changed: 1 → 2"
	]);
	assert_eq!(changed(&mut world), (patient, false, "target proc returned".to_owned()));
	ok("frame watches exclude spawned copies");

	world.run_to("watch", "/sc_watch", "watch_start");
	let frame = world.frame_id();
	let globals = world.scope(&frame, "Globals");
	let shown = info(&mut world, Some(&globals), "watched_list");
	let set = watch(&mut world, &[(&anywhere["dataId"], "", ""), (&shown["dataId"], "", "")]);
	let (number, shown) = (id(&set[0]), id(&set[1]));
	assert_eq!(stops(&mut world, "watch").len(), 2);
	world.run("reboot");
	world.wait_count("dap: world/New", 2);
	assert_eq!(
		changed(&mut world),
		(
			shown,
			false,
			"This data breakpoint ended when the world rebooted or restarted. Set it again using Break on Value Change.".to_owned()
		)
	);
	world.wait_output("Reconnected to the world");
	world.run("watch");
	let stop_now = world.stop();
	assert_eq!((stop_now.reason.as_str(), &stop_now.hit), ("data breakpoint", &vec![number]));
	watch(&mut world, &[]);
	world.resume_through("watch");
	assert!(!world.has_event("breakpoint"), "unexpected additional watch update");
	ok("restore only global watches after reboot");
	same_value_writes(&mut world);
	world.end();
}

fn same_value_writes(world: &mut World) {
	let at = world.marks.clone();
	let stop = |marker: &str, what: &str, id: u64| {
		(
			"data breakpoint".to_owned(),
			format!("/sc_watch_same:{}", at.line(marker)),
			what.to_owned(),
			vec![id]
		)
	};

	for (hit, expected_label) in [
		("", "same-value writes skipped on local, global, list, and object"),
		("== 2", "same-value writes do not increment hit counts")
	] {
		world.run_to("watch_same", "/sc_watch_same", "watch_same_start");
		let frame = world.frame_id();
		let locals = world.scope(&frame, "Locals");
		let globals = world.scope(&frame, "Globals");
		let first_ref = world.variables(&locals).into_iter().find(|v| v["name"] == "first_ref").unwrap()["variablesReference"].clone();
		let asked = [
			info(world, Some(&locals), "local_same"),
			info(world, Some(&globals), "watched_same"),
			info(world, None, "watched_same_list[1]"),
			info(world, Some(&first_ref), "other")
		];
		let wanted: Vec<(&Value, &str, &str)> = asked.iter().map(|a| (&a["dataId"], "", hit)).collect();
		let set = watch(world, &wanted);
		let ids: Vec<u64> = set.iter().map(id).collect();
		let (local_same, watched_same, list_entry, object_var) = (ids[0], ids[1], ids[2], ids[3]);

		let seen = stops(world, "watch_same");
		let expected = if hit.is_empty() {
			vec![
				stop("watch_same_local_2", "local_same changed: 1 → 2", local_same),
				stop("watch_same_global_2", "watched_same changed: 1 → 2", watched_same),
				stop("watch_same_list_2", "watched_same_list[1] changed: first → second", list_entry),
				stop("watch_same_object_2", "first_ref.other changed: first → second", object_var),
				stop("watch_same_local_3", "local_same changed: 2 → 3", local_same),
				stop("watch_same_global_3", "watched_same changed: 2 → 3", watched_same),
				stop("watch_same_list_3", "watched_same_list[1] changed: second → first", list_entry),
				stop("watch_same_object_3", "first_ref.other changed: second → first", object_var),
			]
		} else {
			vec![
				stop("watch_same_local_3", "local_same changed: 2 → 3", local_same),
				stop("watch_same_global_3", "watched_same changed: 2 → 3", watched_same),
				stop("watch_same_list_3", "watched_same_list[1] changed: second → first", list_entry),
				stop("watch_same_object_3", "first_ref.other changed: second → first", object_var),
			]
		};
		assert_eq!(seen, expected);
		assert_eq!(changed(world), (local_same, false, "target proc returned".to_owned()));
		watch(world, &[]);
		assert!(!world.has_event("breakpoint"), "unexpected additional watch update");
		ok(expected_label);
	}
}

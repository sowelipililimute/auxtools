use serde_json::json;

use crate::{
	ok,
	world::{host_file, World}
};

fn stopped_on(world: &mut World, message: &str, proc: &str, mark: &str) {
	stopped_on_a(world, false, message, proc, mark);
}

fn stopped_on_a(world: &mut World, caught: bool, message: &str, proc: &str, mark: &str) {
	let kind = if caught { "caught runtime error" } else { "runtime error" };
	let event = world.event("stopped");
	assert_eq!(event["body"]["reason"], "exception", "{}", event);
	assert_eq!(event["body"]["description"], message, "{}", event);
	assert_eq!(event["body"]["text"], kind, "{}", event);
	let info = world.request("exceptionInfo", json!({ "threadId": 0 }));
	assert_eq!(info["exceptionId"], kind, "{}", info);
	assert_eq!(info["description"], message, "{}", info);
	assert_eq!(info["breakMode"], if caught { "always" } else { "unhandled" }, "{}", info);
	assert_eq!(info["details"]["message"], message, "{}", info);
	let frame = world.top_frame();
	assert_eq!(
		(frame["name"].as_str().unwrap(), frame["line"].as_u64().unwrap()),
		(proc, world.marks.line(mark)),
		"the runtime error's frame"
	);
}

pub fn run() {
	while_loading();

	let mut world = World::launch(json!({}));
	world.catch_runtimes(true);
	world.configure();

	world.run("fail_null");
	stopped_on(&mut world, "cannot read from list", "/fail_null", "fail_null");
	ok("runtime stop message and location");

	let names: Vec<String> = world.frames(0).iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect();
	assert_eq!(names[..3], ["/fail_null", "/fail_deep", "/sc_fail_null"]);
	assert_eq!(world.local("L"), "null");
	assert_eq!(world.eval("isnull(L)"), "1");
	ok("inspection at runtime stops");

	let info = world.request("exceptionInfo", json!({ "threadId": 0 }));
	let trace: Vec<&str> = info["details"]["stackTrace"].as_str().unwrap().lines().collect();
	assert_eq!(trace[0], format!("/fail_null (errors.dm:{})", world.marks.line("fail_null")));
	assert_eq!(trace[1], format!("/fail_deep (errors.dm:{})", world.marks.line("fail_deep")));
	assert!(trace[2].starts_with("/sc_fail_null (errors.dm:"), "{:?}", trace);
	ok("runtime exception call stack");

	let after = world.count("dap: after the failure");
	world.resume_through("fail_null");
	assert_eq!(world.count("dap: after the failure"), after + 1);
	assert!(
		world.output.contains("runtime error: cannot read from list"),
		"the world didn't log the error"
	);
	ok("resume and log after runtime error");

	for (scenario, message, proc, mark) in [
		("fail_index", "list index out of bounds", "/fail_index", "fail_index"),
		("fail_divide", "Division by zero", "/fail_divide", "fail_divide"),
		("fail_crash", "crashed on purpose", "/fail_crash", "fail_crash")
	] {
		world.run(scenario);
		stopped_on(&mut world, message, proc, mark);
		world.resume_through(scenario);
	}
	ok("index, division and CRASH errors");

	world.run("fail_spawned");
	stopped_on(&mut world, "cannot read from list", "/fail_null", "fail_null");
	let names: Vec<String> = world.frames(0).iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect();
	assert_eq!(names, ["/fail_null", "/sc_fail_spawned"]);
	world.resume_through("fail_spawned");
	ok("runtime error in spawned code");

	world.run("fail_twice");
	stopped_on(&mut world, "Division by zero", "/fail_divide", "fail_divide");
	world.resume();
	stopped_on(&mut world, "list index out of bounds", "/fail_index", "fail_index");
	world.resume_through("fail_twice");
	ok("consecutive runtime errors");

	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.frame_id();
	let got = world.request("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "watch" }));
	assert_eq!(got["result"], "null", "evaluate gave {}", got);
	let line = world.marks.line("fail_null");
	world.wait_output(&format!(
		"the evaluation continued after a runtime error in a called proc: cannot read from list\n  in /fail_null  errors.dm:{}\n  called by the \
		 expression",
		line
	));
	let why = world.refused("evaluate", json!({ "expression": "list()[1]", "frameId": frame, "context": "watch" }));
	assert_eq!(why, "runtime error: list index out of bounds");
	assert!(!world.has_event("stopped"), "an expression's runtime error stopped the world again");
	assert_eq!(world.eval("x"), "3");
	let arguments = world.scope(&frame, "Arguments");
	let reported = world.count("runtime error in a called proc");
	let now = world.request(
		"setVariable",
		json!({ "variablesReference": arguments, "name": "x", "value": "fail_null()" })
	);
	assert_eq!(now["value"], "null", "setVariable gave {}", now);
	world.wait_count("runtime error in a called proc", reported + 1);
	world.request("setVariable", json!({ "variablesReference": arguments, "name": "x", "value": "3" }));
	world.resume_through("middle");
	ok("evaluation errors do not stop recursively");

	world.catch_runtimes(false);
	let logged = world.count("runtime error: cannot read from list");
	world.run_through("fail_null");
	assert_eq!(world.count("runtime error: cannot read from list"), logged + 1);
	ok("disabled runtime filter still logs errors");

	world.catch_runtimes(true);
	world.run("fail_divide");
	stopped_on(&mut world, "Division by zero", "/fail_divide", "fail_divide");
	world.resume_through("fail_divide");
	ok("re-enable runtime filter");

	caught_and_thrown(&mut world);
	steps_from_a_stop(&mut world);
	conditions(&mut world);
	evaluation_runtimes(&mut world);
	world.end();
}

fn evaluation_runtimes(world: &mut World) {
	world.exception_filters(&["runtimes", "evalRuntimes"], &[]);

	world.run_to("middle", "/leaf", "leaf_1");
	let outer_frame = world.frame_id();
	let outer_thread = world.thread;
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "fail_deep()", "frameId": outer_frame, "context": "repl" })
	);
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	let eval_thread = world.thread;
	let eval_frames = world.frames(eval_thread);
	let names: Vec<String> = eval_frames.iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect();
	assert_eq!(names, ["/fail_null", "/fail_deep", "(evaluation)"]);
	let eval_stub = eval_frames[2].clone();
	assert!(eval_stub["source"].is_null(), "stub frame had a source: {}", eval_stub);
	assert_eq!(eval_stub["line"], 0, "stub frame had a line: {}", eval_stub);
	assert_eq!(world.local("L"), "null");
	let info = world.request("exceptionInfo", json!({ "threadId": eval_thread }));
	let trace: Vec<&str> = info["details"]["stackTrace"].as_str().unwrap().lines().collect();
	assert_eq!(trace, [
		format!("/fail_null (errors.dm:{})", world.marks.line("fail_null")),
		format!("/fail_deep (errors.dm:{})", world.marks.line("fail_deep")),
		"(evaluation)".to_owned()
	]);
	let callee_before = world.count("the evaluation continued after a runtime error in a called proc");
	let continue_seq = world.send("continue", json!({ "threadId": eval_thread }));
	let messages = world.collect_messages_until(|seen| {
		seen.iter().any(|m| m["type"] == "response" && m["request_seq"] == continue_seq)
			&& seen.iter().any(|m| m["type"] == "response" && m["request_seq"] == eval_seq)
			&& seen.iter().any(|m| m["type"] == "event" && m["event"] == "stopped")
	});
	let continue_at = messages
		.iter()
		.position(|m| m["type"] == "response" && m["request_seq"] == continue_seq)
		.unwrap();
	let eval_at = messages
		.iter()
		.position(|m| m["type"] == "response" && m["request_seq"] == eval_seq)
		.unwrap();
	let stopped_at = messages.iter().position(|m| m["type"] == "event" && m["event"] == "stopped").unwrap();
	assert!(continue_at < eval_at, "continue response did not precede evaluate reply: {:?}", messages);
	assert!(
		eval_at < stopped_at,
		"evaluate reply did not precede restored stopped event: {:?}",
		messages
	);
	assert_eq!(messages[continue_at]["success"], true, "{}", messages[continue_at]);
	let eval_reply = &messages[eval_at];
	assert_eq!(eval_reply["success"], true, "fail_deep() reply: {}", eval_reply);
	assert_eq!(eval_reply["body"]["result"], "1", "fail_deep() reply: {}", eval_reply);
	world.wait_count("the evaluation continued after a runtime error in a called proc", callee_before + 1);
	let restored = &messages[stopped_at];
	assert_eq!(restored["body"]["reason"], "breakpoint", "{}", restored);
	assert_eq!(restored["body"]["threadId"], outer_thread, "{}", restored);
	assert_eq!(world.top_frame()["name"], "/leaf");
	assert_eq!(world.argument("x"), "3");
	ok("evaluation runtime stop inspects called proc and restores outer pause");

	let outer_frame = world.frame_id();
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "list()[1]", "frameId": outer_frame, "context": "repl" })
	);
	let stopped = world.stopped("exception");
	assert_eq!(stopped["body"]["description"], "list index out of bounds", "{}", stopped);
	let eval_thread = world.thread;
	let frames = world.frames(eval_thread);
	assert_eq!(frames.len(), 1, "{:?}", frames);
	assert_eq!(frames[0]["name"], "(evaluation)");
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	assert_eq!(eval_reply["message"], "runtime error: list index out of bounds");
	world.stopped("breakpoint");
	assert_eq!(world.top_frame()["name"], "/leaf");
	ok("direct expression runtime stop returns original error");

	let outer_frame = world.frame_id();
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "var/zero = 0\n. = 77\nreturn x / zero", "frameId": outer_frame, "context": "repl" })
	);
	let stopped = world.stopped("exception");
	assert_eq!(stopped["body"]["description"], "Division by zero", "{}", stopped);
	assert_eq!(world.local("zero"), "0");
	assert_eq!(world.argument("x"), "3");
	let stub_frame = world.frame_id();
	let hover_args = world.request("evaluate", json!({ "expression": "args[1]", "frameId": stub_frame, "context": "hover" }));
	assert_eq!(hover_args["result"], "3", "stub hover args[1]: {}", hover_args);
	let hover_dot = world.request("evaluate", json!({ "expression": ".", "frameId": stub_frame, "context": "hover" }));
	assert_eq!(hover_dot["result"], "77", "stub hover dot: {}", hover_dot);
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	assert_eq!(eval_reply["message"], "runtime error: Division by zero");
	world.stopped("breakpoint");
	ok("multiline evaluation runtime stop inspects locals, labeled parameters, args, and dot");

	let outer_frame = world.frame_id();
	assert_eq!(world.evaluate(&outer_frame, "fail_caught()"), "\"caught cannot read from list\"");
	assert!(!world.has_event("stopped"), "caught error in evaluation stopped");

	let callee_before = world.count("the evaluation continued after a runtime error in a called proc");
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "fail_null() + fail_index()", "frameId": outer_frame, "context": "repl" })
	);
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], true, "{}", eval_reply);
	world.wait_count("the evaluation continued after a runtime error in a called proc", callee_before + 2);
	world.stopped("breakpoint");
	assert!(!world.has_event("stopped"), "second callee error paused again");
	ok("caught errors ignored and multiple callee errors stop once");

	world.exception_filters(&["runtimes"], &[("evalRuntimes", "bounds")]);
	let outer_frame = world.frame_id();
	assert_eq!(world.evaluate(&outer_frame, "fail_null()"), "null");
	assert!(!world.has_event("stopped"), "unmatched message filter stopped");
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "fail_index()", "frameId": outer_frame, "context": "repl" })
	);
	stopped_on(world, "list index out of bounds", "/fail_index", "fail_index");
	world.resume();
	assert_eq!(world.response_for(eval_seq)["success"], true);
	world.stopped("breakpoint");

	world.exception_filters(&["runtimes"], &[("evalRuntimes", "!bounds")]);
	let outer_frame = world.frame_id();
	assert_eq!(world.evaluate(&outer_frame, "fail_index()"), "null");
	assert!(!world.has_event("stopped"), "excluded message filter stopped");
	let eval_seq = world.send(
		"evaluate",
		json!({ "expression": "fail_divide()", "frameId": outer_frame, "context": "repl" })
	);
	stopped_on(world, "Division by zero", "/fail_divide", "fail_divide");
	world.resume();
	assert_eq!(world.response_for(eval_seq)["success"], true);
	world.stopped("breakpoint");
	ok("evaluation runtime message filters");

	world.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	world.resume_through("middle");

	let eval_seq = world.send("evaluate", json!({ "expression": "fail_deep()", "context": "repl" }));
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	assert_eq!(world.local("L"), "null");
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], true, "{}", eval_reply);
	assert!(!world.has_event("stopped"), "running-world eval emitted outer stop");
	world.run_through("plain");
	ok("running-world evaluation runtime stop without outer pause");

	world.run_to("caught", "/caught_inside", "caught_stop");
	let frame = world.frame_id();
	let eval_seq = world.send("evaluate", json!({ "expression": "text + 1", "frameId": frame, "context": "repl" }));
	let stopped = world.stopped("exception");
	assert!(
		stopped["body"]["description"].as_str().unwrap_or_default().starts_with("type mismatch"),
		"{}",
		stopped
	);
	world.resume();
	let eval_reply = world.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	assert!(
		eval_reply["message"]
			.as_str()
			.unwrap_or_default()
			.starts_with("runtime error: type mismatch"),
		"{}",
		eval_reply
	);
	world.stopped("breakpoint");
	world.resume_through("caught");
	assert!(
		world.output.contains("dap: caught_inside gave a\n") && !world.output.contains("dap: sc_caught caught"),
		"evaluation runtime stop altered enclosing try:\n{}",
		world.output
	);
	ok("evaluation runtime stop inside enclosing paused try");

	world.exception_filters(&["runtimes"], &[]);
}

fn caught_and_thrown(world: &mut World) {
	let said = world.count("dap: caught cannot read from list");
	world.run_through("fail_caught");
	world.run_through("fail_caught_here");
	world.run_through("throw_caught");
	assert_eq!(world.count("dap: caught cannot read from list"), said + 1);
	ok("caught errors ignored by default");

	world.run("fail_throw");
	stopped_on(world, "thrown on purpose", "/fail_throw", "fail_throw");
	let logged = world.count("runtime error: thrown on purpose");
	world.resume_through("fail_throw");
	assert_eq!(world.count("runtime error: thrown on purpose"), logged + 1);
	world.run("throw_text");
	stopped_on(world, "just text", "/sc_throw_text", "throw_text");
	world.resume_through("throw_text");
	ok("uncaught throw stops with its value");

	world.exception_filters(&["runtimes", "caught"], &[]);
	world.run("fail_caught");
	stopped_on_a(world, true, "cannot read from list", "/fail_null", "fail_null");
	let names: Vec<String> = world.frames(0).iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect();
	assert_eq!(names[..2], ["/fail_null", "/fail_caught"]);
	world.resume_through("fail_caught");
	world.run("fail_caught_here");
	stopped_on_a(world, true, "cannot read from list", "/fail_caught_here", "fail_caught_here");
	world.resume_through("fail_caught_here");
	world.run("throw_caught");
	stopped_on_a(world, true, "thrown and caught", "/throw_caught", "throw_caught");
	world.resume_through("throw_caught");
	world.run("fail_null");
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	world.resume_through("fail_null");
	ok("caught errors and throws filter");

	world.exception_filters(&["caught"], &[]);
	world.run_through("fail_null");
	world.run_through("fail_throw");
	world.run("fail_caught");
	stopped_on_a(world, true, "cannot read from list", "/fail_null", "fail_null");
	world.resume_through("fail_caught");
	ok("caught-only filter");
	world.exception_filters(&["runtimes"], &[]);
}

fn steps_from_a_stop(world: &mut World) {
	world.run("fail_null");
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	world.step_on("next", "/fail_deep", "fail_deep");
	world.step_on("next", "/sc_fail_null", "sc_fail_null");
	world.step_on("next", "/sc_fail_null", "after_failure");
	world.resume_through("fail_null");

	world.exception_filters(&["runtimes", "caught"], &[]);
	world.run("fail_caught_here");
	stopped_on_a(world, true, "cannot read from list", "/fail_caught_here", "fail_caught_here");
	world.step_on("next", "/fail_caught_here", "caught_here_catch");
	world.resume_through("fail_caught_here");

	world.run("fail_caught");
	stopped_on_a(world, true, "cannot read from list", "/fail_null", "fail_null");
	world.step_on("stepOut", "/fail_caught", "caught_call");
	world.resume_through("fail_caught");
	world.exception_filters(&["runtimes"], &[]);
	ok("stepping after runtime errors");
}

fn conditions(world: &mut World) {
	world.exception_filters(&[], &[("runtimes", "!division, !thrown")]);
	world.run_through("fail_divide");
	world.run_through("fail_throw");
	world.run("fail_index");
	stopped_on(world, "list index out of bounds", "/fail_index", "fail_index");
	world.resume_through("fail_index");
	ok("case-insensitive error exclusions");

	world.exception_filters(&[], &[("runtimes", "bounds, Division")]);
	world.run_through("fail_null");
	world.run("fail_index");
	stopped_on(world, "list index out of bounds", "/fail_index", "fail_index");
	world.resume_through("fail_index");
	world.run("fail_divide");
	stopped_on(world, "Division by zero", "/fail_divide", "fail_divide");
	world.resume_through("fail_divide");
	ok("error inclusion alternatives");

	world.exception_filters(&["runtimes"], &[("caught", "thrown")]);
	world.run_through("fail_caught");
	world.run("throw_caught");
	stopped_on_a(world, true, "thrown and caught", "/throw_caught", "throw_caught");
	world.resume_through("throw_caught");
	world.run("fail_null");
	stopped_on(world, "cannot read from list", "/fail_null", "fail_null");
	world.resume_through("fail_null");
	ok("independent error filter conditions");
	world.exception_filters(&["runtimes"], &[]);
}

fn while_loading() {
	let flag = host_file("fail_early");
	std::fs::write(&flag, "yes").unwrap();
	let mut world = World::launch(json!({}));
	world.request("configurationDone", json!({}));
	stopped_on(&mut world, "cannot read from list", "/early_value", "early_failure");
	std::fs::remove_file(&flag).unwrap();
	world.resume();
	world.wait_output("dap: world/New");
	world.run_through("plain");
	ok("runtime filter enabled by default at load");
	world.end();
}

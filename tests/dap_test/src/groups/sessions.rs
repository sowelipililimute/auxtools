use serde_json::json;
use test_support::cli;

use crate::{ok, world::World};

pub fn run() {
	let mut a = World::start();
	let pid = cli::listed_world("dap_test_host.dmb");
	let mut b = World::attach(pid);
	b.catch_runtimes(false);

	a.break_on(&["leaf_1"]);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	ok("breakpoint pause reaches both sessions");

	assert_eq!(b.eval("x"), "3");
	assert_eq!(b.eval("x = 4"), "4");
	assert_eq!(a.argument("x"), "4");
	ok("shared inspection and assignments");

	b.resume();
	a.event("continued");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	a.resume();
	b.event("continued");
	a.finish("middle");
	ok("resume events reach other sessions");

	b.break_on(&["middle_3"]);
	a.run("middle");
	for (proc, mark) in [("/leaf", "leaf_1"), ("/leaf", "leaf_1"), ("/middle", "middle_3")] {
		a.stop_on("breakpoint", proc, mark);
		b.stop_on("breakpoint", proc, mark);
		a.resume();
		b.event("continued");
	}
	a.finish("middle");
	a.break_on(&[]);
	a.run("middle");
	a.stop_on("breakpoint", "/middle", "middle_3");
	b.stop_on("breakpoint", "/middle", "middle_3");
	b.resume();
	a.event("continued");
	a.finish("middle");
	b.break_on(&[]);
	a.run_through("middle");
	ok("independent session breakpoints");

	a.break_if(&[("leaf_1", "x == 3")]);
	b.break_if(&[("leaf_1", "x == 8")]);
	a.run("middle");
	for x in ["3", "8"] {
		a.stop_on("breakpoint", "/leaf", "leaf_1");
		b.stop_on("breakpoint", "/leaf", "leaf_1");
		assert_eq!(a.argument("x"), x);
		a.resume();
		b.event("continued");
	}
	a.finish("middle");
	b.break_on(&[]);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	assert_eq!(a.argument("x"), "3");
	a.resume();
	a.finish("middle");
	assert!(!a.has_event("stopped"), "the cleared session's condition still stops the world");
	b.event("continued");
	ok("independent conditions at one location");

	a.break_on(&["middle_1"]);
	a.run("middle");
	a.stop_on("breakpoint", "/middle", "middle_1");
	b.stop_on("breakpoint", "/middle", "middle_1");
	a.break_on(&[]);
	a.step_on("stepIn", "/leaf", "leaf_1");
	b.event("continued");
	b.stop_on("step", "/leaf", "leaf_1");
	ok("step events reach both sessions");

	let mut c = World::attach(pid);
	c.catch_runtimes(false);
	c.stop_on("step", "/leaf", "leaf_1");
	assert_eq!(c.argument("x"), "3");
	c.resume();
	a.event("continued");
	b.event("continued");
	a.finish("middle");
	ok("attach to an existing pause");

	a.catch_runtimes(true);
	a.run("fail_null");
	for session in [&mut a, &mut b, &mut c] {
		let stopped = session.stopped("exception");
		assert_eq!(stopped["body"]["description"], "cannot read from list");
	}
	b.resume();
	a.finish("fail_null");
	a.catch_runtimes(false);
	a.run_through("fail_null");
	ok("any session can request runtime stops");

	b.break_on(&["leaf_1"]);
	c.break_on(&["middle_3"]);
	a.run("middle");
	for session in [&mut a, &mut b, &mut c] {
		session.stop_on("breakpoint", "/leaf", "leaf_1");
	}
	a.drop_events("continued");
	c.drop_events("continued");
	b.end();
	assert_eq!(c.eval("x"), "3");
	assert_eq!(a.frames(0).len(), 4);
	assert!(
		!a.has_event("continued") && !c.has_event("continued"),
		"the world carried on when one session left"
	);
	ok("remaining debugger retains pause");

	a.resume();
	c.event("continued");
	a.stop_on("breakpoint", "/middle", "middle_3");
	c.stop_on("breakpoint", "/middle", "middle_3");
	a.resume_through("middle");
	ok("disconnect removes owned breakpoints");

	c.launcher.child.kill().unwrap();
	c.launcher.child.wait().unwrap();
	for _ in 0..3 {
		a.eval_global("ticks");
	}
	a.run_through("middle");
	ok("killed launcher loses breakpoints");
	a.end();

	last_one_leaves();
}

fn last_one_leaves() {
	let mut runner = World::launch(json!({ "noDebug": true }));
	runner.configure();
	let pid = cli::listed_world("dap_test_host.dmb");

	let mut session = World::attach(pid);
	session.request("pause", json!({ "threadId": 0 }));
	session.stopped("pause");
	assert!(!runner.has_event("stopped"), "noDebug session received a stop event");
	session.end();
	runner.run_through("plain");
	ok("last debugger disconnect resumes");

	let mut session = World::attach(pid);
	session.request("pause", json!({ "threadId": 0 }));
	session.stopped("pause");
	session.launcher.child.kill().unwrap();
	session.launcher.child.wait().unwrap();
	runner.run_through("plain");
	ok("last debugger death resumes");

	let mut first = World::attach(pid);
	let mut second = World::attach(pid);
	first.request("pause", json!({ "threadId": 0 }));
	first.stopped("pause");
	second.stopped("pause");
	second.end();
	assert!(!first.frames(0).is_empty());
	assert!(!first.has_event("continued"), "world resumed while a debugging session remained");
	first.end();
	runner.run_through("plain");
	ok("pause retained until all debuggers leave");

	let mut session = World::attach(pid);
	session.break_on(&["plain_1"]);
	runner.run("plain");
	session.stop_on("breakpoint", "/sc_plain", "plain_1");
	session.resume();
	runner.finish("plain");
	session.end();
	runner.run_through("plain");
	ok("attach to a noDebug launch");
	runner.end();

	eval_stop_lifecycle();
}

fn eval_stop_lifecycle() {
	let mut a = World::start();
	a.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	let pid = cli::listed_world("dap_test_host.dmb");
	let mut b = World::attach(pid);
	b.catch_runtimes(false);

	a.break_on(&["leaf_1"]);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");

	let frame = a.frame_id();
	let eval_seq = a.send(
		"evaluate",
		json!({ "expression": "x = 99\nreturn fail_null()", "frameId": frame, "context": "repl" })
	);
	let stopped = a.stopped("exception");
	assert_eq!(stopped["body"]["description"], "cannot read from list", "{}", stopped);
	assert!(!b.has_event("stopped"), "second session inherited evaluation stop");

	let eval_thread = a.thread;
	for step in ["next", "stepIn", "stepOut"] {
		let why = a.refused(step, json!({ "threadId": eval_thread }));
		assert!(why.contains("Continue or abandon"), "{} said {:?}", step, why);
	}
	assert_eq!(a.local("L"), "null");
	let eval_frame = a.frame_id();
	let nested_why = a.refused("evaluate", json!({ "expression": "1 + 1", "frameId": eval_frame, "context": "repl" }));
	assert!(nested_why.contains("Continue or abandon"), "nested eval said {:?}", nested_why);
	let watch_abandon = a.refused("evaluate", json!({ "expression": "#abandon", "frameId": eval_frame, "context": "watch" }));
	assert!(watch_abandon.contains("Continue or abandon"), "watch #abandon said {:?}", watch_abandon);
	assert_eq!(a.local("L"), "null");
	let leaf_file = a.marks.place("leaf_1").0;
	let clear_bp = a.try_request("setBreakpoints", json!({ "source": { "path": leaf_file }, "breakpoints": [] }));
	assert_eq!(clear_bp["success"], false, "clearing breakpoint during eval stop succeeded: {}", clear_bp);
	let (fail_file, fail_line) = a.marks.place("fail_deep");
	let new_bp = a.try_request(
		"setBreakpoints",
		json!({ "source": { "path": fail_file }, "breakpoints": [{ "line": fail_line }] })
	);
	assert_eq!(new_bp["success"], false, "adding breakpoint during eval stop succeeded: {}", new_bp);
	let b_thread = b.thread;
	let b_resume = b.refused("continue", json!({ "threadId": b_thread }));
	assert!(
		b_resume.contains("evaluation runtime error"),
		"second session continue said {:?}",
		b_resume
	);
	let cli_continue = cli::auxtools(["continue", "--pid", &pid.to_string()]).output().unwrap();
	assert!(
		!cli_continue.status.success(),
		"CLI continue succeeded during eval stop: {}",
		String::from_utf8_lossy(&cli_continue.stdout)
	);
	assert!(
		String::from_utf8_lossy(&cli_continue.stderr).contains("evaluation runtime error"),
		"CLI continue stderr: {}",
		String::from_utf8_lossy(&cli_continue.stderr)
	);
	ok("step rejection, watch #abandon, breakpoint refusal, and CLI continue refusal during eval stop");

	a.request("cancel", json!({ "requestId": eval_seq }));
	let canceled = a.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert_eq!(canceled["message"], "evaluation canceled");
	a.stopped("breakpoint");
	assert_eq!(a.top_frame()["name"], "/leaf");
	assert_eq!(a.argument("x"), "3", "abandon wrote back mutated parameter");
	ok("cancel abandons evaluation stop without parameter writeback");

	let frame = a.frame_id();
	let eval_seq = a.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	a.stopped("exception");
	let abandoned = a.request("evaluate", json!({ "expression": "#abandon", "context": "repl" }));
	assert_eq!(abandoned["result"], "Evaluation abandoned");
	let canceled = a.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert_eq!(canceled["message"], "evaluation canceled");
	a.stopped("breakpoint");
	assert_eq!(a.top_frame()["name"], "/leaf");
	ok("#abandon console command leaves evaluation stop");

	a.resume();
	b.event("continued");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	a.break_on(&[]);
	a.resume();
	b.event("continued");
	a.finish("middle");
	ok("refused breakpoint removal preserved live breakpoint after evaluation stop");

	a.run("fail_null");
	a.stopped("exception");
	b.stopped("exception");
	let frame = a.frame_id();
	let eval_seq = a.send("evaluate", json!({ "expression": "list()[1]", "frameId": frame, "context": "repl" }));
	a.stopped("exception");
	let inner_thread = a.thread;
	let inner_info = a.request("exceptionInfo", json!({ "threadId": inner_thread }));
	assert_eq!(inner_info["description"], "list index out of bounds", "{}", inner_info);
	a.resume();
	let eval_reply = a.response_for(eval_seq);
	assert_eq!(eval_reply["success"], false, "{}", eval_reply);
	assert_eq!(eval_reply["message"], "runtime error: list index out of bounds");
	let restored = a.stopped("exception");
	assert_eq!(restored["body"]["description"], "cannot read from list", "{}", restored);
	let outer_thread = a.thread;
	let outer_info = a.request("exceptionInfo", json!({ "threadId": outer_thread }));
	assert_eq!(outer_info["description"], "cannot read from list", "{}", outer_info);
	a.resume();
	b.event("continued");
	a.finish("fail_null");
	ok("restored outer exception information after evaluation stop");

	let mut c = World::attach(pid);
	c.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	a.break_on(&["leaf_1"]);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	c.stop_on("breakpoint", "/leaf", "leaf_1");
	let b_frame = b.frame_id();
	let frame = c.frame_id();
	let _eval_seq = c.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	c.stopped("exception");
	c.end();
	let deadline = std::time::Instant::now() + test_support::dap::TIMEOUT;
	loop {
		let reply = b.try_request("evaluate", json!({ "expression": "x", "frameId": b_frame, "context": "repl" }));
		if reply["success"] == true {
			assert_eq!(reply["body"]["result"], "3");
			break;
		}
		assert!(std::time::Instant::now() < deadline, "b never recovered after c disconnected: {}", reply);
		std::thread::sleep(std::time::Duration::from_millis(20));
	}
	assert!(!a.has_event("continued") && !b.has_event("continued"));
	a.break_on(&[]);
	a.resume();
	b.event("continued");
	a.finish("middle");
	ok("owner disconnect during evaluation stop restores outer pause for other sessions");

	b.end();
	a.end();
}

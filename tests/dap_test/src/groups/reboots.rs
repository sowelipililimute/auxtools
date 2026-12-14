use serde_json::{json, Value};
use test_support::{cli, process};

use crate::{ok, world::World};

fn rebooted(world: &mut World, worlds: usize) {
	world.wait_count("dap: world/New", worlds);
	world.wait_count("Reconnected to the world", worlds - 1);
}

fn told_after_reboot() {
	let dir = super::reloading::copy_of_the_world("reboots");
	let mut world = World::launch_in(dir.to_path_buf(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");
	let mut set = world.function_breakpoints(&["/proc/sc_added", "/proc/sc_never"]);
	let (set, never) = (set.remove(0), set.remove(0));
	assert_eq!(set["verified"], false, "{}", set);
	super::reloading::edit(
		&mut world,
		"stepping.dm",
		"/proc/leaf(x)\n",
		"/proc/sc_added()\n\treturn 1 // @added_1\n\n/proc/leaf(x)\n"
	);

	world.run("reboot");
	rebooted(&mut world, 2);
	world.has_event("breakpoint");
	let told_of_never: Vec<Value> = (world.events.iter())
		.filter(|event| event["event"] == "breakpoint" && event["body"]["breakpoint"]["id"] == never["id"])
		.map(|event| event["body"]["breakpoint"].clone())
		.collect();
	assert!(
		told_of_never.iter().all(|told| told["message"] == never["message"]),
		"a breakpoint on a missing proc was told {:?}, not only {}",
		told_of_never,
		never["message"]
	);
	world.events.retain(|event| event["body"]["breakpoint"]["id"] != never["id"]);
	let told = world.event("breakpoint")["body"]["breakpoint"].clone();
	let line = world.marks.line("added_1");
	assert_eq!(
		(&told["id"], &told["verified"], &told["line"]),
		(&set["id"], &json!(true), &json!(line)),
		"{}",
		told
	);
	world.run("added");
	world.stop_on("breakpoint", "/sc_added", "added_1");
	world.function_breakpoints(&[]);
	world.resume_through("added");
	ok("breakpoint verification after reboot");
	world.end();
}

fn ended_by_the_debuggers_dm() {
	let dir = super::reloading::copy_of_the_world("ended_by_dm");
	let mut world = World::launch_in(dir.to_path_buf(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");
	let deleted = |world: &World| world.count("dap: rebooting from Del");

	world.break_on(&["hold_rebooter"]);
	world.run("hold_rebooter");
	world.stop_on("breakpoint", "/sc_hold_rebooter", "hold_rebooter");
	assert_eq!(world.local("held"), "/datum/reboots_when_deleted");
	let frame = world.frame_id();
	let locals = world.scope(&frame, "Locals");
	let set = world.request("setVariable", json!({ "variablesReference": locals, "name": "held", "value": "null" }));
	assert_eq!(set["value"], "null", "{}", set);
	let frame = world.frame_id();
	assert_eq!(world.evaluate(&frame, "say_still_paused()"), "null");
	world.wait_output("dap: still paused");
	assert_eq!(deleted(&world), 0, "the datum was deleted while paused");
	world.resume();
	rebooted(&mut world, 2);
	assert_eq!(deleted(&world), 1);
	ok("reboot from a variable write once paused code resumes");

	world.run("hold_rebooter");
	world.stop_on("breakpoint", "/sc_hold_rebooter", "hold_rebooter");
	let frame = world.frame_id();
	let made = world.evaluate(&frame, "new /datum/reboots_when_deleted");
	assert_eq!(made, "/datum/reboots_when_deleted");
	world.break_on(&[]);
	world.resume();
	rebooted(&mut world, 3);
	assert_eq!(deleted(&world), 3);
	ok("reboot from values the debugger drops when a pause ends");

	assert_eq!(world.eval_global("new /datum/reboots_when_deleted"), "/datum/reboots_when_deleted");
	rebooted(&mut world, 4);
	assert_eq!(deleted(&world), 4);
	ok("reboot from an evaluated value the debugger drops");

	let why = world.refused(
		"evaluate",
		json!({ "expression": "#in-list /mob/rebooting_chooser/verb/choose choice", "context": "repl" })
	);
	assert_eq!(why, "the world disconnected");
	rebooted(&mut world, 5);
	assert_eq!(world.count("dap: rebooting from an in list"), 1);
	ok("reboot from an `in` list the debugger reads");

	world.marks.edit(
		"main.dm",
		"var/scenario\n",
		"var/scenario\nvar/rebooted_by_reload = reboot_once()\nvar/after_the_reboot = second_initializer()\n"
	);
	rebooted(&mut world, 6);
	world.wait_until("the reload after the reboot", |output| {
		output
			.rsplit("Reconnected to the world")
			.next()
			.is_some_and(|after| after.contains("Hot reload: "))
	});
	assert_eq!(world.count("dap: rebooting from an initializer"), 1);
	assert_eq!(world.eval_global("rebooted_by_reload"), "1");
	assert_eq!(world.eval_global("after_the_reboot"), "2");
	assert_eq!(
		world.count("dap: second initializer"),
		1,
		"an initializer ran in the world that had ended"
	);
	ok("reboot from a hot reload initializer");

	world.break_on(&["leaf_1"]);
	world.run("middle");
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.break_on(&[]);
	world.resume_through("middle");
	assert_eq!(world.count("bad instruction"), 0, "a breakpoint was left in an old world's code");
	ok("debug after reboots from the debugger's DM");
	world.end();
}

pub fn run() {
	let mut a = World::start();
	let pid = cli::listed_world("dap_test_host.dmb");
	let mut b = World::attach(pid);
	b.catch_runtimes(false);

	a.break_on(&["leaf_1"]);
	a.function_breakpoints(&["/proc/sc_middle"]);
	b.break_on(&["middle_3"]);

	a.run("reboot");
	rebooted(&mut a, 2);
	b.wait_output("Reconnected to the world");
	a.catch_runtimes(true);
	a.run("middle");
	for (proc, mark) in [
		("/sc_middle", "sc_middle_1"),
		("/leaf", "leaf_1"),
		("/leaf", "leaf_1"),
		("/middle", "middle_3")
	] {
		a.stop_on("breakpoint", proc, mark);
		b.stop_on("breakpoint", proc, mark);
		a.resume();
		b.event("continued");
	}
	a.finish("middle");
	ok("restore line and function breakpoints");
	ok("reconnect attached sessions");

	a.run("fail_null");
	a.stopped("exception");
	b.stopped("exception");
	a.resume_through("fail_null");
	b.event("continued");
	a.catch_runtimes(false);
	ok("restore runtime error filters");

	a.function_breakpoints(&[]);
	b.break_on(&[]);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	let frame = a.frame_id();
	let why = a.refused("evaluate", json!({ "expression": "world.Reboot()", "frameId": frame, "context": "repl" }));
	assert_eq!(why, "the world disconnected");
	a.event("continued");
	b.event("continued");
	rebooted(&mut a, 3);
	assert_eq!(a.count("bad instruction"), 0, "a breakpoint was left in the old world's code");
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	b.stop_on("breakpoint", "/leaf", "leaf_1");
	a.resume();
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	a.resume_through("middle");
	ok("reboot from paused evaluation");

	a.request("auxtoolsProfile", json!({ "action": "start" }));
	a.run("reboot");
	rebooted(&mut a, 4);
	let ended = a.event("auxtoolsProfileEnded");
	assert_eq!(
		ended["body"],
		json!({ "reason": "the world rebooted or the debugger lost its connection" }),
		"{}",
		ended
	);
	assert_eq!(
		a.refused("auxtoolsProfile", json!({ "action": "stop" })),
		"the profile was discarded when the world rebooted or the debugger lost its connection"
	);
	a.request("auxtoolsProfile", json!({ "action": "start" }));
	a.request("auxtoolsReboot", json!({}));
	rebooted(&mut a, 5);
	let ended = a.event("auxtoolsProfileEnded");
	assert_eq!(ended["body"], json!({ "reason": "the world rebooted" }), "{}", ended);
	ok("profile ended by a reboot");
	a.run("reboot");
	rebooted(&mut a, 6);
	a.run("middle");
	a.stop_on("breakpoint", "/leaf", "leaf_1");
	a.break_on(&[]);
	a.resume_through("middle");
	ok("consecutive reboots");

	b.drop_events("continued");
	process::kill_process(pid);
	a.event("terminated");
	a.event("exited");
	b.event("terminated");
	ok("process-kill events reach all sessions");
	a.end();
	b.end();

	let mut a = World::start();
	let pid = cli::listed_world("dap_test_host.dmb");
	let mut b = World::attach(pid);
	a.run("quit");
	a.event("terminated");
	b.event("terminated");
	for world in [&a, &b] {
		assert!(
			!world.output.contains("Waiting to reconnect"),
			"a session took the world's end for a lost connection:\n{}",
			world.output
		);
	}
	ok("world-exit events reach attached sessions");
	a.end();
	b.end();

	told_after_reboot();
	ended_by_the_debuggers_dm();
	eval_stop_reboot_and_terminate();
}

fn eval_stop_reboot_and_terminate() {
	let mut world = World::start();
	world.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	let pid = cli::listed_world("dap_test_host.dmb");

	world.eval_global("decline_reboot = 1");
	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.frame_id();
	let eval_seq = world.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	world.stopped("exception");
	world.request("auxtoolsReboot", json!({}));
	let canceled = world.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert!(canceled["message"].as_str().unwrap_or_default().contains("rebooting"), "{}", canceled);
	world.stopped("breakpoint");
	assert_eq!(world.top_frame()["name"], "/leaf");

	let frame = world.frame_id();
	let eval_seq = world.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	world.stopped("exception");
	let mut other = World::attach(pid);
	other.stopped("breakpoint");
	other.exception_filters(&["runtimes", "evalRuntimes"], &[]);
	other.request("auxtoolsReboot", json!({}));
	let canceled = world.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert_eq!(canceled["message"], "evaluation canceled");
	world.stopped("breakpoint");
	assert_eq!(world.top_frame()["name"], "/leaf");

	let other_frame = other.frame_id();
	let other_eval = other.send(
		"evaluate",
		json!({ "expression": "fail_null()", "frameId": other_frame, "context": "repl" })
	);
	other.stopped("exception");
	other.resume();
	let other_reply = other.response_for(other_eval);
	assert_eq!(other_reply["success"], true, "{}", other_reply);
	other.stopped("breakpoint");
	assert_eq!(other.top_frame()["name"], "/leaf");
	other.end();

	world.eval_global("decline_reboot = 0");
	world.break_on(&[]);
	world.resume_through("middle");
	ok("declined reboot restores pause and keeps interactive evaluation enabled");

	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.frame_id();
	let eval_seq = world.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	world.stopped("exception");
	world.request("auxtoolsReboot", json!({}));
	let canceled = world.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert!(canceled["message"].as_str().unwrap_or_default().contains("rebooting"), "{}", canceled);
	rebooted(&mut world, 2);
	world.run_through("plain");
	ok("reboot leaves evaluation stop and reconnects");

	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.frame_id();
	let eval_seq = world.send("evaluate", json!({ "expression": "fail_null()", "frameId": frame, "context": "repl" }));
	world.stopped("exception");
	world.request("terminate", json!({}));
	let canceled = world.response_for(eval_seq);
	assert_eq!(canceled["success"], false, "{}", canceled);
	assert!(canceled["message"].as_str().unwrap_or_default().contains("stopping"), "{}", canceled);
	world.event("terminated");
	let exited = world.event("exited");
	assert!(exited["body"]["exitCode"].is_number(), "{}", exited);
	ok("terminate leaves evaluation stop and exits cleanly");
	world.end();
}

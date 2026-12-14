use serde_json::{json, Value};
use test_support::{cli, dap};

use crate::{ok, paths, world::World};

fn free_port() -> u16 {
	std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn process_id(event: &Value) -> u64 {
	event["body"]["systemProcessId"]
		.as_u64()
		.expect("process event is missing its process ID")
}

fn announced(world: &mut World, address: &str, started: bool) {
	let told = world.event("auxtoolsWorld")["body"].clone();
	assert_eq!(
		(&told["address"], &told["started"], &told["hosted"]),
		(&json!(address), &json!(started), &json!(false)),
		"{}",
		told
	);
}

fn breaks_at_leaf(world: &mut World) {
	world.run("middle");
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.resume();
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.resume_through("middle");
}

pub fn run() {
	let port = free_port();
	let mut world = World::launch(json!({ "port": port }));
	let pid = process_id(&world.event("process"));
	world.catch_runtimes(false);
	world.configure();
	assert_eq!(world.eval_global("world.port"), port.to_string());
	ok("configured listening port");
	let address = format!("byond://127.0.0.1:{}", port);
	announced(&mut world, &address, true);
	let joined = world.request("auxtoolsJoin", json!({ "open": false }));
	assert_eq!((&joined["address"], &joined["opened"]), (&json!(address), &json!(false)), "{}", joined);
	ok("world join address");
	let joined = world.request("auxtoolsJoin", json!({ "open": false, "ckey": "Ada Lovelace" }));
	assert_eq!((&joined["address"], &joined["opened"]), (&json!(address), &json!(false)), "{}", joined);
	assert_eq!(
		world.refused("auxtoolsJoin", json!({ "open": false, "ckey": "a|b" })),
		"invalid guest key 'a|b': a key cannot contain '|'"
	);
	ok("a join names the next guest's ckey");
	world.break_on(&["leaf_1"]);

	world.request("restart", json!({}));
	world.wait_count("dap: world/New", 2);
	assert!(!world.has_event("process"), "reboot unexpectedly replaced the process");
	assert_eq!(cli::listed_world("dap_test_host.dmb"), pid);
	assert_eq!(world.eval_global("world.port"), port.to_string());
	announced(&mut world, &address, false);
	breaks_at_leaf(&mut world);
	ok("restart preserves the process");

	world.run("middle");
	world.stop_on("breakpoint", "/leaf", "leaf_1");
	world.request("restart", json!({}));
	world.wait_count("dap: world/New", 3);
	announced(&mut world, &address, false);
	breaks_at_leaf(&mut world);
	ok("restart while paused");

	world.request("auxtoolsReboot", json!({}));
	world.wait_count("dap: world/New", 4);
	announced(&mut world, &address, false);
	breaks_at_leaf(&mut world);
	ok("explicit reboot request");

	let changed = dap::launch_arguments(
		&paths::find_byond(),
		&world.marks.file("dap_test_host.dme"),
		json!({ "port": port, "env": { "AUXTOOLS_RESTART_TEST": "1" } })
	);
	world.request("auxtoolsProfile", json!({ "action": "start" }));
	world.request("restart", json!({ "arguments": changed }));
	let again = process_id(&world.event("process"));
	assert_ne!(again, pid, "restart did not replace the process");
	world.wait_count("dap: world/New", 5);
	assert_eq!(world.eval_global("world.port"), port.to_string());
	assert_eq!(world.eval_global("world.GetConfig(\"env\", \"AUXTOOLS_RESTART_TEST\")"), "\"1\"");
	announced(&mut world, &address, true);
	breaks_at_leaf(&mut world);
	ok("relaunch after configuration changes");
	let ended = world.event("auxtoolsProfileEnded");
	assert_eq!(ended["body"], json!({ "reason": "the world restarted" }), "{}", ended);
	ok("a relaunch ends a running profile");

	world.break_if(&[("world_new", "TWICE(3) == 6")]);
	for (count, hot_reload) in [(6, true), (7, false)] {
		let relaunch = dap::launch_arguments(
			&paths::find_byond(),
			&world.marks.file("dap_test_host.dme"),
			json!({ "port": port, "hotReload": hot_reload })
		);
		world.request("restart", json!({ "arguments": relaunch }));
		let _ = process_id(&world.event("process"));
		world.stop_on("breakpoint", "/world/New", "world_new");
		world.resume();
		world.wait_count("dap: world/New", count);
		announced(&mut world, &address, true);
	}
	world.break_on(&[]);
	ok("relaunch with changed settings keeps startup conditional breakpoints");

	world.request("auxtoolsProfile", json!({ "action": "start" }));
	world.request("terminate", json!({}));
	world.event("terminated");
	assert!(!world.has_event("auxtoolsProfileEnded"), "stopping the world reported the profile's end");
	ok("stopping the world ends a profile quietly");
	world.end();
}

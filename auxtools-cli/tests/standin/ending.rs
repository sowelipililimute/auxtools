use std::{
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc
	},
	time::{Duration, Instant}
};

use auxtools_protocol::{Request, Response};
use serde_json::json;
use test_support::standin::{Answer, StandIn, World};

use super::world::{answers, code, launched, launcher, launcher_with, HELD};

const GRACE: Duration = Duration::from_secs(1);

#[track_caller]
fn refuses_to_end(world: &mut World) {
	world.next(
		"world.Del()",
		|request| matches!(request, Request::Eval { command, ending: true, .. } if command == "world.Del()")
	);
}

#[test]
fn shutdown_timeout_terminates_the_process() {
	let (_dir, dme) = code("shutdown_timeout", HELD);
	let mut stand_in = StandIn::new(answers(&dme));
	let launcher = launcher_with(&[("AUXTOOLS_TEST_PATIENCE", "1000")]);
	let (mut launcher, mut world) = launched(&mut stand_in, launcher, &dme, json!({}));
	let asked = Instant::now();
	launcher.request("terminate", json!({}));
	refuses_to_end(&mut world);
	launcher.event("terminated");
	let exited = launcher.event("exited");
	let took = asked.elapsed();
	assert!(exited["body"]["exitCode"].is_number(), "no exit code: {}", exited);
	assert!(
		took >= GRACE && took < GRACE + Duration::from_secs(5),
		"the world was ended after {:?}",
		took
	);
	assert!(launcher.output.contains("Stopping the world"), "{}", launcher.output);
	assert!(
		launcher.output.contains("Shutdown timed out after 1 seconds. Terminating process"),
		"the launcher didn't say why:\n{}",
		launcher.output
	);
	assert!(
		!launcher.output.contains("Waiting to reconnect"),
		"the launcher waited for the debugger of a world it was ending:\n{}",
		launcher.output
	);
	launcher.disconnect(json!({}));
}

#[test]
fn a_process_that_outlives_its_world_is_terminated() {
	let (_dir, dme) = code("outlives_its_world", HELD);
	let mut stand_in = StandIn::new(answers(&dme));
	let launcher = launcher_with(&[("AUXTOOLS_TEST_PATIENCE", "1000")]);
	let (mut launcher, world) = launched(&mut stand_in, launcher, &dme, json!({}));
	let ended = Instant::now();
	world.event(Response::ShuttingDown);
	world.close();
	launcher.event("terminated");
	let exited = launcher.event("exited");
	let took = ended.elapsed();
	assert!(exited["body"]["exitCode"].is_number(), "no exit code: {}", exited);
	assert!(
		took >= GRACE && took < GRACE + Duration::from_secs(5),
		"the process was ended after {:?}",
		took
	);
	assert!(
		launcher
			.output
			.contains("The world shut down, but its process is still running after 1 seconds. Terminating process"),
		"the launcher didn't say why:\n{}",
		launcher.output
	);
	assert!(
		!launcher.output.contains("Reconnected to the world"),
		"the launcher took a world that had ended for one that came back:\n{}",
		launcher.output
	);
	launcher.disconnect(json!({}));
}

#[test]
fn stop_cancels_a_pending_relaunch() {
	let (_dir, dme) = code("stop_cancels_a_pending_relaunch", HELD);
	let mut stand_in = StandIn::new(answers(&dme));
	let launcher = launcher_with(&[("AUXTOOLS_TEST_PATIENCE", "1000")]);
	let (mut launcher, mut world) = launched(&mut stand_in, launcher, &dme, json!({}));
	launcher.event("process");
	let changed = stand_in.launch_arguments(&dme, json!({ "sleepingThreads": 5 }));
	launcher.request("restart", json!({ "arguments": changed }));
	refuses_to_end(&mut world);
	launcher.request("terminate", json!({}));
	launcher.wait_output("Restart canceled: the world is stopping");
	launcher.event("terminated");
	assert!(!launcher.has_event("process"), "the world started again after Stop");
	assert!(
		launcher.output.contains("Shutdown timed out after 1 seconds"),
		"the launcher didn't end the world:\n{}",
		launcher.output
	);
	launcher.disconnect(json!({}));
}

fn heartbeat_only_stand_in() -> StandIn {
	StandIn::new(Box::new(|request| match request {
		Request::ByondVersion => Answer::ToTest,
		Request::Disconnect => Answer::Nothing,
		_ => Answer::ToTest
	}))
}

fn send_heartbeats(world: World, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
	std::thread::spawn(move || {
		while !stop.load(Ordering::Relaxed) {
			world.event(Response::Heartbeat);
			std::thread::sleep(Duration::from_millis(100));
		}
		world.close();
	})
}

#[test]
fn disconnect_interrupts_initial_byond_version_while_world_heartbeats() {
	let (_dir, dme) = code("disconnect_heartbeats", HELD);
	let mut stand_in = heartbeat_only_stand_in();
	let pid = stand_in.spawn();
	let mut launcher = launcher();
	launcher.request("attach", json!({ "processId": pid, "dme": dme, "hotReload": false }));
	let mut world = stand_in.world();
	world.next("ByondVersion", |request| matches!(request, Request::ByondVersion));

	let stop = Arc::new(AtomicBool::new(false));
	let heartbeats = send_heartbeats(world, stop.clone());
	let started = Instant::now();
	launcher.disconnect(json!({ "terminateDebuggee": false }));
	let took = started.elapsed();
	stop.store(true, Ordering::Relaxed);
	heartbeats.join().unwrap();
	assert!(took < Duration::from_secs(10), "disconnect waited {:?}", took);
}

#[test]
fn terminate_interrupts_stuck_evaluate_while_world_heartbeats() {
	let (_dir, dme) = code("terminate_heartbeats", HELD);
	let mut stand_in = StandIn::new(answers(&dme));
	let launcher = launcher_with(&[("AUXTOOLS_TEST_PATIENCE", "1000")]);
	let (mut launcher, mut world) = launched(&mut stand_in, launcher, &dme, json!({}));

	launcher.send("evaluate", json!({ "expression": "forever()", "context": "repl" }));
	world.next("Eval", |request| matches!(request, Request::Eval { .. }));

	let stop = Arc::new(AtomicBool::new(false));
	let heartbeats = send_heartbeats(world, stop.clone());
	let asked = Instant::now();
	launcher.request("terminate", json!({}));
	launcher.event("terminated");
	let exited = launcher.event("exited");
	let took = asked.elapsed();
	stop.store(true, Ordering::Relaxed);
	heartbeats.join().unwrap();

	assert!(exited["body"]["exitCode"].is_number(), "no exit code: {}", exited);
	assert!(took < Duration::from_secs(10), "terminate waited {:?}", took);
	assert!(
		launcher.output.contains("Shutdown timed out after 1 seconds"),
		"launcher output:\n{}",
		launcher.output
	);
	launcher.disconnect(json!({}));
}

#[cfg(unix)]
#[test]
fn second_interrupt_terminates_launched_world_while_world_heartbeats() {
	use std::{
		io::{BufRead, BufReader},
		process::{Command, Stdio},
		sync::mpsc
	};
	use test_support::temp::TempDir;

	let (_dir, dme) = code("second_interrupt_heartbeats", HELD);
	let dmb = dme.with_extension("dmb");
	let mut stand_in = heartbeat_only_stand_in();
	let args = stand_in.launch_arguments(&dme, json!({}));
	let byond = args["byondPath"].as_str().unwrap();
	let control = args["env"][test_support::standin::PROCESS_VAR].as_str().unwrap();

	let bin = TempDir::new("standin_launcher_bin");
	let launcher_bin = bin.join("auxtools");
	let built = env!("CARGO_BIN_EXE_auxtools");
	if std::fs::hard_link(built, &launcher_bin).is_err() {
		std::fs::copy(built, &launcher_bin).unwrap();
	}
	std::fs::File::create(bin.join("libdebug_server.so")).unwrap();

	let mut child = Command::new(&launcher_bin)
		.args([
			"launch",
			dmb.to_str().unwrap(),
			"--byond",
			byond,
			"--server",
			"dreamdaemon",
			"--no-hot-reload",
			"--",
			"--exact",
			test_support::standin::PROCESS_TEST,
			"--nocapture",
			"--test-threads",
			"1"
		])
		.env(test_support::standin::PROCESS_VAR, control)
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()
		.unwrap();

	let stdout = child.stdout.take().unwrap();
	let (said, lines) = mpsc::channel();
	let reader = std::thread::spawn(move || {
		let mut all = String::new();
		for line in BufReader::new(stdout).lines().map_while(Result::ok) {
			all.push_str(&line);
			all.push('\n');
			let _ = said.send(line);
		}
		all
	});

	let world_pid = stand_in.started();
	let mut world = stand_in.world();
	world.next("ByondVersion", |request| matches!(request, Request::ByondVersion));

	let stop = Arc::new(AtomicBool::new(false));
	let heartbeats = send_heartbeats(world, stop.clone());
	let started = Instant::now();
	let pid_text = child.id().to_string();
	assert!(Command::new("kill").args(["-TERM", &pid_text]).status().unwrap().success());

	let ack_deadline = Instant::now() + Duration::from_secs(5);
	let mut first_ack = false;
	while !first_ack && Instant::now() < ack_deadline {
		let wait = ack_deadline.saturating_duration_since(Instant::now());
		match lines.recv_timeout(wait) {
			Ok(line) if line.contains("Interrupted: requesting graceful shutdown") => first_ack = true,
			Ok(_) => {}
			Err(_) => break
		}
	}
	assert!(first_ack, "launcher did not acknowledge the first interrupt");

	assert!(Command::new("kill").args(["-TERM", &pid_text]).status().unwrap().success());

	let deadline = Instant::now() + Duration::from_secs(10);
	let exited = loop {
		if let Some(status) = child.try_wait().unwrap() {
			break Some(status);
		}
		if Instant::now() >= deadline {
			let _ = child.kill();
			break None;
		}
		std::thread::sleep(Duration::from_millis(50));
	};
	let took = started.elapsed();
	stop.store(true, Ordering::Relaxed);
	heartbeats.join().unwrap();

	let output = child.wait_with_output().unwrap();
	let stdout_text = reader.join().unwrap();
	let printed = format!("{}{}", stdout_text, String::from_utf8_lossy(&output.stderr));
	assert!(exited.is_some(), "launcher did not exit after second interrupt:\n{}", printed);
	assert!(
		printed.contains("Interrupted again: terminating the world"),
		"launcher output:\n{}",
		printed
	);
	assert!(took < Duration::from_secs(10), "second interrupt waited {:?}", took);

	let world_deadline = Instant::now() + Duration::from_secs(5);
	while auxtools_cli::local::alive(world_pid) && Instant::now() < world_deadline {
		std::thread::sleep(Duration::from_millis(50));
	}
	assert!(
		!auxtools_cli::local::alive(world_pid),
		"launched world process {} survived second interrupt",
		world_pid
	);
}

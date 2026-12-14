use std::{
	io::{BufRead, BufReader},
	process::{Command, Output, Stdio},
	sync::{
		atomic::{AtomicBool, Ordering},
		mpsc, Arc
	},
	time::{Duration, Instant}
};

use auxtools_cli::client::DEFAULT_RESPONSE_TIMEOUT;
use auxtools_protocol::{BreakpointReason, EvalError, InstructionRef, JournalEntry, JournalEvent, ProcRef, Request, Response, Stop};
use test_support::standin::{Answer, Answers, StandIn};

const LATE: Duration = Duration::from_secs(DEFAULT_RESPONSE_TIMEOUT.as_secs() / 3);

fn command(pid: u32, args: &[&str]) -> std::process::Child {
	test_support::paths::use_launcher(env!("CARGO_BIN_EXE_auxtools"));
	Command::new(test_support::paths::launcher_path())
		.arg("--pid")
		.arg(pid.to_string())
		.args(args)
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()
		.unwrap()
}

fn printed(output: &Output) -> String {
	format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn watchers_answered(mut answered: usize) -> Answers {
	Box::new(move |request| match request {
		Request::Watcher if answered > 0 => {
			answered -= 1;
			Answer::Reply(Response::Ack)
		}
		Request::Journal { .. } => Answer::Reply(Response::Journal {
			entries: vec![],
			first: 1,
			last: 1
		}),
		Request::Disconnect => Answer::Nothing,
		_ => Answer::ToTest
	})
}

#[test]
fn a_wait_for_a_reboot_gives_up_at_its_timeout_while_the_world_doesnt_answer() {
	let mut stand_in = StandIn::new(watchers_answered(0));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let waiting = command(pid, &["wait", "reboot", "--timeout", "2"]);
	let mut world = stand_in.world();
	world.next("Watcher", |request| matches!(request, Request::Watcher));
	let output = waiting.wait_with_output().unwrap();
	let took = started.elapsed();
	assert!(
		output.status.code() == Some(2) && took < LATE,
		"wait reboot --timeout 2 ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
	assert_eq!(printed(&output), "error: timed out after 2 seconds waiting for the world to reboot\n");
}

#[test]
fn a_wait_for_a_reboot_gives_up_at_its_timeout_while_the_next_world_doesnt_answer() {
	let mut stand_in = StandIn::new(watchers_answered(1));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let waiting = command(pid, &["wait", "reboot", "--timeout", "2"]);
	let first = stand_in.world();
	while !first
		.requests()
		.iter()
		.any(|request| request.starts_with("Journal") && request.contains("follow: true"))
	{
		assert!(started.elapsed() < LATE, "the command didn't follow the journal: {:?}", first.requests());
		std::thread::sleep(Duration::from_millis(20));
	}
	first.event(Response::Disconnect);
	first.close();
	let mut next = stand_in.world();
	next.next("Watcher again", |request| matches!(request, Request::Watcher));
	let output = waiting.wait_with_output().unwrap();
	let took = started.elapsed();
	assert!(
		output.status.code() == Some(2) && took < LATE,
		"wait reboot --timeout 2 ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
	assert_eq!(
		printed(&output),
		"error: timed out waiting for the world to respond after the connection closed\n"
	);
}

#[test]
fn a_wait_for_a_reboot_from_a_journal_entry_survives_a_reboot_while_it_registers() {
	let loaded = JournalEntry {
		number: 8,
		unix_ms: 0,
		world_time_ds: 0.0,
		event: JournalEvent::Loaded { load: 2 }
	};
	let mut watchers = 0;
	let mut stand_in = StandIn::new(Box::new(move |request| match request {
		Request::Watcher => {
			watchers += 1;
			match watchers {
				1 => Answer::ToTest,
				_ => Answer::Reply(Response::Ack)
			}
		}
		Request::Journal { after, .. } => Answer::Reply(Response::Journal {
			entries: if *after == 5 { vec![loaded.clone()] } else { vec![] },
			first: 1,
			last: 8
		}),
		Request::Uptime => Answer::Reply(Response::Uptime {
			loaded: 0,
			up: 1.0,
			world_time_ds: 0.0,
			loads: 2,
			last_reload: None,
			started: true
		}),
		_ => Answer::Nothing
	}));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let waiting = command(pid, &["wait", "reboot", "--since", "5", "--timeout", "5"]);
	let mut first = stand_in.world();
	first.next("Watcher", |request| matches!(request, Request::Watcher));
	first.event(Response::Disconnect);
	first.close();
	let output = waiting.wait_with_output().unwrap();
	let took = started.elapsed();
	assert!(
		output.status.code() == Some(0) && printed(&output).starts_with("#8 ") && took < LATE,
		"wait reboot --since 5 ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
}

#[test]
fn a_wait_for_a_reboot_survives_the_ending_worlds_listener_taking_its_reconnect() {
	let rebooted = Arc::new(AtomicBool::new(false));
	let loaded = JournalEntry {
		number: 6,
		unix_ms: 0,
		world_time_ds: 0.0,
		event: JournalEvent::Loaded { load: 2 }
	};
	let flag = rebooted.clone();
	let mut watchers = 0;
	let mut stand_in = StandIn::new(Box::new(move |request| {
		let rebooted = flag.load(Ordering::SeqCst);
		match request {
			Request::Watcher => {
				watchers += 1;
				match watchers {
					2 => Answer::ToTest,
					_ => Answer::Reply(Response::Ack)
				}
			}
			Request::Journal { .. } if !rebooted => Answer::ToTest,
			Request::Journal { after, .. } => Answer::Reply(Response::Journal {
				entries: if *after < 6 { vec![loaded.clone()] } else { vec![] },
				first: 1,
				last: 6
			}),
			Request::Uptime => Answer::Reply(Response::Uptime {
				loaded: 0,
				up: 1.0,
				world_time_ds: 0.0,
				loads: 2,
				last_reload: None,
				started: true
			}),
			_ => Answer::Nothing
		}
	}));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let waiting = command(pid, &["wait", "reboot", "--since", "5", "--timeout", "5"]);
	let mut first = stand_in.world();
	first.next("Journal", |request| matches!(request, Request::Journal { .. }));
	first.event(Response::Disconnect);
	first.close();
	let mut ending = stand_in.world();
	ending.next("Watcher", |request| matches!(request, Request::Watcher));
	rebooted.store(true, Ordering::SeqCst);
	ending.event(Response::Disconnect);
	ending.close();
	let output = waiting.wait_with_output().unwrap();
	let took = started.elapsed();
	assert!(
		output.status.code() == Some(0) && printed(&output).starts_with("#6 ") && took < LATE,
		"wait reboot --since 5 ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
}

fn rebooting(cut: fn(&Request) -> bool) -> (StandIn, Arc<AtomicBool>) {
	let rebooted = Arc::new(AtomicBool::new(false));
	let loaded = JournalEntry {
		number: 6,
		unix_ms: 0,
		world_time_ds: 0.0,
		event: JournalEvent::Loaded { load: 2 }
	};
	let flag = rebooted.clone();
	let stand_in = StandIn::new(Box::new(move |request| {
		let rebooted = flag.load(Ordering::SeqCst);
		match request {
			request if !rebooted && cut(request) => Answer::ToTest,
			Request::Watcher => Answer::Reply(Response::Ack),
			Request::Journal { after, .. } => Answer::Reply(Response::Journal {
				entries: if rebooted && *after < 6 { vec![loaded.clone()] } else { vec![] },
				first: 1,
				last: if rebooted { 6 } else { 5 }
			}),
			Request::Uptime => Answer::Reply(Response::Uptime {
				loaded: 0,
				up: 1.0,
				world_time_ds: 0.0,
				loads: if rebooted { 2 } else { 1 },
				last_reload: None,
				started: true
			}),
			_ => Answer::Nothing
		}
	}));
	(stand_in, rebooted)
}

fn a_wait_for_a_reboot_sees_a_reboot_that_cuts(what: &str, cut: fn(&Request) -> bool) {
	let (mut stand_in, rebooted) = rebooting(cut);
	let pid = stand_in.spawn();
	let started = Instant::now();
	let waiting = command(pid, &["wait", "reboot", "--timeout", "5"]);
	let mut first = stand_in.world();
	first.next(what, cut);
	rebooted.store(true, Ordering::SeqCst);
	first.event(Response::Disconnect);
	first.close();
	let output = waiting.wait_with_output().unwrap();
	let took = started.elapsed();
	assert!(
		output.status.code() == Some(0) && printed(&output).starts_with("#6 ") && took < LATE,
		"wait reboot, cut by a reboot at its {}, ended after {:?} with {:?}: {}",
		what,
		took,
		output.status.code(),
		printed(&output)
	);
}

#[test]
fn a_wait_for_a_reboot_sees_a_reboot_while_it_registers() {
	a_wait_for_a_reboot_sees_a_reboot_that_cuts("Watcher", |request| matches!(request, Request::Watcher));
}

#[test]
fn a_wait_for_a_reboot_sees_a_reboot_while_it_reads_the_journal() {
	a_wait_for_a_reboot_sees_a_reboot_that_cuts("Journal", |request| matches!(request, Request::Journal { .. }));
}

#[test]
fn a_wait_for_a_reboot_keeps_its_timeout_through_a_reboot_while_it_registers() {
	let mut stand_in = StandIn::new(watchers_answered(0));
	let pid = stand_in.spawn();
	let waiting = command(pid, &["wait", "reboot", "--since", "5", "--timeout", "3"]);
	let mut first = stand_in.world();
	first.next("Watcher", |request| matches!(request, Request::Watcher));
	let asked = Instant::now();
	std::thread::sleep(Duration::from_secs(2));
	first.event(Response::Disconnect);
	first.close();
	let mut next = stand_in.world();
	next.next("Watcher again", |request| matches!(request, Request::Watcher));
	let output = waiting.wait_with_output().unwrap();
	let took = asked.elapsed();
	assert!(
		output.status.code() == Some(2) && took < Duration::from_secs(4),
		"wait reboot --timeout 3, cut 2 seconds after it registered, ended {:?} after it registered with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
	assert_eq!(printed(&output), "error: timed out after 3 seconds waiting for the world to reboot\n");
}

#[test]
fn a_wait_for_runtime_errors_says_it_catches_them_once_the_world_has_set_its_filter() {
	let mut statuses = 0;
	let mut stand_in = StandIn::new(Box::new(move |request| match request {
		Request::Status => {
			statuses += 1;
			match statuses {
				1 => Answer::Reply(Response::Status { paused: None }),
				_ => Answer::ToTest
			}
		}
		Request::StackFrames { .. } => Answer::Reply(Response::StackFrames {
			frames: vec![],
			total_count: 0
		}),
		Request::CatchRuntimes { .. } | Request::Disconnect => Answer::Nothing,
		_ => Answer::ToTest
	}));
	let pid = stand_in.spawn();
	let mut waiting = command(pid, &["wait", "pause", "--runtimes", "--no-hold", "--json", "--timeout", "10"]);
	let stderr = BufReader::new(waiting.stderr.take().unwrap());
	let (said, lines) = mpsc::channel();
	std::thread::spawn(move || {
		for line in stderr.lines().map_while(Result::ok) {
			if said.send(line).is_err() {
				return;
			}
		}
	});
	let mut world = stand_in.world();
	let status = world.next("Status after CatchRuntimes", |request| matches!(request, Request::Status));
	let asked = world.requests();
	let caught_at = asked.iter().position(|request| request.starts_with("CatchRuntimes"));
	assert!(
		caught_at.is_some_and(|at| at + 1 == asked.len() - 1) && asked.last().unwrap() == "Status",
		"the command didn't ask for Status right after CatchRuntimes: {:?}",
		asked
	);
	let early: Vec<String> = lines.recv_timeout(super::SHORTLY).into_iter().chain(lines.try_iter()).collect();
	assert!(
		early.is_empty(),
		"the command printed to stderr before the world answered Status: {:?}",
		early
	);
	world.answer(&status, Response::Status { paused: None });
	let ready = lines.recv_timeout(LATE).ok();
	assert_eq!(ready.as_deref(), Some("catching runtime errors"));
	world.event(Response::BreakpointHit(Stop {
		reason: BreakpointReason::Runtime {
			message: "cannot read from list".to_owned(),
			caught: false
		},
		thread: 0,
		at: InstructionRef {
			proc: ProcRef {
				path: "/proc/fail".to_owned(),
				override_id: 0
			},
			offset_words: 0
		},
		paused_by: vec![]
	}));
	let output = waiting.wait_with_output().unwrap();
	let rest: Vec<String> = lines.iter().collect();
	assert!(rest.is_empty(), "the command printed more to stderr: {:?}", rest);
	let stdout = String::from_utf8_lossy(&output.stdout);
	let document: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("stdout isn't one JSON value ({}): {}", e, stdout));
	assert!(
		output.status.code() == Some(0) && document["paused"] == true && !stdout.contains("catching runtime errors"),
		"wait pause --runtimes --json gave {:?}: {}",
		output.status.code(),
		stdout
	);
}

fn stop_answered_by(args: &[&str], failure: EvalError) -> (Output, Duration) {
	let mut stand_in = StandIn::new(watchers_answered(0));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let stopping = command(pid, args);
	let mut world = stand_in.world();
	let ending = world.next(
		"world.Del()",
		|request| matches!(request, Request::Eval { command, ending: true, .. } if command == "world.Del()")
	);
	world.answer(&ending, Response::Eval(Err(failure)));
	let output = stopping.wait_with_output().unwrap();
	(output, started.elapsed())
}

#[test]
fn a_stop_reports_an_evaluation_error_instead_of_waiting_for_its_timeout() {
	let failure = EvalError {
		message: "the debugger failed".to_owned(),
		still_running: false
	};
	let (output, took) = stop_answered_by(&["stop", "--timeout", "30"], failure);
	assert!(
		output.status.code() == Some(1) && took < LATE && printed(&output).contains("the debugger failed"),
		"stop ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
}

#[test]
fn a_stop_with_kill_terminates_the_process_after_an_evaluation_error() {
	let failure = EvalError {
		message: "the debugger failed".to_owned(),
		still_running: false
	};
	let (output, took) = stop_answered_by(&["stop", "--kill", "--timeout", "30"], failure);
	assert!(
		output.status.code() == Some(0) && took < LATE && printed(&output).contains("the debugger failed") && printed(&output).contains("(killed)"),
		"stop --kill ended after {:?} with {:?}: {}",
		took,
		output.status.code(),
		printed(&output)
	);
}

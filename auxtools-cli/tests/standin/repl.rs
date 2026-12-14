use std::{
	io::{BufRead, BufReader, Write},
	path::Path,
	process::{Child, Command, Stdio},
	sync::{
		atomic::{AtomicU32, Ordering},
		mpsc, Arc, Mutex
	},
	time::{Duration, Instant}
};

use auxtools_protocol::*;
use test_support::{
	standin::{Answer, Answers, StandIn, World},
	temp::TempDir
};

const LATE: Duration = Duration::from_secs(20);

#[derive(Clone, Default)]
struct State {
	loads: Arc<AtomicU32>,
	paused: Arc<Mutex<Option<Stop>>>
}

fn at(path: &str, offset: u32) -> InstructionRef {
	InstructionRef {
		proc: ProcRef {
			path: path.to_owned(),
			override_id: 0
		},
		offset_words: offset
	}
}

fn frame(id: u32, path: &str, line: u32) -> StackFrame {
	StackFrame {
		id,
		instruction: at(path, 4),
		line: Some(line),
		file: Some("main.dm".to_owned()),
		old_code: false,
		code: CodeRef { proc: id, old: 0 }
	}
}

fn stop(paused_by: Vec<u32>) -> Stop {
	Stop {
		reason: BreakpointReason::Breakpoint,
		thread: 1,
		at: at("/proc/main", 4),
		paused_by
	}
}

fn answers(dmb: &Path, state: State) -> Answers {
	let dmb = dmb.to_owned();
	Box::new(move |request| {
		Answer::Reply(match request {
			Request::WorldInfo => Response::WorldInfo {
				args: vec!["DreamDaemon".to_owned(), dmb.to_string_lossy().into_owned(), "-trusted".to_owned()],
				cwd: dmb.parent().unwrap().to_string_lossy().into_owned(),
				port: 0
			},
			Request::ByondVersion => Response::ByondVersion { version: 516, build: 1689 },
			Request::Uptime => Response::Uptime {
				loaded: 0,
				up: 1.0,
				world_time_ds: 10.0,
				loads: state.loads.load(Ordering::SeqCst).max(1),
				last_reload: None,
				started: true
			},
			Request::HoldMax { .. } | Request::HoldPause | Request::Watcher => Response::Ack,
			Request::Status => Response::Status {
				paused: state.paused.lock().unwrap().clone()
			},
			Request::Journal { .. } => Response::Journal {
				entries: vec![],
				first: 1,
				last: 1
			},
			Request::Files => Response::Files {
				files: vec!["main.dm".to_owned()]
			},
			Request::Locate { line, .. } if *line == 3 => Response::Locate {
				instructions: vec![at("/proc/main", 4)]
			},
			Request::Locate { .. } => Response::Locate { instructions: vec![] },
			Request::LinesWithCode { .. } => Response::LinesWithCode { lines: vec![3, 4] },
			Request::BreakpointSet { instruction, .. } => Response::BreakpointSet {
				result: BreakpointSetResult::Success {
					line: Some(3),
					at: instruction.clone(),
					file: Some("main.dm".to_owned())
				}
			},
			Request::BreakpointUnset { .. } => Response::BreakpointUnset { success: true, skipped: 0 },
			Request::StackFrames { start_frame, count, .. } => {
				let all = vec![frame(0, "/proc/main", 3), frame(1, "/world/New", 9)];
				let start = start_frame.unwrap_or(0) as usize;
				let count = count.map_or(all.len(), |n| n as usize);
				Response::StackFrames {
					frames: all.into_iter().skip(start).take(count).collect(),
					total_count: 2
				}
			}
			Request::Scopes { frame_id } => Response::Scopes {
				arguments: Some(VariablesRef(*frame_id as i32 * 2 + 1)),
				locals: Some(VariablesRef(*frame_id as i32 * 2 + 2)),
				globals: None
			},
			Request::RenderVariables { vars, .. } => Response::RenderVariables(Ok(if vars.0 % 2 == 1 {
				vec![
					("src".to_owned(), Rendered::Null),
					("usr".to_owned(), Rendered::Null),
					("n".to_owned(), Rendered::Number(5.0)),
				]
			} else {
				vec![(".".to_owned(), Rendered::Null)]
			})),
			Request::Render { .. } => Response::Render(Ok(Rendered::List {
				len: 2,
				entries: Some(vec![(Rendered::Number(42.0), None), (Rendered::Null, None)])
			})),
			Request::Continue { .. } => {
				*state.paused.lock().unwrap() = None;
				Response::Ack
			}
			Request::CatchRuntimes { .. } | Request::Disconnect => return Answer::Nothing,
			_ => return Answer::ToTest
		})
	})
}

fn code(name: &str) -> (TempDir, std::path::PathBuf) {
	let dir = TempDir::new(&format!("standin_repl_{}", name));
	std::fs::write(dir.join("main.dm"), "/proc/main()\n\tvar/n = 5\n\tworld.log << n\n\treturn n\n").unwrap();
	let dmb = dir.join("main.dmb");
	std::fs::write(&dmb, "").unwrap();
	(dir, dmb)
}

fn repl(pid: u32, args: &[&str]) -> Child {
	test_support::paths::use_launcher(env!("CARGO_BIN_EXE_auxtools"));
	Command::new(test_support::paths::launcher_path())
		.args(["--pid", &pid.to_string(), "repl", "-nx"])
		.args(args)
		.env("NO_COLOR", "1")
		.env("XDG_CONFIG_HOME", "/nonexistent-auxtools-test")
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()
		.unwrap()
}

struct Lines(mpsc::Receiver<String>, Vec<String>);

impl Lines {
	fn of(child: &mut Child) -> Self {
		let (sender, lines) = mpsc::channel();
		for stream in [
			Box::new(child.stdout.take().unwrap()) as Box<dyn std::io::Read + Send>,
			Box::new(child.stderr.take().unwrap())
		] {
			let sender = sender.clone();
			std::thread::spawn(move || {
				for line in BufReader::new(stream).lines().map_while(Result::ok) {
					if sender.send(line).is_err() {
						return;
					}
				}
			});
		}
		Self(lines, vec![])
	}

	#[track_caller]
	fn wait(&mut self, text: &str) {
		let deadline = Instant::now() + LATE;
		while !self.1.iter().any(|line| line.contains(text)) {
			match self.0.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
				Ok(line) => self.1.push(line),
				Err(_) => panic!("the REPL never printed {:?}; it printed:\n{}", text, self.1.join("\n"))
			}
		}
	}

	fn rest(&mut self) -> String {
		while let Ok(line) = self.0.recv_timeout(Duration::from_millis(300)) {
			self.1.push(line);
		}
		self.1.join("\n")
	}
}

#[track_caller]
fn wait_request(world: &World, what: &str) {
	let deadline = Instant::now() + LATE;
	while !world.requests().iter().any(|request| request.starts_with(what)) {
		assert!(Instant::now() < deadline, "the REPL never sent {}: {:#?}", what, world.requests());
		std::thread::sleep(Duration::from_millis(10));
	}
}

fn count(world: &World, what: &str) -> usize {
	world.requests().iter().filter(|request| request.starts_with(what)).count()
}

fn claim_of(world: &World) -> u32 {
	let set = world.requests().into_iter().find(|r| r.starts_with("BreakpointSet")).unwrap();
	let id = set.rsplit("id: ").next().unwrap();
	id.trim_end_matches([' ', '}']).parse().unwrap()
}

#[test]
fn a_batch_session_stops_prints_and_resumes_the_world_it_paused() {
	let (_dir, dmb) = code("batch");
	let state = State::default();
	let mut stand_in = StandIn::new(answers(&dmb, state.clone()));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &[
		"-batch",
		"-ex",
		"break main.dm:3",
		"-ex",
		"continue",
		"-ex",
		"bt",
		"-ex",
		"print n",
		"-ex",
		"info breakpoints"
	]);
	let world = stand_in.world();
	let mut lines = Lines::of(&mut child);
	wait_request(&world, "BreakpointSet");
	let claim = claim_of(&world);
	// 'continue' asks for Status first and prints this once the world is
	// running, so the stop below comes after it. Pausing earlier would race
	// that Status request.
	lines.wait("Continuing.");
	*state.paused.lock().unwrap() = Some(stop(vec![claim]));
	world.event(Response::BreakpointHit(stop(vec![claim])));
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(0), "{}", printed);
	for expected in [
		"Attached to main.dmb (pid",
		"Breakpoint 1 at main.dm:3.",
		"Breakpoint 1, /proc/main(n = 5)",
		"    at main.dm:3",
		"3\t\tworld.log << n",
		"#0  /proc/main(n = 5) at main.dm:3",
		"#1  /world/New(n = 5) at main.dm:9",
		"$1 = 42",
		"\tbreakpoint already hit 1 time"
	] {
		assert!(printed.contains(expected), "missing {:?} in:\n{}", expected, printed);
	}
	wait_request(&world, "Disconnect");
	let requests = world.requests();
	let position = |what: &str| requests.iter().position(|r| r.starts_with(what));
	assert!(requests.iter().any(|r| r.starts_with("HoldMax") && r.contains("60.0")), "{:#?}", requests);
	assert!(position("HoldPause").is_some(), "{:#?}", requests);
	let resumed = position("Continue").expect("quitting did not resume the world this session paused");
	assert!(position("Disconnect").is_some_and(|at| at > resumed), "{:#?}", requests);
}

#[test]
fn quitting_leaves_a_pause_another_debugger_made() {
	let (_dir, dmb) = code("theirs");
	let state = State::default();
	*state.paused.lock().unwrap() = Some(stop(vec![]));
	let mut stand_in = StandIn::new(answers(&dmb, state));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &["-batch", "-ex", "bt 1"]);
	let world = stand_in.world();
	let mut lines = Lines::of(&mut child);
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(0), "{}", printed);
	assert!(
		printed.contains("Paused (not by this session) at another debugger's breakpoint"),
		"{}",
		printed
	);
	assert!(printed.contains("(More stack frames follow...)"), "{}", printed);
	wait_request(&world, "Disconnect");
	assert_eq!(count(&world, "Continue"), 0, "{:#?}", world.requests());
	assert_eq!(count(&world, "HoldPause"), 0, "{:#?}", world.requests());
}

#[test]
fn breakpoints_survive_a_reboot_and_unknown_files_stay_pending() {
	let (_dir, dmb) = code("reboot");
	let state = State::default();
	let mut stand_in = StandIn::new(answers(&dmb, state.clone()));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &[]);
	let mut stdin = child.stdin.take().unwrap();
	let first = stand_in.world();
	let mut lines = Lines::of(&mut child);
	lines.wait("Attached to main.dmb");
	writeln!(stdin, "break main.dm:3\nbreak other.dm:7\ndprintf main.dm:3, \"n is {{n}}\"").unwrap();
	lines.wait("Dprintf 3 at main.dm:3.");
	assert!(
		lines.1.iter().any(|l| l.contains("Breakpoint 2 at other.dm:7 is pending")),
		"{:?}",
		lines.1
	);
	assert_eq!(count(&first, "BreakpointSet"), 2);
	state.loads.store(2, Ordering::SeqCst);
	first.event(Response::Disconnect);
	first.close();
	let second = stand_in.world();
	lines.wait("World rebooted (load 2).");
	lines.wait("Breakpoint 2 at other.dm:7 does not resolve in this load");
	wait_request(&second, "BreakpointSet");
	let deadline = Instant::now() + LATE;
	while count(&second, "BreakpointSet") < 2 {
		assert!(Instant::now() < deadline, "{:#?}", second.requests());
		std::thread::sleep(Duration::from_millis(10));
	}
	second.event(Response::Log {
		message: "n is 5".to_owned(),
		file: Some("main.dm".to_owned()),
		line: Some(3),
		proc: ProcRef {
			path: "/proc/main".to_owned(),
			override_id: 0
		},
		caller: None
	});
	lines.wait("n is 5");
	writeln!(stdin, "info breakpoints\nquit").unwrap();
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(0), "{}", printed);
	assert!(printed.contains("<pending> other.dm:7"), "{}", printed);
	assert!(printed.contains("\tdprintf already hit 1 time"), "{}", printed);
}

#[test]
fn a_world_that_exits_leaves_an_unattached_prompt_that_keeps_breakpoints() {
	let (_dir, dmb) = code("exits");
	let mut stand_in = StandIn::new(answers(&dmb, State::default()));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &[]);
	let mut stdin = child.stdin.take().unwrap();
	let world = stand_in.world();
	let mut lines = Lines::of(&mut child);
	lines.wait("Attached to main.dmb");
	writeln!(stdin, "break main.dm:3").unwrap();
	lines.wait("Breakpoint 1 at main.dm:3.");
	world.event(Response::ShuttingDown);
	world.event(Response::Disconnect);
	world.close();
	lines.wait("World exited (pid");
	writeln!(stdin, "info breakpoints\nbt\nwhatis 1\nfoo\nquit").unwrap();
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(0), "{}", printed);
	assert!(printed.contains("1       breakpoint     keep y   main.dm:3"), "{}", printed);
	assert!(printed.contains("No world attached."), "{}", printed);
	assert!(printed.contains("Undefined command: \"foo\".  Try \"help\"."), "{}", printed);
}

#[test]
fn a_batch_continue_gives_up_at_its_timeout_with_code_2() {
	let (_dir, dmb) = code("timeout");
	let mut stand_in = StandIn::new(answers(&dmb, State::default()));
	let pid = stand_in.spawn();
	let started = Instant::now();
	let mut child = repl(pid, &["-batch", "-timeout", "1", "-ex", "continue"]);
	let _world = stand_in.world();
	let mut lines = Lines::of(&mut child);
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(2), "{}", printed);
	assert!(started.elapsed() < LATE);
	assert!(printed.contains("timed out after 1 second waiting for the world to stop"), "{}", printed);
}

#[test]
fn an_empty_line_repeats_the_last_command_unless_it_sets_something() {
	let (_dir, dmb) = code("repeat");
	let mut stand_in = StandIn::new(answers(&dmb, State::default()));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &[]);
	let mut stdin = child.stdin.take().unwrap();
	let world = stand_in.world();
	let mut lines = Lines::of(&mut child);
	lines.wait("Attached to main.dmb");
	writeln!(stdin, "whatis 1").unwrap();
	lines.wait("type = num");
	writeln!(stdin).unwrap();
	writeln!(stdin).unwrap();
	writeln!(stdin, "break main.dm:3").unwrap();
	lines.wait("Breakpoint 1 at main.dm:3.");
	writeln!(stdin).unwrap();
	writeln!(stdin, "info breakpoints\nquit").unwrap();
	let status = child.wait().unwrap();
	let printed = lines.rest();
	assert_eq!(status.code(), Some(0), "{}", printed);
	assert_eq!(printed.matches("type = num").count(), 3, "{}", printed);
	assert_eq!(count(&world, "Render"), 3, "{:#?}", world.requests());
	assert_eq!(count(&world, "BreakpointSet"), 1, "{:#?}", world.requests());
	assert!(!printed.contains("Breakpoint 2"), "{}", printed);
}

#[test]
fn stops_after_a_reboot_are_not_taken_for_stale_ones() {
	let (_dir, dmb) = code("stale");
	let state = State::default();
	let mut stand_in = StandIn::new(answers(&dmb, state.clone()));
	let pid = stand_in.spawn();
	let mut child = repl(pid, &[]);
	let mut stdin = child.stdin.take().unwrap();
	let first = stand_in.world();
	let mut lines = Lines::of(&mut child);
	lines.wait("Attached to main.dmb");
	writeln!(stdin, "break main.dm:3").unwrap();
	lines.wait("Breakpoint 1 at main.dm:3.");
	for n in 0..5 {
		first.event(Response::Notification {
			message: format!("note {}", n)
		});
	}
	let claim = claim_of(&first);
	*state.paused.lock().unwrap() = Some(stop(vec![claim]));
	first.event(Response::BreakpointHit(stop(vec![claim])));
	lines.wait("Breakpoint 1, /proc/main(n = 5)");
	writeln!(stdin, "c&").unwrap();
	wait_request(&first, "Continue");
	state.loads.store(2, Ordering::SeqCst);
	first.event(Response::Disconnect);
	first.close();
	let second = stand_in.world();
	lines.wait("World rebooted (load 2).");
	wait_request(&second, "BreakpointSet");
	let claim = claim_of(&second);
	*state.paused.lock().unwrap() = Some(stop(vec![claim]));
	second.event(Response::BreakpointHit(stop(vec![claim])));
	let before = lines.1.iter().filter(|line| line.contains("Breakpoint 1, /proc/main")).count();
	let deadline = Instant::now() + LATE;
	while lines.1.iter().filter(|line| line.contains("Breakpoint 1, /proc/main")).count() == before {
		assert!(
			Instant::now() < deadline,
			"the first stop after the reboot was ignored:\n{}",
			lines.1.join("\n")
		);
		if let Ok(line) = lines.0.recv_timeout(Duration::from_millis(100)) {
			lines.1.push(line);
		}
	}
	writeln!(stdin, "quit").unwrap();
	child.wait().unwrap();
}

use std::{
	collections::HashMap,
	io,
	ops::ControlFlow,
	sync::{
		atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
		mpsc, Arc, Mutex
	},
	time::{Duration, Instant}
};

use auxtools_cli::{
	client::{
		ops::{Ending, Trigger},
		Client, Heard, Listener, Lost
	},
	local::{self, Stream}
};
use auxtools_protocol::{BreakpointReason, DataChange, InstructionRef, Request, RequestId, Response, Stop};
use dap_types::{ContinuedEvent, StoppedEvent as Reasons};

use crate::{
	adapter::Input,
	dap::{self, Output}
};

#[derive(Default, Clone)]
pub struct LastError {
	pub message: String,
	pub caught: bool
}

pub const fn error_kind(caught: bool) -> &'static str {
	if caught {
		"caught runtime error"
	} else {
		"runtime error"
	}
}

#[derive(Clone)]
pub struct SetBreakpoint {
	pub client_id: i64,
	pub world_id: u32,
	pub at: Option<InstructionRef>,
	pub file: Option<String>,
	pub line: Option<u32>,
	pub trigger: Trigger,
	pub log: Option<String>,
	pub watch: Option<u32>
}

fn changes_text(changes: &[DataChange]) -> String {
	changes
		.iter()
		.map(|change| format!("{} changed from {} to {}", change.name, change.old, change.new))
		.collect::<Vec<_>>()
		.join("\n")
}

pub const INSTRUCTION_BREAKPOINTS: &str = "<instructions>";

pub type SetBreakpoints = Arc<Mutex<HashMap<String, Vec<SetBreakpoint>>>>;

fn announce_stop(out: &Output, last_error: &Mutex<LastError>, set: &SetBreakpoints, stop: Stop) {
	let mut description = None;
	let mut text = None;
	let mut hit = vec![];
	let reason = match stop.reason {
		BreakpointReason::Step => Reasons::REASON_STEP,
		BreakpointReason::Pause => Reasons::REASON_PAUSE,
		BreakpointReason::Breakpoint => {
			let mut by_instruction = true;
			for (key, breakpoints) in set.lock().unwrap().iter() {
				let exact = key == INSTRUCTION_BREAKPOINTS;
				let paused = |breakpoint: &&SetBreakpoint| breakpoint.at.is_some() && stop.paused_by.contains(&breakpoint.world_id);
				for breakpoint in breakpoints.iter().filter(paused) {
					hit.push(breakpoint.client_id);
					by_instruction &= exact;
				}
			}
			hit.sort_unstable();
			if by_instruction && !hit.is_empty() {
				"instruction breakpoint"
			} else {
				Reasons::REASON_BREAKPOINT
			}
		}
		BreakpointReason::Runtime { message, caught } => {
			*last_error.lock().unwrap() = LastError {
				message: message.clone(),
				caught
			};
			description = Some(message);
			text = Some(error_kind(caught).to_owned());
			Reasons::REASON_EXCEPTION
		}
		BreakpointReason::Data { changes } => {
			hit = set
				.lock()
				.unwrap()
				.values()
				.flatten()
				.filter(|breakpoint| breakpoint.watch.is_some_and(|watch| changes.iter().any(|change| change.id == watch)))
				.map(|breakpoint| breakpoint.client_id)
				.collect();
			hit.sort_unstable();
			out.console(changes_text(&changes));
			description = changes
				.first()
				.map(|change| format!("{} changed: {} → {}", change.name, change.old, change.new));
			"data breakpoint"
		}
	};
	out.event(dap::StoppedEvent {
		reason: reason.to_owned(),
		description,
		text,
		threadId: stop.thread.into(),
		allThreadsStopped: true,
		hitBreakpointIds: hit
	});
}

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

const GOODBYE_TIMEOUT: Duration = Duration::from_secs(2);

const LEAVING_TIMEOUT: Duration = Duration::from_secs(2);

const LEAVING_LOOK: Duration = Duration::from_millis(50);

struct ToAdapter {
	generation: u64,
	debugging: bool,
	out: Arc<Output>,
	inputs: mpsc::Sender<Input>,
	last_heartbeat: Arc<Mutex<Option<Instant>>>,
	reboot_request: Arc<AtomicU64>,
	reboot_declined: Arc<AtomicBool>,
	ended: Option<&'static str>
}

impl ToAdapter {
	fn input(&mut self, number: u64, event: Response) -> ControlFlow<(), Option<Input>> {
		let generation = self.generation;
		ControlFlow::Continue(Some(match event {
			Response::Disconnect => {
				self.ended = Some("the debug server disconnected");
				return ControlFlow::Break(());
			}

			Response::Unavailable { reason } => {
				let _ = self.inputs.send(Input::Unavailable { generation, reason });
				self.ended = Some("debugger initialization failed");
				return ControlFlow::Break(());
			}

			Response::ShuttingDown => Input::ShuttingDown { generation },

			Response::Notification { message } | Response::ConditionFailed { message } => {
				self.out.console(message);
				return ControlFlow::Continue(None);
			}

			Response::BreakpointHit { .. } | Response::Resumed if !self.debugging => return ControlFlow::Continue(None),

			Response::BreakpointHit(stop) => Input::Stopped { generation, stop, number },

			Response::Log { message, file, line, .. } => Input::Logged { message, file, line },

			Response::WatchEnded { id, reason } => Input::WatchEnded { generation, id, reason },

			Response::CodeChanged if self.debugging => Input::CodeChanged { generation },

			Response::Journaled(entry) => {
				if let Some(text) = crate::adapter::reload_by_another(&entry) {
					self.out.console(text);
				}
				return ControlFlow::Continue(None);
			}

			Response::Resumed => Input::Resumed { generation, number },

			Response::EvalFinished { result, outer } if self.debugging => Input::EvalFinished {
				generation,
				result,
				outer,
				number
			},

			Response::CoverageEnded(recorded) => {
				self.out.coverage(recorded);
				return ControlFlow::Continue(None);
			}

			Response::StepEnded => return ControlFlow::Continue(None),

			_ => return ControlFlow::Continue(None)
		}))
	}
}

impl Listener for ToAdapter {
	fn event(&mut self, number: u64, event: Response) -> ControlFlow<()> {
		if let Some(input) = self.input(number, event)? {
			if self.inputs.send(input).is_err() {
				self.ended = Some("adapter event receiver closed");
				return ControlFlow::Break(());
			}
		}
		ControlFlow::Continue(())
	}

	fn reply(&mut self, to: RequestId, response: &Response) {
		if to != 0 && self.reboot_request.load(Ordering::Acquire) == to && !matches!(response, Response::Eval(Err(error)) if error.still_running) {
			self.reboot_request.store(0, Ordering::Release);
			self.reboot_declined.store(true, Ordering::Release);
			let _ = self.inputs.send(Input::RebootDeclined { generation: self.generation });
		}
	}

	fn heartbeat(&mut self) {
		*self.last_heartbeat.lock().unwrap() = Some(Instant::now());
	}

	fn closed(self: Box<Self>, error: Option<io::Error>) {
		let reason = match (self.ended, error) {
			(Some(reason), _) => reason.to_owned(),
			(None, Some(error)) => format!("the connection closed: {}", error),
			(None, None) => "response receiver closed".to_owned()
		};
		let _ = self.inputs.send(Input::ConnectionClosed {
			generation: self.generation,
			reason
		});
	}
}

fn lost(lost: Lost) -> String {
	match lost {
		Lost::Unsent(e) => format!("could not reach the world: {}", e),
		Lost::Closed => "the world disconnected".to_owned(),
		Lost::Incompatible(theirs) => local::incompatible(theirs).to_string()
	}
}

fn inactivity_deadline(sent: Instant, last_heartbeat: Option<Instant>, timeout: Duration) -> Instant {
	let active = match last_heartbeat {
		Some(seen) if seen > sent => seen,
		_ => sent
	};
	active + timeout
}

pub struct Debuggee {
	client: Client,
	stopped: Arc<AtomicBool>,
	out: Arc<Output>,
	last_error: Arc<Mutex<LastError>>,
	set: SetBreakpoints,
	thread: Arc<AtomicU32>,
	last_heartbeat: Arc<Mutex<Option<Instant>>>,
	reboot_request: Arc<AtomicU64>,
	reboot_declined: Arc<AtomicBool>,
	response_timeout: Duration,
	leaving_timeout: Duration,
	caught_up: bool,
	stops: u32,
	resumed_after: u64,
	ignore_events_until: u64,
	eval_outer: Option<(LastError, u32)>,
	lost: bool,
	pub generation: u64
}

impl Debuggee {
	pub fn new(
		stream: Stream,
		generation: u64,
		debugging: bool,
		out: Arc<Output>,
		inputs: mpsc::Sender<Input>,
		last_error: Arc<Mutex<LastError>>,
		set: SetBreakpoints
	) -> Result<Self, String> {
		Self::with_timeouts(
			stream,
			generation,
			debugging,
			out,
			inputs,
			last_error,
			set,
			RESPONSE_TIMEOUT,
			LEAVING_TIMEOUT
		)
	}

	#[allow(clippy::too_many_arguments)]
	fn with_timeouts(
		stream: Stream,
		generation: u64,
		debugging: bool,
		out: Arc<Output>,
		inputs: mpsc::Sender<Input>,
		last_error: Arc<Mutex<LastError>>,
		set: SetBreakpoints,
		response_timeout: Duration,
		leaving_timeout: Duration
	) -> Result<Self, String> {
		let last_heartbeat = Arc::new(Mutex::new(None));
		let reboot_request = Arc::new(AtomicU64::new(0));
		let reboot_declined = Arc::new(AtomicBool::new(false));
		let listener = ToAdapter {
			generation,
			debugging,
			out: out.clone(),
			inputs,
			last_heartbeat: last_heartbeat.clone(),
			reboot_request: reboot_request.clone(),
			reboot_declined: reboot_declined.clone(),
			ended: None
		};
		Ok(Self {
			client: Client::listened_to(stream, listener).map_err(|e| e.to_string())?,
			stopped: Arc::new(AtomicBool::new(false)),
			out,
			last_error,
			set,
			thread: Arc::new(AtomicU32::new(0)),
			last_heartbeat,
			reboot_request,
			reboot_declined,
			response_timeout,
			leaving_timeout,
			caught_up: false,
			stops: 0,
			resumed_after: 0,
			ignore_events_until: 0,
			eval_outer: None,
			lost: false,
			generation
		})
	}

	pub fn stopped_at(&mut self, stop: Stop, number: u64) {
		if self.in_eval_stop() || self.caught_up || number <= self.resumed_after || number <= self.ignore_events_until {
			return;
		}
		self.stopped.store(true, Ordering::Relaxed);
		self.stops += 1;
		self.thread.store(stop.thread, Ordering::Relaxed);
		announce_stop(&self.out, &self.last_error, &self.set, stop);
	}

	pub fn resumed(&mut self, number: u64) {
		if self.in_eval_stop() || number <= self.ignore_events_until {
			return;
		}
		self.caught_up = false;
		if self.stopped.swap(false, Ordering::Relaxed) {
			self.continued();
		}
	}

	pub fn gone(&mut self) {
		if self.stopped.swap(false, Ordering::Relaxed) {
			self.continued();
		}
	}

	fn continued(&self) {
		self.out.event(ContinuedEvent {
			threadId: self.thread.load(Ordering::Relaxed).into(),
			allThreadsContinued: Some(true)
		});
	}

	pub fn catch_up_on_pause(&mut self, leaving: Option<&AtomicBool>) -> Result<(), String> {
		let Response::Status { paused: Some(stop) } = self.request(&Request::Status, leaving)? else {
			return Ok(());
		};
		if !self.stopped.swap(true, Ordering::Relaxed) {
			self.caught_up = true;
			self.stops += 1;
			self.thread.store(stop.thread, Ordering::Relaxed);
			announce_stop(&self.out, &self.last_error, &self.set, stop);
		}
		Ok(())
	}

	pub const fn in_eval_stop(&self) -> bool {
		self.eval_outer.is_some()
	}

	pub fn enter_eval_stop(&mut self, stop: Stop, after: u64) {
		let outer_error = self.last_error.lock().unwrap().clone();
		let outer_thread = self.thread.load(Ordering::Relaxed);
		self.eval_outer = Some((outer_error, outer_thread));
		self.ignore_events_until = self.ignore_events_until.max(after);
		self.caught_up = false;
		self.stopped.store(true, Ordering::Relaxed);
		self.stops += 1;
		self.thread.store(stop.thread, Ordering::Relaxed);
		announce_stop(&self.out, &self.last_error, &self.set, stop);
	}

	pub fn leave_eval_stop(&mut self, outer: Option<Stop>, emit_continued: bool, after: u64) {
		let (outer_error, outer_thread) = self.eval_outer.take().unwrap_or_default();
		self.ignore_events_until = self.ignore_events_until.max(after);
		self.caught_up = false;
		self.stops += 1;
		*self.last_error.lock().unwrap() = outer_error;
		match outer {
			Some(stop) => {
				self.stopped.store(true, Ordering::Relaxed);
				self.thread.store(stop.thread, Ordering::Relaxed);
				announce_stop(&self.out, &self.last_error, &self.set, stop);
			}
			None => {
				self.stopped.store(false, Ordering::Relaxed);
				self.thread.store(outer_thread, Ordering::Relaxed);
				if emit_continued {
					self.continued();
				}
			}
		}
	}

	pub fn request_interactive(&mut self, request: &Request, leaving: Option<&AtomicBool>) -> Result<(Response, u64), String> {
		let result = self.request_with_after(request, leaving);
		if result.is_err() && !self.lost {
			self.lost = true;
			self.client.hang_up();
		}
		result
	}

	pub const fn stop_number(&self) -> u32 {
		self.stops
	}

	pub fn stopped(&self) -> bool {
		self.stopped.load(Ordering::Relaxed)
	}

	pub const fn lost(&self) -> bool {
		self.lost
	}

	fn lose(&mut self, why: Lost) -> String {
		self.lost = true;
		lost(why)
	}

	pub fn leave(&mut self) {
		if self.client.leave().is_ok() {
			self.client.closed_by(Instant::now() + GOODBYE_TIMEOUT);
		}
	}

	pub fn send(&mut self, request: &Request) -> Result<(), String> {
		self.client.tell(request, None).map(|_| ()).map_err(|why| self.lose(why))
	}

	pub fn end(&mut self, ending: Ending) -> Result<(), String> {
		if ending == Ending::Reboot {
			let reboot_request = self.reboot_request.clone();
			self.reboot_declined.store(false, Ordering::Release);
			self.client
				.tell_with(&ending.request(), None, |id| reboot_request.store(id, Ordering::Release))
				.map(|_| ())
				.map_err(|why| self.lose(why))
		} else {
			self.send(&ending.request())
		}
	}

	pub fn take_reboot_declined(&self) -> bool {
		self.reboot_declined.swap(false, Ordering::AcqRel)
	}

	pub fn request(&mut self, request: &Request, leaving: Option<&AtomicBool>) -> Result<Response, String> {
		self.request_with_after(request, leaving).map(|(response, _)| response)
	}

	fn request_with_after(&mut self, request: &Request, leaving: Option<&AtomicBool>) -> Result<(Response, u64), String> {
		let resumes = matches!(request, Request::Continue { .. });
		let sent = Instant::now();
		let initial_deadline = sent + self.response_timeout;
		let Some(id) = self.client.ask(request, Some(initial_deadline)).map_err(|why| self.lose(why))? else {
			return Err("debug server response timed out".to_owned());
		};
		loop {
			let now = Instant::now();
			let deadline = inactivity_deadline(sent, *self.last_heartbeat.lock().unwrap(), self.response_timeout);
			let left = leaving.is_some_and(|leaving| leaving.load(Ordering::Relaxed));
			let until = match leaving {
				Some(_) if left => deadline.min(sent + self.leaving_timeout),
				Some(_) => deadline.min(now + LEAVING_LOOK),
				None => deadline
			};
			match self.client.hear(Some(until)).map_err(|why| self.lose(why))? {
				Some(Heard::Answer { to, response, after }) if to == id => {
					if resumes && matches!(response, Response::Ack) {
						self.caught_up = false;
						self.stopped.store(false, Ordering::Relaxed);
						self.resumed_after = after;
					}
					return Ok((response, after));
				}
				Some(_) => {}
				None => {
					let now = Instant::now();
					let deadline = inactivity_deadline(sent, *self.last_heartbeat.lock().unwrap(), self.response_timeout);
					let left = leaving.is_some_and(|leaving| leaving.load(Ordering::Relaxed));
					let leaving_expired = left && now >= sent + self.leaving_timeout;
					if !leaving_expired && now < deadline {
						continue;
					}
					self.client.give_up(id);
					return Err(if now < deadline {
						"stopped waiting for the debug server: the client asked to disconnect".to_owned()
					} else {
						"debug server response timed out".to_owned()
					});
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{
		sync::{
			atomic::{AtomicBool, Ordering},
			mpsc, Arc
		},
		time::{Duration, Instant}
	};

	use auxtools_cli::{client::ops::Ending, local::Stream};
	use auxtools_protocol::{BreakpointReason, ClientMessage, EvalError, InstructionRef, ProcRef, Request, Response, ServerMessage, Stop};
	use interprocess::local_socket::{prelude::*, GenericNamespaced, ListenerOptions};

	use super::{Debuggee, Input, LEAVING_TIMEOUT, RESPONSE_TIMEOUT};
	use crate::dap::Output;

	fn read_request(stream: &mut Stream) -> ClientMessage {
		auxtools_protocol::read(stream).unwrap()
	}

	fn answer(stream: &mut Stream, to: &ClientMessage, response: &Response) {
		auxtools_protocol::write(stream, &ServerMessage::answer(to.id, response)).unwrap();
	}

	#[test]
	fn an_answer_nobody_waited_for_isnt_taken_for_the_next() {
		let name = format!("auxtools-cli-test-{}", std::process::id());
		let listener = ListenerOptions::new()
			.name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
			.create_sync()
			.unwrap();
		let client = Stream::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).unwrap();
		let mut world = listener.accept().unwrap();

		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::new(client, 1, true, Arc::new(Output::new()), inputs, Default::default(), Default::default()).unwrap();
		debuggee.end(Ending::Stop).unwrap();
		let answering = std::thread::spawn(move || {
			let eval = read_request(&mut world);
			assert!(matches!(eval.request, Request::Eval { .. }));
			let pause = read_request(&mut world);
			assert!(matches!(pause.request, Request::Pause));
			assert_ne!(eval.id, pause.id);
			let slept = EvalError {
				message: "world/Del() slept".to_owned(),
				still_running: true
			};
			answer(&mut world, &eval, &Response::Eval(Err(slept)));
			answer(&mut world, &pause, &Response::Ack);
			let status = read_request(&mut world);
			assert!(matches!(status.request, Request::Status));
			answer(&mut world, &eval, &Response::Ack);
			auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Ack)).unwrap();
			answer(&mut world, &status, &Response::Status { paused: None });
			world
		});
		let answer = debuggee.request(&Request::Pause, None).unwrap();
		assert!(matches!(answer, Response::Ack), "{:?}", answer);
		let answer = debuggee.request(&Request::Status, None).unwrap();
		assert!(matches!(answer, Response::Status { paused: None }), "{:?}", answer);
		answering.join().unwrap();
	}

	#[test]
	fn a_request_is_not_waited_out_once_the_client_asks_to_disconnect() {
		let name = format!("auxtools-cli-test-leaving-{}", std::process::id());
		let listener = ListenerOptions::new()
			.name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
			.create_sync()
			.unwrap();
		let client = Stream::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).unwrap();
		let mut world = listener.accept().unwrap();

		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::new(client, 1, true, Arc::new(Output::new()), inputs, Default::default(), Default::default()).unwrap();
		let leaving = Arc::new(AtomicBool::new(false));
		let asked = {
			let leaving = leaving.clone();
			std::thread::spawn(move || {
				let eval = read_request(&mut world);
				assert!(matches!(eval.request, Request::Eval { .. }));
				std::thread::sleep(Duration::from_millis(200));
				leaving.store(true, Ordering::Relaxed);
				(world, eval)
			})
		};
		let started = Instant::now();
		let stuck = Request::Eval {
			frame_id: None,
			command: "forever()".to_owned(),
			ending: false
		};
		let error = debuggee.request(&stuck, Some(&leaving)).unwrap_err();
		assert_eq!(error, "stopped waiting for the debug server: the client asked to disconnect");
		let waited = started.elapsed();
		assert!(waited >= LEAVING_TIMEOUT && waited < LEAVING_TIMEOUT * 3, "{:?}", waited);

		let (mut world, eval) = asked.join().unwrap();
		let answering = std::thread::spawn(move || {
			let status = read_request(&mut world);
			let done = EvalError {
				message: "done".to_owned(),
				still_running: false
			};
			answer(&mut world, &eval, &Response::Eval(Err(done)));
			answer(&mut world, &status, &Response::Status { paused: None });
			world
		});
		let answer = debuggee.request(&Request::Status, Some(&leaving)).unwrap();
		assert!(matches!(answer, Response::Status { paused: None }), "{:?}", answer);
		assert!(started.elapsed() < RESPONSE_TIMEOUT);
		answering.join().unwrap();
	}

	fn pair(label: &str) -> (Stream, Stream) {
		let name = format!("auxtools-cli-test-{}-{}", label, std::process::id());
		let listener = ListenerOptions::new()
			.name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
			.create_sync()
			.unwrap();
		let client = Stream::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).unwrap();
		let world = listener.accept().unwrap();
		(client, world)
	}

	#[test]
	fn inactivity_deadline_renews_only_for_heartbeats_after_send() {
		let sent = Instant::now();
		let timeout = Duration::from_secs(60);
		assert_eq!(super::inactivity_deadline(sent, None, timeout), sent + timeout);
		assert_eq!(super::inactivity_deadline(sent, Some(sent), timeout), sent + timeout);
		if let Some(earlier) = sent.checked_sub(Duration::from_secs(5)) {
			assert_eq!(super::inactivity_deadline(sent, Some(earlier), timeout), sent + timeout);
		}
		let later = sent + Duration::from_secs(10);
		assert_eq!(super::inactivity_deadline(sent, Some(later), timeout), later + timeout);
	}

	#[test]
	fn heartbeats_keep_a_busy_adapter_request_alive_until_answer_or_silence() {
		let (client, mut world) = pair("hb-renew");
		let (inputs, heard) = mpsc::channel();
		let timeout = Duration::from_millis(200);
		let mut debuggee = Debuggee::with_timeouts(
			client,
			1,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			timeout,
			Duration::from_millis(120)
		)
		.unwrap();

		let answering = std::thread::spawn(move || {
			let first = read_request(&mut world);
			for _ in 0..8 {
				std::thread::sleep(Duration::from_millis(60));
				auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Heartbeat)).unwrap();
			}
			answer(&mut world, &first, &Response::Status { paused: None });

			let _second = read_request(&mut world);
			for _ in 0..3 {
				std::thread::sleep(Duration::from_millis(60));
				auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Heartbeat)).unwrap();
			}
			world
		});

		let started = Instant::now();
		let reply = debuggee.request(&Request::Status, None).unwrap();
		assert!(matches!(reply, Response::Status { paused: None }), "{:?}", reply);
		assert!(started.elapsed() >= timeout * 2);
		assert!(heard.try_recv().is_err());

		let second_start = Instant::now();
		let error = debuggee.request(&Request::Status, None).unwrap_err();
		assert_eq!(error, "debug server response timed out");
		assert!(second_start.elapsed() >= timeout + Duration::from_millis(150));
		let _world = answering.join().unwrap();
	}

	#[test]
	fn heartbeats_cannot_extend_disconnect_eof_or_unrelated_connections() {
		let (client, mut world) = pair("hb-leaving");
		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::with_timeouts(
			client,
			1,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			Duration::from_millis(300),
			Duration::from_millis(120)
		)
		.unwrap();

		let leaving = Arc::new(AtomicBool::new(false));
		let stop = Arc::new(AtomicBool::new(false));
		let flag = leaving.clone();
		let stop_beating = stop.clone();
		let world_thread = std::thread::spawn(move || {
			let _ = read_request(&mut world);
			flag.store(true, Ordering::Relaxed);
			while !stop_beating.load(Ordering::Relaxed) {
				if auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Heartbeat)).is_err() {
					break;
				}
				std::thread::sleep(Duration::from_millis(30));
			}
			world
		});

		let started = Instant::now();
		let error = debuggee.request(&Request::Status, Some(&leaving)).unwrap_err();
		assert_eq!(error, "stopped waiting for the debug server: the client asked to disconnect");
		assert!(started.elapsed() < Duration::from_millis(600), "{:?}", started.elapsed());
		stop.store(true, Ordering::Relaxed);
		let _ = world_thread.join().unwrap();

		let (client, world) = pair("hb-eof");
		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::with_timeouts(
			client,
			2,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			Duration::from_secs(5),
			Duration::from_secs(2)
		)
		.unwrap();
		let closer = std::thread::spawn(move || {
			let mut world = world;
			let _ = read_request(&mut world);
			drop(world);
		});
		let started = Instant::now();
		let error = debuggee.request(&Request::Status, None).unwrap_err();
		assert_eq!(error, "the world disconnected");
		assert!(started.elapsed() < Duration::from_secs(2));
		closer.join().unwrap();

		let (client, mut world) = pair("hb-pre");
		let (inputs, _heard) = mpsc::channel();
		let timeout = Duration::from_millis(120);
		let mut debuggee = Debuggee::with_timeouts(
			client,
			3,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			timeout,
			Duration::from_millis(100)
		)
		.unwrap();
		auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Heartbeat)).unwrap();
		let seen_before = Instant::now() + Duration::from_secs(1);
		while debuggee.last_heartbeat.lock().unwrap().is_none() {
			assert!(Instant::now() < seen_before);
			std::thread::sleep(Duration::from_millis(10));
		}
		std::thread::sleep(Duration::from_millis(30));
		let started = Instant::now();
		let error = debuggee.request(&Request::Status, None).unwrap_err();
		assert_eq!(error, "debug server response timed out");
		assert!(started.elapsed() < timeout * 3, "{:?}", started.elapsed());
	}

	#[test]
	fn interactive_request_timeout_closes_the_connection() {
		let (client, mut world) = pair("interactive-timeout");
		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::with_timeouts(
			client,
			4,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			Duration::from_millis(80),
			Duration::from_millis(80)
		)
		.unwrap();

		let (closed_tx, closed_rx) = mpsc::channel();
		let server = std::thread::spawn(move || {
			let _ = read_request(&mut world);
			let _ = closed_tx.send(auxtools_protocol::read::<ClientMessage>(&mut world).is_err());
		});
		let error = debuggee
			.request_interactive(&Request::FinishEval { token: 1, abandon: false }, None)
			.unwrap_err();
		assert_eq!(error, "debug server response timed out");
		assert!(debuggee.lost());
		let closed = closed_rx
			.recv_timeout(Duration::from_secs(2))
			.expect("server did not see the connection close after timeout");
		assert!(closed, "server read an unexpected message after timeout");
		drop(debuggee);
		server.join().unwrap();
	}

	fn sample_stop(reason: BreakpointReason, thread: u32) -> Stop {
		Stop {
			reason,
			thread,
			at: InstructionRef {
				proc: ProcRef {
					path: "/proc/test".to_owned(),
					override_id: 0
				},
				offset_words: 0
			},
			paused_by: vec![]
		}
	}

	#[test]
	fn rejected_continue_keeps_stopped_state() {
		let (client, mut world) = pair("continue-busy");
		let (inputs, _heard) = mpsc::channel();
		let mut debuggee = Debuggee::with_timeouts(
			client,
			5,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			Duration::from_secs(2),
			Duration::from_secs(2)
		)
		.unwrap();
		debuggee.stopped_at(sample_stop(BreakpointReason::Breakpoint, 0), 1);
		assert!(debuggee.stopped());

		let server = std::thread::spawn(move || {
			let msg = read_request(&mut world);
			auxtools_protocol::write(
				&mut world,
				&ServerMessage::answer(msg.id, &Response::EvalBusy {
					message: "another client is inspecting an evaluation runtime error".to_owned()
				})
			)
			.unwrap();
		});
		let response = debuggee
			.request(
				&Request::Continue {
					kind: auxtools_protocol::ContinueKind::Continue
				},
				None
			)
			.unwrap();
		assert!(matches!(response, Response::EvalBusy { .. }));
		assert!(debuggee.stopped(), "EvalBusy on Continue cleared stopped state");
		server.join().unwrap();
	}

	#[test]
	fn queued_outer_events_before_eval_paused_are_suppressed() {
		let (client, mut world) = pair("eval-watermark");
		let (inputs, heard) = mpsc::channel();
		let mut debuggee = Debuggee::with_timeouts(
			client,
			6,
			true,
			Arc::new(Output::new()),
			inputs,
			Default::default(),
			Default::default(),
			Duration::from_secs(2),
			Duration::from_secs(2)
		)
		.unwrap();

		let server = std::thread::spawn(move || {
			let msg = read_request(&mut world);
			auxtools_protocol::write(
				&mut world,
				&ServerMessage::event(&Response::BreakpointHit(sample_stop(BreakpointReason::Pause, 7)))
			)
			.unwrap();
			auxtools_protocol::write(&mut world, &ServerMessage::event(&Response::Resumed)).unwrap();
			auxtools_protocol::write(
				&mut world,
				&ServerMessage::answer(msg.id, &Response::EvalPaused {
					token: 3,
					stop: sample_stop(
						BreakpointReason::Runtime {
							message: "boom".to_owned(),
							caught: false
						},
						0
					)
				})
			)
			.unwrap();
		});

		let (response, after) = debuggee
			.request_interactive(
				&Request::EvalInteractive {
					frame_id: None,
					command: "fail()".to_owned(),
					filter: auxtools_protocol::RuntimeFilter::default()
				},
				None
			)
			.unwrap();
		let Response::EvalPaused { stop, .. } = response else {
			panic!("expected EvalPaused");
		};
		assert!(after >= 2, "watermark did not count queued events: {}", after);
		debuggee.enter_eval_stop(stop, after);
		let stops_before = debuggee.stop_number();
		for _ in 0..2 {
			match heard.recv_timeout(Duration::from_secs(1)).unwrap() {
				Input::Stopped { stop, number, .. } => debuggee.stopped_at(stop, number),
				Input::Resumed { number, .. } => debuggee.resumed(number),
				_ => {}
			}
		}
		assert!(debuggee.stopped());
		assert_eq!(debuggee.stop_number(), stops_before);

		debuggee.leave_eval_stop(None, false, after);
		assert!(!debuggee.stopped());
		debuggee.stopped_at(sample_stop(BreakpointReason::Pause, 7), after);
		assert!(!debuggee.stopped(), "stale pre-eval stop applied after leaving eval stop");
		debuggee.stopped_at(sample_stop(BreakpointReason::Pause, 7), after + 1);
		assert!(debuggee.stopped(), "fresh stop after eval was ignored");
		server.join().unwrap();
	}
}

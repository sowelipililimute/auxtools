use std::{
	io::{self, Read, Write},
	path::{Path, PathBuf},
	sync::{
		atomic::{AtomicBool, Ordering},
		mpsc::{self, RecvTimeoutError},
		Arc, OnceLock
	},
	thread::JoinHandle,
	time::{Duration, Instant}
};

pub use interprocess::local_socket::Stream;
use interprocess::{
	local_socket::{prelude::*, ConnectOptions, GenericNamespaced},
	ConnectWaitMode
};

use auxtools_protocol::{old_socket_name, world_socket_name, Hello, Request, Response, LAST_NAMED_PROTOCOL, PROTOCOL_VERSION};

use crate::client::{Client, Heard, Lost};

pub fn world_name(pid: u32) -> String {
	world_socket_name(pid)
}

fn connect_to(name: String) -> io::Result<Stream> {
	ConnectOptions::new()
		.name(name.to_ns_name::<GenericNamespaced>()?)
		.wait_mode(ConnectWaitMode::Timeout(Duration::from_secs(1)))
		.connect_sync()
}

pub fn connect(pid: u32) -> io::Result<Stream> {
	let (stream, hello) = read_hello(open(pid)?)?;
	if hello.protocol != PROTOCOL_VERSION {
		return Err(incompatible(hello.protocol));
	}
	Ok(stream)
}

pub fn open(pid: u32) -> io::Result<Stream> {
	connect_to(world_name(pid)).map_err(|e| auxtools3_protocol(pid).map_or_else(|| not_listening(e), incompatible))
}

fn not_listening(e: io::Error) -> io::Error {
	io::Error::new(e.kind(), format!("no debug server is listening: {}", e))
}

pub fn incompatible(theirs: u32) -> io::Error {
	io::Error::other(format!(
		"the world uses debug protocol {}, while this auxtools uses protocol {}. Use the auxtools version that started the world, or restart the \
		 world with this one.",
		theirs, PROTOCOL_VERSION
	))
}

const HELLO_PATIENCE: Duration = Duration::from_secs(5);

fn read_hello(stream: Stream) -> io::Result<(Stream, Hello)> {
	let connection = Shared::new(stream);
	let (sender, receiver) = std::sync::mpsc::channel();
	let mut reader = connection.clone();
	std::thread::Builder::new().name("world hello".to_owned()).spawn(move || {
		let hello = auxtools_protocol::read_hello(&mut reader);
		drop(reader);
		let _ = sender.send(hello);
	})?;
	let Ok(hello) = receiver.recv_timeout(HELLO_PATIENCE) else {
		connection.hang_up();
		return Err(io::Error::new(
			io::ErrorKind::TimedOut,
			format!("the debug server did not send its handshake within {} seconds", HELLO_PATIENCE.as_secs())
		));
	};
	let hello = hello?;
	let stream = connection
		.into_stream()
		.ok_or_else(|| io::Error::other("the connection is still being read"))?;
	Ok((stream, hello))
}

fn auxtools3_protocol(pid: u32) -> Option<u32> {
	(1..=LAST_NAMED_PROTOCOL)
		.rev()
		.find(|version| connect_to(old_socket_name(*version, pid)).is_ok())
}

#[derive(Clone)]
pub struct Shared(Arc<Connection>);

struct Connection {
	#[cfg(unix)]
	stream: Stream,
	#[cfg(windows)]
	stream: std::sync::RwLock<Option<Stream>>,
	hung_up: AtomicBool
}

impl Shared {
	pub fn new(stream: Stream) -> Self {
		Self(Arc::new(Connection {
			#[cfg(unix)]
			stream,
			#[cfg(windows)]
			stream: std::sync::RwLock::new(Some(stream)),
			hung_up: AtomicBool::new(false)
		}))
	}

	fn into_stream(self) -> Option<Stream> {
		let connection = Arc::into_inner(self.0)?;
		#[cfg(unix)]
		{
			Some(connection.stream)
		}
		#[cfg(windows)]
		{
			connection.stream.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
		}
	}

	pub fn hang_up(&self) {
		self.0.hung_up.store(true, Ordering::SeqCst);
		self.0.close();
	}
}

impl Connection {
	fn closed() -> io::Error {
		io::Error::new(io::ErrorKind::NotConnected, "the connection was closed")
	}

	fn check(&self) -> io::Result<()> {
		if self.hung_up.load(Ordering::SeqCst) {
			return Err(Self::closed());
		}
		Ok(())
	}

	#[cfg(unix)]
	fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
		self.check()?;
		(&self.stream).read(buf)
	}

	#[cfg(unix)]
	fn write(&self, buf: &[u8]) -> io::Result<usize> {
		self.check()?;
		(&self.stream).write(buf)
	}

	#[cfg(unix)]
	fn flush(&self) -> io::Result<()> {
		self.check()?;
		(&self.stream).flush()
	}

	#[cfg(unix)]
	fn close(&self) {
		use std::os::fd::{AsFd, AsRawFd};

		let Stream::UdSocket(socket) = &self.stream;
		unsafe {
			libc::shutdown(socket.as_fd().as_raw_fd(), libc::SHUT_RDWR);
		}
	}

	#[cfg(windows)]
	fn with_stream<T>(&self, op: impl FnOnce(&Stream) -> io::Result<T>) -> io::Result<T> {
		self.check()?;
		let guard = self.stream.read().unwrap_or_else(std::sync::PoisonError::into_inner);
		self.check()?;
		let Some(stream) = guard.as_ref() else {
			return Err(Self::closed());
		};
		let result = op(stream);
		drop(guard);
		result.or_else(|error| {
			self.check()?;
			Err(error)
		})
	}

	#[cfg(windows)]
	fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
		self.with_stream(|mut stream| stream.read(buf))
	}

	#[cfg(windows)]
	fn write(&self, buf: &[u8]) -> io::Result<usize> {
		self.with_stream(|mut stream| stream.write(buf))
	}

	#[cfg(windows)]
	fn flush(&self) -> io::Result<()> {
		self.with_stream(|mut stream| stream.flush())
	}

	#[cfg(windows)]
	fn skip_linger(stream: &Stream) {
		let Stream::NamedPipe(pipe) = stream;
		pipe.inner().assume_flushed();
	}

	#[cfg(windows)]
	fn cancel_io(stream: &Stream) {
		use std::os::windows::io::{AsHandle, AsRawHandle};

		let Stream::NamedPipe(pipe) = stream;
		unsafe {
			winapi::um::ioapiset::CancelIoEx(pipe.as_handle().as_raw_handle().cast(), std::ptr::null_mut());
		}
	}

	#[cfg(windows)]
	fn close(&self) {
		use std::sync::TryLockError;

		loop {
			match self.stream.try_write() {
				Ok(mut guard) => {
					let stream = guard.take();
					drop(guard);
					if let Some(stream) = stream {
						Self::skip_linger(&stream);
						drop(stream);
					}
					return;
				}
				Err(TryLockError::WouldBlock) => {
					match self.stream.try_read() {
						Ok(guard) => {
							if let Some(stream) = guard.as_ref() {
								Self::cancel_io(stream);
							}
						}
						Err(TryLockError::Poisoned(poisoned)) => {
							if let Some(stream) = poisoned.into_inner().as_ref() {
								Self::cancel_io(stream);
							}
						}
						Err(TryLockError::WouldBlock) => {}
					}
					std::thread::sleep(Duration::from_millis(1));
				}
				Err(TryLockError::Poisoned(poisoned)) => {
					let stream = poisoned.into_inner().take();
					if let Some(stream) = stream {
						Self::skip_linger(&stream);
						drop(stream);
					}
					return;
				}
			}
		}
	}
}

impl Read for Shared {
	fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
		self.0.read(buf)
	}
}

impl Write for Shared {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		self.0.write(buf)
	}

	fn flush(&mut self) -> io::Result<()> {
		self.0.flush()
	}
}

#[derive(Debug, serde::Serialize)]
pub struct World {
	pub pid: u32,
	pub program: String,
	pub dmb: Option<PathBuf>,
	pub args: Vec<String>,
	pub cwd: String,
	pub protocol: u32,
	pub compatible: bool,
	pub responsive: Option<bool>,
	pub unavailable: Option<String>
}

enum Probed {
	Info { args: Vec<String>, cwd: String },
	Unavailable(String),
	Incompatible(u32),
	Unanswered
}

pub const PROBE_PATIENCE: Duration = Duration::from_secs(5);

const TEST_PATIENCE_VAR: &str = "AUXTOOLS_TEST_PATIENCE";

pub fn test_patience(usual: Duration) -> Duration {
	static GIVEN: OnceLock<Option<Duration>> = OnceLock::new();
	let given = GIVEN.get_or_init(|| std::env::var(TEST_PATIENCE_VAR).ok()?.parse().ok().map(Duration::from_millis));
	given.map_or(usual, |given| given.min(usual))
}

pub fn worlds() -> Vec<World> {
	worlds_among(server_processes())
}

fn worlds_among(processes: Vec<(u32, String)>) -> Vec<World> {
	let until = Instant::now() + test_patience(PROBE_PATIENCE);
	let probes: Vec<_> = processes
		.into_iter()
		.map(|(pid, program)| {
			let answer = connect_to(world_name(pid)).ok().map(|stream| probe(stream, until));
			(pid, program, answer)
		})
		.collect();
	probes
		.into_iter()
		.filter_map(|(pid, program, answer)| {
			let unknown = |protocol, compatible, responsive| World {
				pid,
				program: program.clone(),
				dmb: None,
				args: vec![],
				cwd: String::new(),
				protocol,
				compatible,
				responsive,
				unavailable: None
			};
			match answer.map(|probe| probe.finished_by(until + PROBE_CLOSE_PATIENCE)) {
				Some(Ok(Ok(Probed::Info { args, cwd }))) => Some(World {
					pid,
					program: program.clone(),
					dmb: world_dmb(&args, &cwd),
					args,
					cwd,
					protocol: PROTOCOL_VERSION,
					compatible: true,
					responsive: Some(true),
					unavailable: None
				}),
				Some(Ok(Ok(Probed::Unavailable(why)))) => Some(World {
					unavailable: Some(why),
					..unknown(PROTOCOL_VERSION, true, Some(true))
				}),
				Some(Ok(Ok(Probed::Incompatible(protocol)))) => Some(unknown(protocol, false, None)),
				Some(Ok(Ok(Probed::Unanswered)) | Err(_)) => Some(unknown(PROTOCOL_VERSION, true, Some(false))),
				Some(Ok(Err(_))) | None => auxtools3_protocol(pid).map(|protocol| unknown(protocol, false, None))
			}
		})
		.collect()
}

const PROBE_CLOSE_PATIENCE: Duration = Duration::from_secs(1);

struct Probe {
	answer: mpsc::Receiver<io::Result<Probed>>,
	worker: JoinHandle<()>
}

impl Probe {
	fn finished_by(self, until: Instant) -> Result<io::Result<Probed>, RecvTimeoutError> {
		let answer = self.answer.recv_timeout(until.saturating_duration_since(Instant::now()))?;
		let _ = self.worker.join();
		Ok(answer)
	}
}

fn probe(stream: Stream, until: Instant) -> Probe {
	let (sender, answer) = mpsc::channel();
	let worker = std::thread::Builder::new()
		.name("world probe".to_owned())
		.spawn(move || {
			let answer = Client::probing(stream).and_then(|mut client| {
				let answer = probed(&mut client, until);
				let _ = client.leave();
				client.close();
				match answer {
					Ok(Some(probed)) => Ok(probed),
					Ok(None) => Ok(Probed::Unanswered),
					Err(Lost::Unsent(e)) => Err(e),
					Err(Lost::Closed | Lost::Incompatible(_)) => Err(io::Error::other("the world closed the connection"))
				}
			});
			let _ = sender.send(answer);
		})
		.expect("could not start thread");
	Probe { answer, worker }
}

fn probed(client: &mut Client, until: Instant) -> Result<Option<Probed>, Lost> {
	match client.tell(&Request::Watcher, Some(until)) {
		Ok(true) => {}
		Ok(false) => return Ok(None),
		Err(Lost::Incompatible(theirs)) => return Ok(Some(Probed::Incompatible(theirs))),
		Err(lost) => return Err(lost)
	}
	let asked = match client.ask(&Request::WorldInfo, Some(until)) {
		Ok(Some(asked)) => asked,
		Ok(None) => return Ok(None),
		Err(Lost::Incompatible(theirs)) => return Ok(Some(Probed::Incompatible(theirs))),
		Err(lost) => return Err(lost)
	};
	loop {
		match client.hear(Some(until))? {
			None => return Ok(None),
			Some(Heard::Answer {
				to,
				response: Response::WorldInfo { args, cwd, .. },
				..
			}) if to == asked => return Ok(Some(Probed::Info { args, cwd })),
			Some(Heard::Event(Response::Unavailable { reason })) => return Ok(Some(Probed::Unavailable(reason))),
			Some(Heard::Event(Response::Disconnect)) => return Err(Lost::Closed),
			_ => {}
		}
	}
}

pub fn world_dmb(args: &[String], cwd: &str) -> Option<PathBuf> {
	let dmb = args.iter().skip(1).find(|arg| arg.to_ascii_lowercase().ends_with(".dmb"))?;
	Some(Path::new(cwd).join(dmb))
}

#[cfg(unix)]
fn server_processes() -> Vec<(u32, String)> {
	let Ok(entries) = std::fs::read_dir("/proc") else {
		return vec![];
	};
	entries
		.filter_map(|entry| {
			let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
			let program = std::fs::read_to_string(format!("/proc/{}/comm", pid)).ok()?.trim().to_owned();
			(program == "DreamDaemon").then_some((pid, program))
		})
		.collect()
}

#[cfg(windows)]
fn server_processes() -> Vec<(u32, String)> {
	use winapi::um::{
		handleapi::{CloseHandle, INVALID_HANDLE_VALUE},
		tlhelp32::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS}
	};

	let mut found = vec![];
	unsafe {
		let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
		if snapshot == INVALID_HANDLE_VALUE {
			return found;
		}
		let mut entry: PROCESSENTRY32W = std::mem::zeroed();
		entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
		let mut more = Process32FirstW(snapshot, &mut entry) != 0;
		while more {
			let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
			let program = String::from_utf16_lossy(&entry.szExeFile[..len]);
			if ["dd.exe", "dreamdaemon.exe", "dreamseeker.exe"].contains(&program.to_ascii_lowercase().as_str()) {
				found.push((entry.th32ProcessID, program));
			}
			more = Process32NextW(snapshot, &mut entry) != 0;
		}
		CloseHandle(snapshot);
	}
	found
}

#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
	if unsafe { libc::kill(pid as i32, 0) } != 0 {
		return false;
	}
	let zombie = std::fs::read_to_string(format!("/proc/{}/stat", pid))
		.ok()
		.and_then(|stat| Some(stat.rsplit_once(") ")?.1.starts_with('Z')));
	zombie != Some(true)
}

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
	use winapi::{
		shared::winerror::WAIT_TIMEOUT,
		um::{handleapi::CloseHandle, processthreadsapi::OpenProcess, synchapi::WaitForSingleObject, winnt::SYNCHRONIZE}
	};

	unsafe {
		let process = OpenProcess(SYNCHRONIZE, 0, pid);
		if process.is_null() {
			return false;
		}
		let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
		CloseHandle(process);
		running
	}
}

pub fn kill(pid: u32) {
	#[cfg(unix)]
	unsafe {
		libc::kill(pid as i32, libc::SIGKILL);
	}

	#[cfg(windows)]
	unsafe {
		use winapi::um::{
			handleapi::CloseHandle,
			processthreadsapi::{OpenProcess, TerminateProcess},
			winnt::PROCESS_TERMINATE
		};

		let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
		if !process.is_null() {
			TerminateProcess(process, 1);
			CloseHandle(process);
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{
		io::{self, Read},
		sync::{
			atomic::{AtomicUsize, Ordering},
			Arc, Mutex
		},
		time::{Duration, Instant}
	};

	use auxtools_protocol::{ClientMessage, Hello, Request, Response, ServerMessage};
	use interprocess::local_socket::{prelude::*, GenericNamespaced, ListenerOptions, Stream};

	use super::{connect, world_name, worlds_among};

	static PROBES: Mutex<()> = Mutex::new(());

	#[derive(Default)]
	struct Connections {
		accepted: AtomicUsize,
		open: AtomicUsize,
		asked_for_info: AtomicUsize,
		requests: Mutex<Vec<String>>
	}

	fn world(pid: u32, serve: fn(&mut Stream, &Connections)) -> Arc<Connections> {
		let listener = ListenerOptions::new()
			.name(world_name(pid).to_ns_name::<GenericNamespaced>().unwrap())
			.create_sync()
			.unwrap();
		let connections = Arc::new(Connections::default());
		let counted = connections.clone();
		std::thread::spawn(move || {
			for stream in listener.incoming().flatten() {
				counted.accepted.fetch_add(1, Ordering::SeqCst);
				counted.open.fetch_add(1, Ordering::SeqCst);
				let counted = counted.clone();
				std::thread::spawn(move || {
					let mut stream: Stream = stream;
					serve(&mut stream, &counted);
					counted.open.fetch_sub(1, Ordering::SeqCst);
				});
			}
		});
		connections
	}

	fn silent(stream: &mut Stream, _: &Connections) {
		let mut buffer = [0; 256];
		while matches!(stream.read(&mut buffer), Ok(n) if n > 0) {}
	}

	fn chatty(stream: &mut Stream, connections: &Connections) {
		if auxtools_protocol::write_hello(stream, &Hello::new("4.0.0")).is_err() {
			return;
		}
		loop {
			let Ok(asked) = auxtools_protocol::read::<ClientMessage>(stream) else {
				return;
			};
			if matches!(asked.request, Request::WorldInfo) {
				connections.asked_for_info.fetch_add(1, Ordering::SeqCst);
				break;
			}
		}
		let mut writer = &*stream;
		std::thread::scope(|scope| {
			scope.spawn(move || {
				let mut reader = writer;
				let mut buffer = [0; 256];
				while matches!(reader.read(&mut buffer), Ok(n) if n > 0) {}
			});
			while auxtools_protocol::write(&mut writer, &ServerMessage::event(Response::Resumed)).is_ok() {
				std::thread::sleep(Duration::from_millis(1));
			}
		});
	}

	fn answering(stream: &mut Stream, connections: &Connections) {
		if auxtools_protocol::write_hello(stream, &Hello::new(env!("CARGO_PKG_VERSION"))).is_err() {
			return;
		}
		while let Ok(asked) = auxtools_protocol::read::<ClientMessage>(stream) {
			let name = format!("{:?}", asked.request);
			connections
				.requests
				.lock()
				.unwrap()
				.push(name.split([' ', '(', '{']).next().unwrap_or_default().to_owned());
			let response = match asked.request {
				Request::WorldInfo => Response::WorldInfo {
					args: vec!["DreamDaemon".to_owned(), "probed.dmb".to_owned()],
					cwd: String::new(),
					port: 0
				},
				Request::Disconnect => return,
				_ => Response::Ack
			};
			let answer = ServerMessage {
				reply_to: Some(asked.id),
				response
			};
			if auxtools_protocol::write(stream, &answer).is_err() {
				return;
			}
		}
	}

	fn unused_pid(offset: u32) -> u32 {
		4_000_000_000 + std::process::id() % 100_000 * 10 + offset
	}

	fn threads_named(name: &str) -> usize {
		const PF_EXITING: u32 = 0x4;
		let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
			return 0;
		};
		let running = |stat: String| {
			let flags = stat
				.rsplit_once(") ")
				.and_then(|(_, fields)| fields.split(' ').nth(6)?.parse::<u32>().ok());
			flags.is_some_and(|flags| flags & PF_EXITING == 0)
		};
		tasks
			.flatten()
			.filter(|task| std::fs::read_to_string(task.path().join("comm")).is_ok_and(|comm| comm.trim_end() == name))
			.filter(|task| std::fs::read_to_string(task.path().join("stat")).is_ok_and(running))
			.count()
	}

	#[track_caller]
	fn released(connections: &Connections, accepted: usize, threads: &[&str]) {
		let deadline = Instant::now() + Duration::from_secs(5);
		let left = || {
			let running = threads.iter().map(|name| threads_named(name)).sum::<usize>();
			(connections.open.load(Ordering::SeqCst), running)
		};
		while left() != (0, 0) && Instant::now() < deadline {
			std::thread::sleep(Duration::from_millis(10));
		}
		assert_eq!(connections.accepted.load(Ordering::SeqCst), accepted, "connections opened");
		assert_eq!(left(), (0, 0), "connections still open and {:?} threads left", threads);
	}

	#[test]
	fn a_connection_without_a_hello_is_released() {
		let pid = unused_pid(1);
		let connections = world(pid, silent);
		for attempt in 1..=2 {
			let error = connect(pid).expect_err("a world that said nothing was connected to");
			assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{}", error);
			released(&connections, attempt, &["world hello"]);
		}
	}

	#[test]
	fn a_probe_without_an_answer_is_released() {
		let _probing = PROBES.lock().unwrap_or_else(|e| e.into_inner());
		let pid = unused_pid(2);
		let connections = world(pid, silent);
		for attempt in 1..=2 {
			let worlds = worlds_among(vec![(pid, "DreamDaemon".to_owned())]);
			let responsive: Vec<_> = worlds.iter().map(|world| (world.pid, world.responsive)).collect();
			assert_eq!(responsive, [(pid, Some(false))]);
			released(&connections, attempt, &["world probe"]);
		}
	}

	#[test]
	fn a_probe_of_a_world_that_sends_only_events_ends_at_the_deadline() {
		let _probing = PROBES.lock().unwrap_or_else(|e| e.into_inner());
		let pid = unused_pid(3);
		let connections = world(pid, chatty);
		let started = Instant::now();
		let worlds = worlds_among(vec![(pid, "DreamDaemon".to_owned())]);
		let responsive: Vec<_> = worlds.iter().map(|world| (world.pid, world.responsive)).collect();
		assert_eq!(responsive, [(pid, Some(false))]);
		assert!(
			started.elapsed() < super::PROBE_PATIENCE + Duration::from_secs(2),
			"the probe took {:?}",
			started.elapsed()
		);
		assert_eq!(connections.asked_for_info.load(Ordering::SeqCst), 1, "WorldInfo requests");
		let left = (threads_named("world probe"), threads_named("probe reader"));
		assert_eq!(left, (0, 0), "probe and reader threads still running after the listing");
		released(&connections, 1, &[]);
	}

	#[test]
	fn a_probe_says_it_only_watches_before_it_asks() {
		let _probing = PROBES.lock().unwrap_or_else(|e| e.into_inner());
		let pid = unused_pid(4);
		let connections = world(pid, answering);
		let worlds = worlds_among(vec![(pid, "DreamDaemon".to_owned())]);
		let responsive: Vec<_> = worlds.iter().map(|world| (world.pid, world.responsive)).collect();
		assert_eq!(responsive, [(pid, Some(true))]);
		released(&connections, 1, &["world probe"]);
		assert_eq!(*connections.requests.lock().unwrap(), ["Watcher", "WorldInfo", "Disconnect"]);
	}

	#[test]
	fn a_listing_returns_after_its_probes_end() {
		let _probing = PROBES.lock().unwrap_or_else(|e| e.into_inner());
		let pid = unused_pid(5);
		let connections = world(pid, answering);
		for round in 1..=200 {
			let worlds = worlds_among(vec![(pid, "DreamDaemon".to_owned())]);
			let responsive: Vec<_> = worlds.iter().map(|world| (world.pid, world.responsive)).collect();
			assert_eq!(responsive, [(pid, Some(true))]);
			let left = (threads_named("world probe"), threads_named("probe reader"));
			assert_eq!(left, (0, 0), "probe and reader threads still running after listing {} times", round);
		}
		released(&connections, 200, &[]);
	}

	#[test]
	fn hang_up_closes_the_peer_side_and_rejects_later_io() {
		use std::{io::Write, sync::mpsc};

		let name = format!("auxtools-local-hangup-{}", std::process::id());
		let listener = ListenerOptions::new()
			.name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
			.create_sync()
			.unwrap();
		let stream = Stream::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).unwrap();
		let mut peer = listener.accept().unwrap();

		let mut shared = super::Shared::new(stream);
		let mut reader = shared.clone();
		let (read_done_tx, read_done_rx) = mpsc::channel();
		let reading = std::thread::spawn(move || {
			let mut byte = [0; 1];
			let result = reader.read(&mut byte);
			let _ = read_done_tx.send(result);
		});
		let (peer_done_tx, peer_done_rx) = mpsc::channel();
		let peer_reading = std::thread::spawn(move || {
			let mut byte = [0; 1];
			let result = peer.read(&mut byte);
			let _ = peer_done_tx.send(result);
		});

		std::thread::sleep(Duration::from_millis(20));
		let hangup_shared = shared.clone();
		let (hung_up_tx, hung_up_rx) = mpsc::channel();
		let hanging_up = std::thread::spawn(move || {
			hangup_shared.hang_up();
			hangup_shared.hang_up();
			let _ = hung_up_tx.send(());
		});
		hung_up_rx
			.recv_timeout(Duration::from_secs(2))
			.expect("hang_up did not complete promptly");

		let read_result = read_done_rx
			.recv_timeout(Duration::from_secs(2))
			.expect("reader did not stop after hang_up");
		assert!(
			matches!(read_result, Ok(0)) || matches!(&read_result, Err(e) if e.kind() == io::ErrorKind::NotConnected),
			"unexpected reader result after hang_up: {:?}",
			read_result
		);

		let peer_result = peer_done_rx
			.recv_timeout(Duration::from_secs(2))
			.expect("peer did not see EOF while Shared remained alive");
		assert!(
			matches!(peer_result, Ok(0))
				|| matches!(
					&peer_result,
					Err(e) if matches!(
						e.kind(),
						io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof
					)
				),
			"unexpected peer result after hang_up: {:?}",
			peer_result
		);

		let mut byte = [0; 1];
		assert_eq!(shared.read(&mut byte).unwrap_err().kind(), io::ErrorKind::NotConnected);
		assert_eq!(shared.write(&[1]).unwrap_err().kind(), io::ErrorKind::NotConnected);

		drop(shared);
		hanging_up.join().unwrap();
		reading.join().unwrap();
		peer_reading.join().unwrap();
	}
}

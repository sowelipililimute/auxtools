use super::*;

pub(super) type ClientId = u32;

pub(super) struct Writer {
	pub(super) outbox: mpsc::SyncSender<Vec<u8>>,
	pub(super) written: Arc<AtomicU64>,
	pub(super) handle: Option<thread::JoinHandle<()>>
}

pub(super) enum Event {
	Connected(ClientId, Writer),
	Request(ClientId, RequestId, Request),
	Disconnected(ClientId)
}

pub(super) struct Client {
	pub(super) uncaught: Option<RuntimeFilter>,
	pub(super) caught: Option<RuntimeFilter>,
	pub(super) debugs: bool,
	pub(super) follow: Option<Vec<JournalKind>>,
	pub(super) outbox: mpsc::SyncSender<Vec<u8>>,
	pub(super) queued: u64,
	pub(super) written: Arc<AtomicU64>,
	pub(super) writer: Option<thread::JoinHandle<()>>,
	pub(super) hold_max: Option<Duration>
}

#[derive(Clone, Copy)]
pub(super) struct Asking {
	pub(super) client: ClientId,
	pub(super) id: Option<RequestId>
}

const OUTBOX: usize = 1024;

pub(super) const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);

pub(super) const COVERAGE_PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wait {
	No,
	WhileClients,
	Forever,
	Until(Option<Instant>),
	Owner(ClientId)
}

struct Acceptor {
	events: mpsc::Sender<Event>,
	waiting: Option<mpsc::Receiver<Event>>
}

static ACCEPTOR: Mutex<Option<Acceptor>> = Mutex::new(None);

pub(super) struct Sessions {
	pub(super) events: mpsc::Receiver<Event>,
	pub(super) clients: BTreeMap<ClientId, Client>,
	pub(super) asking: Option<Asking>,
	pub(super) reloader: Option<(ClientId, String)>,
	pub(super) profiling: Option<ClientId>,
	pub(super) covering: Option<ClientId>,
	pub(super) hold: Option<ClientId>,
	pub(super) hold_max: Option<Duration>
}

impl Sessions {
	pub(super) fn listen() -> std::io::Result<Sessions> {
		let events = Self::take_events()?;
		Ok(Sessions {
			events,
			clients: BTreeMap::new(),
			asking: None,
			reloader: None,
			profiling: None,
			covering: None,
			hold: None,
			hold_max: None
		})
	}

	fn take_events() -> std::io::Result<mpsc::Receiver<Event>> {
		let mut acceptor = ACCEPTOR.lock().unwrap();
		if acceptor.is_none() {
			let listener = connection::listen(&connection::world_name())?;
			let (events, waiting) = mpsc::channel();
			*acceptor = Some(Acceptor {
				events,
				waiting: Some(waiting)
			});
			thread::Builder::new()
				.name("debug server listener".to_owned())
				.spawn(move || Self::accept(&listener))?;
			waker::start()?;
		}
		acceptor
			.as_mut()
			.and_then(|acceptor| acceptor.waiting.take())
			.ok_or_else(|| std::io::Error::other("a debug server is already running"))
	}

	fn accept(listener: &connection::Listener) {
		let mut next_id = 0;
		loop {
			let Ok(connection) = listener.accept() else {
				continue;
			};
			next_id += 1;

			let id = next_id;
			thread::spawn(move || Self::serve(id, connection));
		}
	}

	fn serve(id: ClientId, mut connection: Connection) {
		if auxtools_protocol::write_hello(&mut connection, &Hello::new(env!("CARGO_PKG_VERSION"))).is_err() {
			return;
		}

		let writer = Self::writer(connection.clone());
		let events = {
			let acceptor = ACCEPTOR.lock().unwrap();
			let Some(acceptor) = acceptor.as_ref() else {
				return;
			};
			if acceptor.events.send(Event::Connected(id, writer)).is_err() {
				return;
			}
			waker::event_sent();
			acceptor.events.clone()
		};
		ServerThread { events }.run(id, connection);
	}

	pub(super) fn refuse(reason: String) {
		if let Ok(events) = Self::take_events() {
			Self::refuse_on(events, reason);
		}
	}

	pub(super) fn give_up(&mut self, reason: String) {
		self.clients.clear();
		self.hold = None;
		self.hold_max = None;
		let (_, nothing) = mpsc::channel();
		Self::refuse_on(std::mem::replace(&mut self.events, nothing), reason);
	}

	fn refuse_on(events: mpsc::Receiver<Event>, reason: String) {
		thread::spawn(move || {
			while let Ok(event) = events.recv() {
				if let Event::Connected(_, writer) = event {
					if let Ok(bytes) = auxtools_protocol::frame(&ServerMessage::event(&Response::Unavailable { reason: reason.clone() })) {
						let _ = writer.outbox.send(bytes);
					}
				}
			}
		});
	}

	pub(super) fn requester(&self) -> Option<ClientId> {
		self.asking.map(|asking| asking.client)
	}

	pub(super) const fn request_over(&mut self) {
		self.asking = None;
	}

	pub(super) fn has_debuggers(&self) -> bool {
		self.clients.values().any(|client| client.debugs)
	}

	pub(super) fn claim_reloads(&mut self, who: String) -> Result<(), String> {
		let id = self.requester().ok_or("no requesting client")?;
		match &self.reloader {
			Some((holder, theirs)) if *holder != id && self.clients.contains_key(holder) => {
				Err(format!("{} already owns hot reload for this world", theirs))
			}
			_ => {
				self.reloader = Some((id, who));
				Ok(())
			}
		}
	}

	pub(super) fn reloads_refused(&self) -> Option<String> {
		let (holder, who) = self.reloader.as_ref()?;
		(Some(*holder) != self.requester() && self.clients.contains_key(holder)).then(|| format!("{} already owns hot reload for this world", who))
	}

	pub(super) fn deliver(client: &mut Client, response: &Response) -> bool {
		Self::post(client, None, response)
	}

	pub(super) fn post(client: &mut Client, reply_to: Option<RequestId>, response: &Response) -> bool {
		let posted = auxtools_protocol::frame(&ServerMessage { reply_to, response }).is_ok_and(|bytes| client.outbox.try_send(bytes).is_ok());
		client.queued += u64::from(posted);
		posted
	}

	pub(super) fn say(connection: &mut Connection, response: &Response) -> std::io::Result<()> {
		auxtools_protocol::write(connection, &ServerMessage::event(response))
	}

	pub(super) fn writer(connection: Connection) -> Writer {
		Self::writer_with_interval(connection, HEARTBEAT_INTERVAL)
	}

	fn writer_with_interval(mut connection: Connection, heartbeat_interval: Duration) -> Writer {
		let (outbox, sent) = mpsc::sync_channel::<Vec<u8>>(OUTBOX);
		let written = Arc::new(AtomicU64::new(0));
		let wrote = written.clone();
		let heartbeat = auxtools_protocol::frame(&ServerMessage::event(&Response::Heartbeat)).expect("heartbeat frame encodes");
		let handle = thread::spawn(move || {
			let mut next_heartbeat = Instant::now() + heartbeat_interval;
			loop {
				if Instant::now() >= next_heartbeat {
					if connection.write_all(&heartbeat).and_then(|()| connection.flush()).is_err() {
						return;
					}
					next_heartbeat = Instant::now() + heartbeat_interval;
				}
				let wait = next_heartbeat.saturating_duration_since(Instant::now());
				match sent.recv_timeout(wait) {
					Ok(bytes) => {
						if connection.write_all(&bytes).and_then(|()| connection.flush()).is_err() {
							return;
						}
						wrote.fetch_add(1, Ordering::Release);
					}
					Err(mpsc::RecvTimeoutError::Timeout) => {
						if connection.write_all(&heartbeat).and_then(|()| connection.flush()).is_err() {
							return;
						}
						next_heartbeat = Instant::now() + heartbeat_interval;
					}
					Err(mpsc::RecvTimeoutError::Disconnected) => break
				}
			}
			let _ = Self::say(&mut connection, &Response::Disconnect);
		});
		Writer {
			outbox,
			written,
			handle: Some(handle)
		}
	}
}

impl Server {
	pub(super) fn recv_request(&mut self, wait: Wait) -> Option<Request> {
		loop {
			let event = match wait {
				Wait::No => self.sessions.events.try_recv().ok()?,
				Wait::Until(Some(until)) => self.sessions.events.recv_timeout(until.saturating_duration_since(Instant::now())).ok()?,
				_ => self.sessions.events.recv().ok()?
			};

			match event {
				Event::Connected(id, writer) => {
					self.sessions.clients.insert(id, Client {
						uncaught: None,
						caught: None,
						debugs: true,
						follow: None,
						outbox: writer.outbox,
						queued: 0,
						written: writer.written,
						writer: writer.handle,
						hold_max: None
					});
					if let Wait::Until(_) = wait {
						return None;
					}
				}

				Event::Disconnected(id) => {
					self.remove_client(id);

					if (wait == Wait::WhileClients && !self.sessions.has_debuggers())
						|| matches!(wait, Wait::Until(_))
						|| matches!(wait, Wait::Owner(owner) if id == owner || !self.sessions.clients.contains_key(&owner))
					{
						return None;
					}
				}

				Event::Request(id, ..) if !self.sessions.clients.contains_key(&id) => waker::request_taken(),

				Event::Request(id, request_id, request) => {
					waker::request_taken();
					self.sessions.asking = Some(Asking {
						client: id,
						id: Some(request_id)
					});
					return Some(request);
				}
			}
		}
	}

	pub fn notify<T: Into<String>>(&mut self, message: T) {
		let message = message.into();
		if self.sessions.clients.is_empty() {
			eprintln!("Debug Server: {}", message);
		}

		self.broadcast(Response::Notification { message }, None);
	}

	pub(super) fn answer(&mut self, response: Response) {
		let Some(asking) = self.sessions.asking.as_mut() else {
			return;
		};
		let Some(request) = asking.id.take() else {
			return;
		};
		let id = asking.client;
		let _ = self.answer_to(
			Asking {
				client: id,
				id: Some(request)
			},
			response
		);
	}

	pub(super) fn answer_to(&mut self, mut asking: Asking, response: Response) -> bool {
		let Some(request) = asking.id.take() else {
			return true;
		};
		let id = asking.client;
		let Some(client) = self.sessions.clients.get_mut(&id) else {
			return false;
		};

		if !Sessions::post(client, Some(request), &response) {
			eprintln!("Debug server failed to send a message to a client");
			self.remove_client(id);
			return false;
		}
		true
	}

	pub(super) fn send_event_to(&mut self, id: ClientId, response: Response) {
		let Some(client) = self.sessions.clients.get_mut(&id) else {
			return;
		};
		if !Sessions::deliver(client, &response) {
			eprintln!("Debug server failed to send a message to a client");
			self.remove_client(id);
		}
	}

	pub(super) fn broadcast(&mut self, response: Response, except: Option<ClientId>) {
		let mut gone = vec![];
		for (&id, client) in &mut self.sessions.clients {
			if Some(id) != except && !Sessions::deliver(client, &response) {
				gone.push(id);
			}
		}
		for id in gone {
			self.remove_client(id);
		}
	}

	pub(super) fn tell(&mut self, client: ClientId, response: Response) {
		if let Some(to) = self.sessions.clients.get_mut(&client) {
			if !Sessions::deliver(to, &response) {
				self.remove_client(client);
			}
		}
	}

	pub(super) fn remove_client(&mut self, id: ClientId) {
		let Some(client) = self.sessions.clients.remove(&id) else {
			return;
		};
		drop(client);
		if self.sessions.requester() == Some(id) {
			self.sessions.request_over();
		}
		if self.sessions.hold == Some(id) && !self.outer_paused() {
			self.sessions.hold = None;
			self.sessions.hold_max = None;
		}

		self.watches.forget_watches_of(id);
		if self.sessions.profiling == Some(id) {
			self.sessions.profiling = None;
			crate::profiler::discard(crate::byond());
		}
		if self.sessions.covering == Some(id) {
			self.sessions.covering = None;
			crate::coverage::discard(crate::byond());
		}

		self.breakpoints.forget_client(id);

		if self.sessions.clients.is_empty() {
			self.breakpoints.clear();
			self.stepping.stop();
		}
	}

	pub(super) fn disconnect_all(&mut self) {
		let ids: Vec<ClientId> = self.sessions.clients.keys().copied().collect();
		for id in ids {
			self.remove_client(id);
		}
	}

	pub fn world_shutting_down(&mut self) {
		let patience = match self.coverage_ended() {
			Some(_) => COVERAGE_PATIENCE,
			None => Duration::from_secs(1)
		};
		self.broadcast(Response::ShuttingDown, None);
		let everyone = self.sessions.clients.keys().copied().collect();
		self.hang_up(everyone, patience);
	}

	pub(super) fn wait_until_sent(&self, client: ClientId, patience: Duration) {
		let Some(client) = self.sessions.clients.get(&client) else {
			return;
		};
		let deadline = Instant::now() + patience;
		while client.written.load(Ordering::Acquire) < client.queued
			&& client.writer.as_ref().is_some_and(|writer| !writer.is_finished())
			&& Instant::now() < deadline
		{
			thread::sleep(Duration::from_millis(5));
		}
	}

	pub(super) fn hang_up(&mut self, clients: Vec<ClientId>, patience: Duration) {
		let writers: Vec<_> = clients.iter().filter_map(|id| self.sessions.clients.get_mut(id)?.writer.take()).collect();
		for id in clients {
			self.remove_client(id);
		}
		let deadline = Instant::now() + patience;
		while writers.iter().any(|writer| !writer.is_finished()) && Instant::now() < deadline {
			thread::sleep(Duration::from_millis(5));
		}
	}
}

impl Server {
	pub(crate) fn stop_accepting() {
		if let Some(acceptor) = ACCEPTOR.lock().unwrap().as_mut() {
			let (events, waiting) = mpsc::channel();
			acceptor.events = events;
			acceptor.waiting = Some(waiting);
		}
	}

	fn turn_away_connecting(&mut self) {
		while self.sessions.events.try_recv().is_ok() {}
	}

	pub(crate) fn abandon(mut self: Box<Self>) {
		self.sessions.clients.clear();
		self.turn_away_connecting();
		std::mem::forget(self);
	}
}

impl Drop for Server {
	fn drop(&mut self) {
		self.disconnect_all();
		Self::stop_accepting();
		self.turn_away_connecting();
	}
}

struct ServerThread {
	events: mpsc::Sender<Event>
}

impl ServerThread {
	fn run(&self, id: ClientId, mut stream: Connection) {
		waker::client_connected();

		while let Ok(ClientMessage { id: request_id, request }) = auxtools_protocol::read(&mut stream) {
			if let Request::Disconnect = request {
				break;
			}

			waker::request_waiting();
			if let Err(e) = self.events.send(Event::Request(id, request_id, request)) {
				eprintln!("Debug server thread failed to handle request: {}", e);
				break;
			}
			waker::event_sent();
		}

		waker::client_left();
		let _ = self.events.send(Event::Disconnected(id));
		waker::event_sent();
	}
}

#[cfg(test)]
mod tests {
	use std::sync::atomic::AtomicBool;

	use super::*;

	#[test]
	fn writer_sends_heartbeats_without_counting_them_as_written_messages() {
		let name = format!("auxtools-debug-heartbeat-test-{}", std::process::id());
		let listener = connection::listen(&name).unwrap();
		let accepting = thread::spawn(move || listener.accept().unwrap());
		let mut client = Connection::connect(&name).unwrap();
		let server_side = accepting.join().unwrap();

		let mut writer = Sessions::writer_with_interval(server_side, Duration::from_millis(30));
		let first: ServerMessage = auxtools_protocol::read(&mut client).unwrap();
		assert!(matches!(first, ServerMessage {
			reply_to: None,
			response: Response::Heartbeat
		}));
		assert_eq!(writer.written.load(Ordering::Acquire), 0);

		let ack = auxtools_protocol::frame(&ServerMessage::event(&Response::Ack)).unwrap();
		writer.outbox.send(ack).unwrap();
		loop {
			let msg: ServerMessage = auxtools_protocol::read(&mut client).unwrap();
			match msg.response {
				Response::Heartbeat => continue,
				Response::Ack => break,
				other => panic!("unexpected response {:?}", other)
			}
		}
		let deadline = Instant::now() + Duration::from_secs(1);
		while writer.written.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
			thread::sleep(Duration::from_millis(1));
		}
		assert_eq!(writer.written.load(Ordering::Acquire), 1);

		let written = writer.written.clone();
		let handle = writer.handle.take().unwrap();
		drop(writer);
		loop {
			let msg: ServerMessage = auxtools_protocol::read(&mut client).unwrap();
			match msg.response {
				Response::Heartbeat => continue,
				Response::Disconnect => break,
				other => panic!("unexpected response {:?}", other)
			}
		}
		handle.join().unwrap();
		assert_eq!(written.load(Ordering::Acquire), 1);
	}

	#[test]
	fn writer_sends_heartbeats_even_while_outbox_stays_busy() {
		let name = format!("auxtools-debug-heartbeat-busy-{}", std::process::id());
		let listener = connection::listen(&name).unwrap();
		let accepting = thread::spawn(move || listener.accept().unwrap());
		let mut client = Connection::connect(&name).unwrap();
		let server_side = accepting.join().unwrap();

		let mut writer = Sessions::writer_with_interval(server_side, Duration::from_millis(20));
		let ack = auxtools_protocol::frame(&ServerMessage::event(&Response::Ack)).unwrap();
		while writer.outbox.try_send(ack.clone()).is_ok() {}
		let stop = Arc::new(AtomicBool::new(false));
		let feeding = stop.clone();
		let outbox = writer.outbox.clone();
		let feeder = thread::spawn(move || {
			while !feeding.load(Ordering::Relaxed) {
				if outbox.try_send(ack.clone()).is_err() {
					thread::yield_now();
				}
			}
		});

		let mut heartbeats = 0usize;
		let deadline = Instant::now() + Duration::from_secs(2);
		while heartbeats == 0 && Instant::now() < deadline {
			let msg: ServerMessage = auxtools_protocol::read(&mut client).unwrap();
			if matches!(msg.response, Response::Heartbeat) {
				heartbeats += 1;
			}
		}
		stop.store(true, Ordering::Relaxed);
		feeder.join().unwrap();
		assert!(heartbeats > 0, "busy outbox starved heartbeats");

		let handle = writer.handle.take().unwrap();
		drop(writer);
		while let Ok(msg) = auxtools_protocol::read::<ServerMessage>(&mut client) {
			if matches!(msg.response, Response::Disconnect) {
				break;
			}
		}
		handle.join().unwrap();
	}
}

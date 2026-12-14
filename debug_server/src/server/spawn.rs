use super::*;

static NEXT_SPAWN: AtomicU64 = AtomicU64::new(1);

#[cfg(feature = "test-commands")]
pub(super) fn number_next(number: u64) {
	NEXT_SPAWN.store(number, Ordering::Relaxed);
}

fn proc_of(at: *mut raw_types::procs::ExecutionContext) -> raw_types::procs::ProcId {
	unsafe { (**(*at).proc_instance()).proc }
}

fn spawn_number(spawned: *mut raw_types::procs::ExecutionContext) -> Option<u64> {
	let number = unsafe { Value::from_raw_borrowed(*(**(*spawned).proc_instance()).args()) }
		.to_string_lossy()
		.ok()?;
	number.parse().ok()
}

pub(super) struct Spawn {
	pub(super) number: u64,
	pub(super) code: Assembled,
	pub(super) locals: Vec<String>,
	pub(super) args: Vec<Value>
}

pub(super) struct Spawns {
	pub(super) queued: VecDeque<Spawn>,
	pub(super) spawn_inbox: Option<Value>,
	pub(super) spawn_stub_locals: Option<u32>,
	pub(super) spawned: HashMap<u64, (String, Option<String>)>,
	pub(super) running: HashMap<u64, CodeStrings>
}

impl Spawns {
	pub(super) fn new() -> Self {
		Self {
			queued: VecDeque::new(),
			spawn_inbox: None,
			spawn_stub_locals: None,
			spawned: HashMap::new(),
			running: HashMap::new()
		}
	}

	pub(super) fn spawn_runtime(&mut self, byond: Byond, message: &str, ctx: *mut raw_types::procs::ExecutionContext) {
		if self.spawned.is_empty() {
			return;
		}
		let (Some(stub), Some(spawned)) = (byond.proc("/proc/auxtools_spawn_stub"), byond.proc("/proc/auxtools_spawned")) else {
			return;
		};
		let mut at = ctx;
		let mut in_stub = false;
		while !at.is_null() {
			let id = proc_of(at);
			if id == stub.id() {
				if unsafe { *(*at).throw_handler() } != 0 {
					return;
				}
				if at != ctx {
					return;
				}
				in_stub = true;
			} else if in_stub && id == spawned.id() {
				if let Some((_, error @ None)) = spawn_number(at).and_then(|number| self.spawned.get_mut(&number)) {
					*error = Some(format!("runtime error: {}", Evaluation::error_with_stack(byond, message, ctx)));
				}
				return;
			} else if !in_stub && unsafe { *(*at).throw_handler() } != 0 {
				return;
			}
			at = unsafe { *(*at).next_context() };
		}
	}

	pub(super) fn spawn_running(&self, ctx: *mut raw_types::procs::ExecutionContext) -> Option<u64> {
		if self.spawned.is_empty() {
			return None;
		}
		let (stub, spawned) = (
			crate::byond().proc("/proc/auxtools_spawn_stub")?,
			crate::byond().proc("/proc/auxtools_spawned")?
		);
		let mut at = ctx;
		while !at.is_null() {
			let parent = unsafe { *(*at).next_context() };
			if proc_of(at) == stub.id() {
				let run_by_spawned = !parent.is_null() && proc_of(parent) == spawned.id();
				return if run_by_spawned { spawn_number(parent) } else { None };
			}
			at = parent;
		}
		None
	}

	pub(super) fn spawn_inbox(&mut self) -> Value {
		let inbox = crate::byond().new_list().map_or_else(|_| crate::byond().null(), Value::from);
		self.spawn_inbox = Some(inbox.clone());
		inbox
	}

	pub(super) fn set_stub_locals(&mut self, stub: &Proc, locals: &[String]) -> Result<(), String> {
		use auxtools::internals::runtime_tables::{self, ProcEntryWords};
		let now = unsafe { runtime_tables::proc_entry(stub.id()) }
			.ok_or("could not read proc entry for /proc/auxtools_spawn_stub")?
			.0[ProcEntryWords::LOCALS];
		let none = *self.spawn_stub_locals.get_or_insert(now);
		let table = hot_reload::locals_table(locals, none)?;
		if table != now {
			unsafe { runtime_tables::set_proc_entry_word(stub.id(), ProcEntryWords::LOCALS, table) };
		}
		Ok(())
	}
}

impl Server {
	pub(super) fn handle_spawn(&mut self, expression: &str, object: Option<&str>) {
		let result = self.spawn(expression, object);
		self.answer(Response::Spawned(result));
	}

	pub(super) fn spawn(&mut self, expression: &str, object: Option<&str>) -> Result<u64, String> {
		crate::launched::can_spawn()?;
		let object = object.map(|object| self.object_of(object)).transpose()?;
		let number = NEXT_SPAWN.fetch_add(1, Ordering::Relaxed);
		let compiled = self.eval_expr(EvalRequest {
			src: object,
			mode: EvalMode::Queue(number),
			..EvalRequest::new(None, expression)
		});
		compiled.value?;
		self.spawns.spawned.insert(number, (expression.to_owned(), None));
		Ok(number)
	}

	pub fn next_spawn(&mut self) -> DMResult {
		let Some(spawn) = self.spawns.queued.pop_front() else {
			return Ok(crate::byond().null());
		};
		let Some(stub) = crate::byond().proc("/proc/auxtools_spawn_stub") else {
			self.spawn_failed(
				spawn.number,
				"this world has no /proc/auxtools_spawn_stub for running spawned code".to_owned()
			);
			return Ok(crate::byond().null());
		};
		if let Err(error) = self.spawns.set_stub_locals(&stub, &spawn.locals) {
			self.spawn_failed(spawn.number, error);
			return self.next_spawn();
		}
		match spawn.code.install(&stub) {
			Ok(strings) => self.spawns.running.insert(spawn.number, strings),
			Err(error) => {
				self.spawn_failed(spawn.number, error);
				return self.next_spawn();
			}
		};
		let args = crate::byond().new_list()?;
		for arg in &spawn.args {
			args.append(arg)?;
		}
		let next = crate::byond().new_list()?;
		next.append(spawn.number.to_string())?;
		next.append(args)?;
		Ok(Value::from(next))
	}

	pub fn spawn_done(&mut self, number: u64, returned: &Value) {
		if let Some(strings) = self.spawns.running.remove(&number) {
			strings.after_run(true);
		}
		let Some((expression, error)) = self.spawns.spawned.remove(&number) else {
			return;
		};
		let result = match (error, ExprReturn::of(returned)) {
			(Some(error), _) => Err(error),
			(None, Some(returned)) => {
				let value = returned.result();
				Ok(SpawnedValue {
					text: values::stringify(&value),
					rendered: render::render(&value, 1)
				})
			}
			(None, None) => Err("spawned code ended without returning a value".to_owned())
		};
		self.journal(
			JournalEvent::Spawned {
				spawn: number,
				expression,
				result
			},
			None
		);
	}

	pub(super) fn spawn_failed(&mut self, number: u64, why: String) {
		let expression = self.spawns.spawned.remove(&number).map(|(expression, _)| expression).unwrap_or_default();
		self.journal(
			JournalEvent::Spawned {
				spawn: number,
				expression,
				result: Err(why)
			},
			None
		);
	}
}

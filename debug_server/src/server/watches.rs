use auxtools::internals::raw_types::values::Value as RawValue;

use super::*;

pub(super) struct Watched {
	id: u32,
	client: ClientId,
	name: String,
	place: Place,
	last: Value,
	condition: Option<String>,
	hit: Option<HitCondition>,
	hits: u32,
	told: bool
}

enum Place {
	Pointer(Value),
	Slot {
		instance: u32,
		proc: raw_types::procs::ProcId,
		slot: Slot
	}
}

unsafe fn instance_id(instance: *mut raw_types::procs::ProcInstance) -> u32 {
	unsafe { (*instance).argslist_idx.id }
}

#[derive(Clone, Copy)]
enum Slot {
	Local(usize),
	Argument(usize),
	Dot
}

const CONDITION_NEW: &str = "value";
const CONDITION_OLD: &str = "old";

fn same(a: RawValue, b: RawValue) -> bool {
	a.tag == b.tag && unsafe { a.data.id == b.data.id }
}

unsafe fn read_slot(ctx: *mut raw_types::procs::ExecutionContext, slot: Slot) -> Option<RawValue> {
	unsafe {
		match slot {
			Slot::Local(index) => (index < *(*ctx).locals_count() as usize).then(|| *(*(*ctx).locals()).add(index)),
			Slot::Argument(index) => {
				let instance = *(*ctx).proc_instance();
				(index < (*instance).args_count() as usize).then(|| *(*instance).args().add(index))
			}
			Slot::Dot => Some(*(*ctx).dot())
		}
	}
}

unsafe fn frames_from(mut ctx: *mut raw_types::procs::ExecutionContext) -> Vec<(u32, raw_types::procs::ProcId)> {
	let mut frames = vec![];
	unsafe {
		while !ctx.is_null() {
			let instance = *(*ctx).proc_instance();
			frames.push((instance_id(instance), (*instance).proc));
			ctx = *(*ctx).next_context();
		}
	}
	frames
}

pub(super) struct Watches {
	pub(super) watched: Vec<Watched>,
	pub(super) next_watch: u32,
	unwinding: Vec<(u32, raw_types::procs::ProcId)>
}

impl Watches {
	pub(super) const fn new() -> Self {
		Self {
			watched: vec![],
			next_watch: 0,
			unwinding: vec![]
		}
	}

	pub(super) fn forget_watches_of(&mut self, client: ClientId) {
		self.watched.retain(|watch| watch.client != client);
	}

	fn slot_of(frame: &debug::StackFrame, asleep: bool, name: &str) -> Result<Option<Slot>, String> {
		if name == "." {
			return Ok(Some(Slot::Dot));
		}
		let visible = values::visible_locals(frame, asleep);
		let mut locals = visible.iter().enumerate().filter(|(_, local)| local.as_deref() == Some(name));
		match (locals.next(), locals.next()) {
			(Some((index, _)), None) => return Ok(Some(Slot::Local(index))),
			(Some(_), Some(_)) => return Err(format!("proc has more than one local variable named {}", name)),
			_ => {}
		}
		Ok(values::argument_index(frame, name).map(Slot::Argument))
	}

	fn slot_place(frame: &debug::StackFrame, slot: Slot) -> Result<(Place, Value), String> {
		let now = unsafe { read_slot(frame.context, slot) }.ok_or("frame has no such variable")?;
		let place = Place::Slot {
			instance: unsafe { instance_id(frame.instance) },
			proc: frame.proc.id(),
			slot
		};
		Ok((place, unsafe { Value::from_raw_borrowed(now) }))
	}
}

impl Server {
	pub const fn has_watches(&self) -> bool {
		!self.watches.watched.is_empty()
	}

	pub fn watched_changes(&mut self, ctx: *mut raw_types::procs::ExecutionContext) -> Option<Vec<DataChange>> {
		let instance = unsafe { *(*ctx).proc_instance() };
		let mut changed: Vec<(usize, RawValue)> = vec![];
		let mut over: Vec<(u32, &'static str)> = vec![];

		auxtools::internals::instruction_hook::hear_all();
		for (index, watch) in self.watches.watched.iter().enumerate() {
			match &watch.place {
				Place::Pointer(pointer) => match auxtools::internals::pointer::read_raw(pointer) {
					Some(now) => {
						if !same(now, watch.last.raw()) {
							changed.push((index, now));
						}
					}
					None => over.push((watch.id, "target no longer exists"))
				},

				Place::Slot {
					instance: watched,
					proc,
					slot
				} => {
					if unsafe { instance_id(instance) } != *watched {
						continue;
					}
					unsafe {
						if (*instance).proc != *proc || self.stepping.starts_call(ctx) {
							over.push((watch.id, "target proc ended"));
							continue;
						}
						match read_slot(ctx, *slot) {
							Some(now) => {
								if !same(now, watch.last.raw()) {
									changed.push((index, now));
								}
							}
							None => over.push((watch.id, "target proc ended"))
						}
					}
				}
			}
		}
		Evaluation::forget_error();

		if changed.is_empty() && over.is_empty() {
			return None;
		}

		let mut changes = vec![];
		for (index, now) in changed {
			let watch = &mut self.watches.watched[index];
			let now = unsafe { Value::from_raw_borrowed(now) };
			let before = std::mem::replace(&mut watch.last, now.clone());
			changes.push((watch.id, before, now));
		}
		for (id, reason) in over {
			self.end_watch(id, reason);
		}

		let paused = self.pause.state.is_some();
		if !paused {
			self.pause.state = Some(State::new());
		}
		let mut wanted = vec![];
		for (id, before, now) in changes {
			let Some(watch) = self.watches.watched.iter().find(|watch| watch.id == id) else {
				continue;
			};
			let (name, condition) = (watch.name.clone(), watch.condition.clone());
			if let Some(condition) = condition {
				let passed = self.eval_expr(EvalRequest {
					given: vec![(CONDITION_NEW.to_owned(), now.clone()), (CONDITION_OLD.to_owned(), before.clone())],
					..EvalRequest::new(Some(0), &condition)
				});
				let passed = passed.value.map(|result| result.is_truthy());
				if let Some(state) = self.pause.state.as_mut() {
					state.invalidate_stacks();
				}
				match passed {
					Ok(true) => {}
					Ok(false) => continue,
					Err(error) => {
						let Some(watch) = self.watches.watched.iter_mut().find(|watch| watch.id == id) else {
							continue;
						};
						if !std::mem::replace(&mut watch.told, true) {
							let client = watch.client;
							let message = format!(
								"Data breakpoint on {}: condition `{}` failed: {}. Changes where the condition fails are skipped.",
								name, condition, error
							);
							self.tell(client, Response::ConditionFailed { message });
						}
						continue;
					}
				}
			}
			let Some(watch) = self.watches.watched.iter_mut().find(|watch| watch.id == id) else {
				continue;
			};
			watch.hits += 1;
			if watch.hit.is_some_and(|hit| !hit.takes(watch.hits)) {
				continue;
			}
			wanted.push(DataChange {
				id,
				name,
				old: values::stringify(&before),
				new: values::stringify(&now)
			});
		}
		if !paused {
			self.pause.state = None;
		}
		(!wanted.is_empty()).then_some(wanted)
	}

	pub(super) fn refresh_watches(&mut self) {
		if let Some(state) = self.pause.state.as_mut() {
			state.invalidate_stacks();
		}
		if self.watches.watched.is_empty() {
			return;
		}
		let need_slots = self.watches.watched.iter().any(|watch| matches!(watch.place, Place::Slot { .. }));
		let frames: Vec<(u32, *mut raw_types::procs::ExecutionContext)> = match (&self.pause.state, need_slots) {
			(Some(state), true) => {
				let active: Vec<_> = state
					.active()
					.iter()
					.map(|frame| (unsafe { instance_id(frame.instance) }, frame.context))
					.collect();
				let missing_slot = self.watches.watched.iter().any(|watch| match watch.place {
					Place::Slot { instance, .. } => !active.iter().any(|(id, _)| *id == instance),
					Place::Pointer(_) => false
				});
				if missing_slot {
					active
						.into_iter()
						.chain(
							state
								.suspended()
								.iter()
								.flatten()
								.map(|frame| (unsafe { instance_id(frame.instance) }, frame.context))
						)
						.collect()
				} else {
					active
				}
			}
			_ => vec![]
		};
		auxtools::internals::instruction_hook::hear_all();
		for watch in &mut self.watches.watched {
			let now = match &watch.place {
				Place::Pointer(pointer) => auxtools::internals::pointer::read_raw(pointer),
				Place::Slot { instance, slot, .. } => frames
					.iter()
					.find(|(frame, _)| frame == instance)
					.and_then(|(_, ctx)| unsafe { read_slot(*ctx, *slot) })
			};
			if let Some(now) = now {
				watch.last = unsafe { Value::from_raw_borrowed(now) };
			}
		}
	}

	pub fn note_unwinding(&mut self, ctx: *mut raw_types::procs::ExecutionContext) {
		self.watches.unwinding = unsafe { frames_from(ctx) };
	}

	pub fn end_unwound_watches(&mut self, ctx: *mut raw_types::procs::ExecutionContext) {
		if self.watches.unwinding.is_empty() {
			return;
		}
		let live = unsafe { frames_from(ctx) };
		let unwinding = &self.watches.unwinding;
		if !live.first().is_some_and(|frame| unwinding.contains(frame)) && live.iter().any(|frame| unwinding.contains(frame)) {
			return;
		}
		let unwound = std::mem::take(&mut self.watches.unwinding);
		let asleep: Vec<_> = (debug::CallStacks::suspended_instances(crate::byond()).into_iter())
			.flat_map(|instance| unsafe { frames_from((*instance).context) })
			.collect();
		let ended: Vec<u32> = (self.watches.watched.iter())
			.filter(|watch| match watch.place {
				Place::Slot { instance, proc, .. } => {
					let frame = (instance, proc);
					unwound.contains(&frame) && !live.contains(&frame) && !asleep.contains(&frame)
				}
				Place::Pointer(_) => false
			})
			.map(|watch| watch.id)
			.collect();
		for id in ended {
			self.end_watch(id, "target proc ended");
		}
	}

	pub fn end_returning_watches(&mut self, ctx: *mut raw_types::procs::ExecutionContext) {
		let opcode = crate::instruction_hooking::original_opcode(unsafe { (*(*ctx).bytecode()).add(*(*ctx).bytecode_offset() as usize) });
		if opcode != dmasm::Opcode::Ret.word() && opcode != dmasm::Opcode::End.word() {
			return;
		}
		let instance = unsafe { *(*ctx).proc_instance() };
		let (returning, proc) = unsafe { (instance_id(instance), (*instance).proc) };
		let ending: Vec<u32> = (self.watches.watched.iter())
			.filter(|watch| matches!(watch.place, Place::Slot { instance, proc: of, .. } if instance == returning && of == proc))
			.map(|watch| watch.id)
			.collect();
		for id in ending {
			self.end_watch(id, "target proc returned");
		}
	}

	fn end_watch(&mut self, id: u32, reason: &str) {
		let Some(at) = self.watches.watched.iter().position(|watch| watch.id == id) else {
			return;
		};
		let watch = self.watches.watched.remove(at);
		let ended = Response::WatchEnded {
			id,
			reason: reason.to_owned()
		};
		if let Some(to) = self.sessions.clients.get_mut(&watch.client) {
			if !Sessions::deliver(to, &ended) {
				self.remove_client(watch.client);
			}
		}
	}

	fn pointer_to(&mut self, frame_id: Option<u32>, expression: &str, given: Vec<(String, Value)>) -> Result<Value, String> {
		if !auxtools::internals::pointer::readable() {
			return Err("pointer reads are unavailable in this BYOND build".to_owned());
		}
		let expression = format!("&({})", expression);
		let pointer = self.eval_expr(EvalRequest {
			given,
			..EvalRequest::new(frame_id, &expression)
		});
		let pointer = pointer.value;
		if let Some(state) = self.pause.state.as_mut() {
			state.invalidate_stacks();
		}
		let pointer = pointer?;
		let names_something = pointer.raw().tag == ValueTag::Pointer && pointer.format().is_ok_and(|text| !text.is_empty());
		if !names_something || auxtools::internals::pointer::read_raw(&pointer).is_none() {
			return Err(
				"expression does not refer to a persistent target for a data breakpoint. Select an object variable, a list entry, or a global"
					.to_owned()
			);
		}
		Ok(pointer)
	}

	fn watched_place(&mut self, place: &WatchPlace) -> Result<(Place, String, Value), String> {
		const ITS_VARS: &str = "select a variable of this value to set a data breakpoint";
		let pointed = |pointer: Value, name: String| -> Result<(Place, String, Value), String> {
			let now = auxtools::internals::pointer::read(&pointer).ok_or("data breakpoint target cannot be read")?;
			Ok((Place::Pointer(pointer), name, now))
		};

		match place {
			WatchPlace::Expression { frame_id, expression } => {
				let expression = expression.trim();
				let plain = expression == "." || (!expression.is_empty() && expression.chars().all(|c| c.is_alphanumeric() || c == '_'));
				if let (true, Some(frame_id)) = (plain, frame_id) {
					if expression == "src" || expression == "usr" {
						return Err(ITS_VARS.to_owned());
					}
					let asleep = self.pause.frame_asleep(*frame_id);
					let frame = self.pause.get_stack_frame(*frame_id).ok_or("frame no longer exists")?;
					if let Some(slot) = Watches::slot_of(frame, asleep, expression)? {
						let (place, now) = Watches::slot_place(frame, slot)?;
						return Ok((place, expression.to_owned(), now));
					}
				}
				let pointer = self.pointer_to(*frame_id, expression, vec![])?;
				pointed(pointer, expression.to_owned())
			}

			WatchPlace::Variable { vars, name } => {
				let container = self
					.pause
					.state
					.as_ref()
					.and_then(|state| state.get_variables(vars.clone()))
					.ok_or("variable reference expired after execution resumed")?;
				const HOLDER: &str = "__watched";
				const KEY: &str = "__key";
				let within = |holder: &Option<String>, rest: String| match holder {
					Some(holder) => format!("{}{}", holder, rest),
					None => name.clone()
				};
				match container {
					Variables::Locals { frame } | Variables::Arguments { frame } => {
						if name == "src" || name == "usr" {
							return Err(ITS_VARS.to_owned());
						}
						let asleep = self.pause.frame_asleep(frame);
						let frame = self.pause.get_stack_frame(frame).ok_or("frame no longer exists")?;
						let slot = Watches::slot_of(frame, asleep, name)?.ok_or_else(|| format!("frame has no local or argument named {}", name))?;
						let (place, now) = Watches::slot_place(frame, slot)?;
						Ok((place, name.clone(), now))
					}
					Variables::Globals { .. } => {
						let pointer = self.pointer_to(None, &format!("global.{}", name), vec![])?;
						pointed(pointer, name.clone())
					}
					Variables::Builtins => Err("BYOND built-in constants do not change".to_owned()),
					Variables::ObjectVars { object, expr: holder, .. } => {
						let pointer = self.pointer_to(None, &format!("{}.{}", HOLDER, name), vec![(HOLDER.to_owned(), object)])?;
						pointed(pointer, within(&holder, format!(".{}", name)))
					}
					Variables::ListContents { list, expr: holder, .. } => {
						if values::image_listed_by_name(&list).is_some() {
							return Err(values::IMAGE_VARS_BY_POSITION.to_owned());
						}
						let number = values::entry_number(name).ok_or_else(|| format!("the list has no entry {}", name))?;
						let runtime = |e: Error| format!("runtime error: {}", e.message());
						let entries = List::from_value(&list).map_err(runtime)?;
						let key = if entries.is_alist() {
							let (key, _) = entries
								.alist_pairs()
								.map_err(runtime)?
								.into_iter()
								.nth(number as usize - 1)
								.ok_or("the list has changed")?;
							Some(key)
						} else {
							let key = crate::entry(&entries, number).map_err(runtime)?;
							let has_value = key.raw().tag != ValueTag::Number
								&& crate::entry(&entries, &key).is_ok_and(|of_key| of_key.raw().tag != ValueTag::Null);
							has_value.then_some(key)
						};
						let pointer = match key {
							Some(key) => self.pointer_to(None, &format!("{}[{}]", HOLDER, KEY), vec![
								(HOLDER.to_owned(), list),
								(KEY.to_owned(), key),
							])?,
							None => self.pointer_to(None, &format!("{}[{}]", HOLDER, number), vec![(HOLDER.to_owned(), list)])?
						};
						pointed(pointer, within(&holder, name.clone()))
					}
					Variables::ListPair { key, of, entry, .. } => {
						if name != "value" {
							return Err("data breakpoints cannot be set on list keys".to_owned());
						}
						let pointer = self.pointer_to(None, &format!("{}[{}]", HOLDER, KEY), vec![
							(HOLDER.to_owned(), of),
							(KEY.to_owned(), key),
						])?;
						pointed(pointer, entry.unwrap_or_else(|| name.clone()))
					}
					Variables::Pointee { pointer, expr: holder, .. } => {
						pointed(pointer, within(&holder, String::new()).trim_start_matches('*').to_owned())
					}
				}
			}
		}
	}

	pub(super) fn watch_info(&mut self, place: &WatchPlace) -> Result<String, String> {
		self.watched_place(place).map(|(_, name, _)| name)
	}

	pub(super) fn watch_set(&mut self, place: &WatchPlace, condition: Option<String>, hit: Option<HitCondition>) -> Result<Watch, String> {
		let client = self.sessions.requester().ok_or("no requesting client")?;
		let (place, name, now) = self.watched_place(place)?;
		self.watches.next_watch += 1;
		let watch = Watch {
			id: self.watches.next_watch,
			name: name.clone(),
			value: values::stringify(&now)
		};
		self.watches.watched.push(Watched {
			id: watch.id,
			client,
			name,
			place,
			last: now,
			condition,
			hit,
			hits: 0,
			told: false
		});
		Ok(watch)
	}

	pub(super) fn watch_trigger(&mut self, id: u32, condition: Option<String>, hit: Option<HitCondition>) -> Result<Watch, String> {
		let client = self.sessions.requester();
		let watch = (self.watches.watched.iter_mut())
			.find(|watch| watch.id == id && Some(watch.client) == client)
			.ok_or("data breakpoint has ended")?;
		watch.told &= watch.condition == condition;
		watch.condition = condition;
		watch.hit = hit;
		watch.hits = 0;
		Ok(Watch {
			id,
			name: watch.name.clone(),
			value: values::stringify(&watch.last)
		})
	}

	pub(super) fn watch_unset(&mut self, id: u32) {
		let client = self.sessions.requester();
		self.watches.watched.retain(|watch| watch.id != id || Some(watch.client) != client);
	}
}

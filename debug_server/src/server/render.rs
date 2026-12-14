use super::*;

impl Pausing {
	pub(super) fn values_in(&self, vars: VariablesRef) -> Result<Vec<(String, Value)>, String> {
		let container = self
			.state
			.as_ref()
			.and_then(|state| state.get_variables(vars))
			.ok_or("variable reference expired after execution resumed")?;
		let gone = || "frame no longer exists".to_owned();
		match container {
			Variables::Arguments { frame } => {
				let frame = self.get_stack_frame(frame).ok_or_else(gone)?;
				let arguments = values::frame_arguments(frame).into_iter();
				Ok(arguments.map(|(name, _, value)| (name, value.clone())).collect())
			}
			Variables::Locals { frame } => {
				let asleep = self.frame_asleep(frame);
				let frame = self.get_stack_frame(frame).ok_or_else(gone)?;
				let locals = values::frame_locals(frame, asleep).into_iter();
				Ok(locals.map(|(name, value)| (name, value.clone())).collect())
			}
			Variables::Globals { .. } | Variables::Builtins => {
				let builtin = matches!(container, Variables::Builtins);
				let (listed, _) = values::listed_globals(builtin).map_err(|e| e.message().to_owned())?;
				let mut values = vec![];
				for (name, value) in listed {
					values.push((
						name,
						value.or_else(|why| crate::byond().string(why.as_str()).map_err(|e| e.message().to_owned()))?
					));
				}
				values.sort_by_key(|(name, _)| name.to_lowercase());
				Ok(values)
			}
			Variables::ObjectVars { object, .. } => Ok(object_values(&object)),
			_ => Err("rendering supports frame variables, globals, and object variables".to_owned())
		}
	}
}

impl Server {
	pub(super) fn handle_render(&mut self, frame_id: Option<u32>, expression: &str, depth: u32) {
		let (rendered, notes) = match expression.strip_prefix('#') {
			Some(command) => {
				Evaluation::begin();
				let text = self.handle_command(frame_id, command);
				(Ok(Rendered::Text(text)), Evaluation::callee_notes())
			}
			None => {
				let outcome = self.eval_expr(EvalRequest::new(frame_id, expression));
				(outcome.value.map(|value| render(&value, depth)), outcome.notes)
			}
		};
		self.send_callee_errors(notes);
		self.answer(Response::Render(rendered));
	}

	pub(super) fn handle_render_variables(&mut self, vars: VariablesRef, depth: u32) {
		let rendered = self
			.pause
			.values_in(vars)
			.map(|values| values.iter().map(|(name, value)| (name.clone(), render(value, depth))).collect());
		self.answer(Response::RenderVariables(rendered));
	}
}

pub(super) fn object_values(object: &Value) -> Vec<(String, Value)> {
	let names: Vec<String> = match values::primitive_fields(object) {
		Some(fields) => fields.iter().map(|&name| name.to_owned()).collect(),
		None => {
			if let Some(image) = object
				.get(byond_string!("vars"))
				.ok()
				.and_then(|vars| values::image_listed_by_name(&vars))
			{
				let mut read = values::image_vars(&image);
				read.sort_by_key(|(name, _)| name.to_lowercase());
				return read
					.into_iter()
					.filter(|(name, _)| name != "vars")
					.filter_map(|(name, read)| {
						let value = read.or_else(|unreadable| crate::byond().string(unreadable.message())).ok()?;
						Some((name, value))
					})
					.collect();
			}
			let Ok(vars) = object.get(byond_string!("vars")).and_then(|vars| List::from_value(&vars)) else {
				return vec![];
			};
			let mut names: Vec<String> = (1..=vars.len())
				.filter_map(|i| crate::entry(&vars, i).and_then(|name| name.to_string_lossy()).ok())
				.collect();
			names.sort_by_key(|name| name.to_lowercase());
			names
		}
	};
	names
		.into_iter()
		.filter(|name| name != "vars")
		.filter_map(|name| {
			let value = crate::byond().string_ref(name.as_str()).and_then(|var| object.get(var)).ok()?;
			Some((name, value))
		})
		.collect()
}

pub(super) fn render(value: &Value, depth: u32) -> Rendered {
	match value.raw().tag {
		ValueTag::Null => return Rendered::Null,
		ValueTag::Number => return Rendered::Number(unsafe { value.raw().data.number }),
		ValueTag::String => return Rendered::Text(value.to_string_lossy().unwrap_or_default()),
		_ => {}
	}

	if let Some(image) = values::image_listed_by_name(value) {
		let read = values::image_vars(&image);
		let len = read.len() as u32;
		let entries = (depth > 0).then(|| {
			read.into_iter()
				.map(|(name, read)| {
					let value = match read {
						Ok(value) => render(&value, depth - 1),
						Err(unreadable) => Rendered::Text(unreadable.message().to_owned())
					};
					(Rendered::Text(name), Some(value))
				})
				.collect()
		});
		return Rendered::List { len, entries };
	}

	if List::is_list(value) {
		let Ok(list) = List::from_value(value) else {
			return Rendered::Other {
				kind: "/list".to_owned(),
				text: values::stringify(value)
			};
		};
		let entries = (depth > 0).then(|| entries_of(&list, depth - 1));
		return Rendered::List { len: list.len(), entries };
	}

	if values::is_object(value) {
		let name = value.get(byond_string!("name")).ok().and_then(|name| name.to_string_lossy().ok());
		let vars = (depth > 1).then(|| {
			object_values(value)
				.iter()
				.map(|(name, value)| (name.clone(), render(value, depth - 1)))
				.collect()
		});
		return Rendered::Object {
			reference: reference(value),
			kind: values::kind(value).unwrap_or_default(),
			name,
			vars
		};
	}

	Rendered::Other {
		kind: values::kind(value).unwrap_or_default(),
		text: values::stringify(value)
	}
}

pub(super) fn entries_of(list: &List, depth: u32) -> Vec<(Rendered, Option<Rendered>)> {
	if list.is_alist() {
		return list
			.alist_pairs()
			.unwrap_or_default()
			.iter()
			.map(|(key, value)| (render(key, depth), Some(render(value, depth))))
			.collect();
	}
	let mut entries = vec![];
	for i in 1..=list.len() {
		let Ok(key) = crate::entry(list, i) else {
			continue;
		};
		let value = values::associated(list, &key).map(|value| render(&value, depth));
		entries.push((render(&key, depth), value));
	}
	entries
}

pub(super) fn reference(value: &Value) -> String {
	let id = unsafe { value.raw().data.id };
	format!("[0x{:x}]", (value.raw().tag.0 as u32) << 24 | id)
}

use dreammaker::ast::{Expression, Follow, ListAccessKind, PathOp, PropertyAccessKind, Term};

use super::*;

const RUNS_CODE: &str = "expression may run code, so it must be evaluated explicitly";

const TYPE_PATH_WHILE_INSPECTING: &str = "cannot resolve type paths while inspecting an evaluation runtime error";

impl Server {
	pub(super) fn read_expr_in(&mut self, frame_id: Option<u32>, expression: &str, allow_type_paths: bool) -> Result<Value, String> {
		let (file, line) = self.frame_place(frame_id);
		let expanded = crate::macros::expand(expression, crate::macros::Place { file: file.as_deref(), line })?;
		let parsed = dmasm::compiler::parse_expr(&expanded, crate::world_byond()).map_err(|e| e.to_string())?;
		let asleep = frame_id.is_some_and(|id| self.pause.frame_asleep(id));
		let frame = match frame_id {
			Some(id) => Some(self.pause.get_stack_frame(id).ok_or_else(|| format!("frame {} does not exist", id))?),
			None => None
		};
		auxtools::internals::instruction_hook::hear_all();
		read(&parsed, frame, asleep, allow_type_paths)
	}

	pub(super) fn handle_read(&mut self, frame_id: Option<u32>, expression: &str) {
		self.handle_read_in(frame_id, expression, true);
	}

	pub(super) fn handle_read_in(&mut self, frame_id: Option<u32>, expression: &str, allow_type_paths: bool) {
		let response = self
			.read_expr_in(frame_id, expression, allow_type_paths)
			.map(|result| EvalResponse {
				value: values::stringify(&result),
				variables: self.pause.value_to_variables_ref(&result, Some(format!("({})", expression)), frame_id),
				kind: values::kind(&result),
				entries: values::entries(&result)
			})
			.map_err(|message| EvalError {
				message,
				still_running: false
			});
		self.answer(Response::Eval(response));
	}
}

fn read(expression: &Expression, frame: Option<&debug::StackFrame>, asleep: bool, allow_type_paths: bool) -> Result<Value, String> {
	let runtime = |e: Error| format!("runtime error: {}", e.message());
	let Expression::Base { term, follow } = expression else {
		return Err(RUNS_CODE.to_owned());
	};
	let mut value = match &term.elem {
		Term::Null => crate::byond().null(),
		Term::Int(number) => crate::byond().number(*number as f32),
		Term::Float(number) => crate::byond().number(*number),
		Term::String(text) => {
			let bytes = dmasm::compiler::text_bytes(text).ok_or_else(|| format!("invalid string literal: {}", text))?;
			crate::byond().string_bytes(&bytes).map_err(runtime)?
		}
		Term::Prefab(prefab) if prefab.vars.is_empty() && prefab.path.iter().all(|(op, _)| *op == PathOp::Slash) => {
			if !allow_type_paths {
				return Err(TYPE_PATH_WHILE_INSPECTING.to_owned());
			}
			let path = prefab.path.to_string();
			let (tag, id) = crate::assemble_env::AssembleEnv::type_value(&path).ok_or_else(|| format!("undefined type path: {}", path))?;
			unsafe { Value::new(ValueTag(tag), ValueData { id }) }
		}
		Term::Expr(inner) => read(inner, frame, asleep, allow_type_paths)?,
		Term::Ident(name) => named(name, frame, asleep)?,
		Term::GlobalIdent(name) => global(name)?,
		_ => return Err(RUNS_CODE.to_owned())
	};
	for each in follow.iter() {
		value = match &each.elem {
			Follow::Field(kind, name) if *kind != PropertyAccessKind::Scope => {
				if value == crate::byond().null() && matches!(kind, PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon) {
					return Ok(crate::byond().null());
				}
				if value == crate::byond().global() {
					global(name)?
				} else {
					value.get(crate::byond().string_ref(name).map_err(runtime)?).map_err(runtime)?
				}
			}
			Follow::Index(kind, key) => {
				if value == crate::byond().null() && *kind == ListAccessKind::Safe {
					return Ok(crate::byond().null());
				}
				if !List::is_list(&value) {
					return Err(RUNS_CODE.to_owned());
				}
				let key = read(key, frame, asleep, allow_type_paths)?;
				if let Some(image) = values::image_listed_by_name(&value) {
					if let Some(name) = read_image_vars(&image, &key)? {
						value = name;
						continue;
					}
				}
				let list = List::from_value(&value).map_err(runtime)?;
				if key.raw().tag == ValueTag::Number && !list.is_alist() {
					let len = list.len();
					if list_position(&key).is_none_or(|position| position > len) {
						return Err(format!("runtime error: could not read entry {} of the list", key));
					}
				}
				crate::entry(&list, &key).map_err(runtime)?
			}
			_ => return Err(RUNS_CODE.to_owned())
		};
	}
	Ok(value)
}

fn list_position(key: &Value) -> Option<u32> {
	let index = unsafe { key.raw().data.number };
	(index.is_finite() && index >= 1.0 && f64::from(index) <= f64::from(u32::MAX)).then_some(index as u32)
}

fn read_image_vars(image: &Value, key: &Value) -> Result<Option<Value>, String> {
	if key.raw().tag != ValueTag::Number {
		return Ok(None);
	}
	let names = values::image_var_names(image);
	let name = list_position(key)
		.and_then(|position| names.get(position as usize - 1))
		.ok_or_else(|| format!("runtime error: could not read entry {} of the list", key))?;
	crate::byond()
		.string(name.as_str())
		.map(Some)
		.map_err(|e| format!("runtime error: {}", e.message()))
}

fn named(name: &str, frame: Option<&debug::StackFrame>, asleep: bool) -> Result<Value, String> {
	if let Some(frame) = frame {
		match name {
			"src" => return Ok(frame.src.clone()),
			"usr" => return Ok(frame.usr.clone()),
			"." => return Ok(frame.dot.clone()),
			"args" => {
				if let Some((_, value)) = frame
					.args
					.iter()
					.find(|(arg, _)| arg.as_ref().is_some_and(|arg| String::from(arg) == "args"))
				{
					return Ok(value.clone());
				}
				let args = crate::byond().new_list().map_err(|e| e.to_string())?;
				for (_, value) in &frame.args {
					args.append(value).map_err(|e| e.to_string())?;
				}
				return Ok(Value::from(args));
			}
			_ => {}
		}
		let mut visible = values::visible_locals(frame, asleep).into_iter().zip(&frame.locals);
		if let Some((_, (_, value))) = visible.find(|(local, _)| local.as_deref() == Some(name)) {
			return Ok(value.clone());
		}
		if let Some((_, value)) = frame
			.args
			.iter()
			.find(|(arg, _)| arg.as_ref().is_some_and(|arg| String::from(arg) == name))
		{
			return Ok(value.clone());
		}
		match crate::hot_reload::frame_static(&frame.proc, name) {
			Ok(Some(id)) => return slot_value(id),
			Err(crate::hot_reload::Unresolved::Ambiguous(slots)) => return Err(ambiguous(name, slots)),
			Err(crate::hot_reload::Unresolved::NotFound) => return Err(dmasm::compiler::CompileError::StaticNotFound(name.to_owned()).to_string()),
			Ok(None) => {}
		}
		if frame.src != crate::byond().null() {
			if let Ok(value) = crate::byond().string_ref(name).and_then(|var| frame.src.get(var)) {
				return Ok(value);
			}
		}
	}
	match name {
		"world" => Ok(crate::byond().world()),
		"global" => Ok(crate::byond().global()),
		_ => global(name)
	}
}

fn slot_value(id: u32) -> Result<Value, String> {
	unsafe { runtime_tables::global_value(id) }.map(|value| unsafe { Value::from_raw_borrowed(value) })
}

fn ambiguous(name: &str, slots: usize) -> String {
	dmasm::compiler::CompileError::AmbiguousGlobal {
		name: name.to_owned(),
		slots
	}
	.to_string()
}

fn global(name: &str) -> Result<Value, String> {
	if name == "vars" {
		return Ok(unsafe { Value::new(ValueTag::GlobalVars, ValueData { id: 0 }) });
	}
	match crate::hot_reload::evaluated_global(name) {
		Ok(Some(id)) => slot_value(id),
		Ok(None) => Err(format!("undefined variable: {}", name)),
		Err(slots) => Err(ambiguous(name, slots))
	}
}

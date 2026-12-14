use super::*;

const MOST_COMPLETIONS: usize = 200;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) enum Variables {
	Arguments {
		frame: u32
	},
	Locals {
		frame: u32
	},
	Globals {
		frame: u32
	},
	Builtins,
	ObjectVars {
		object: Value,
		expr: Option<String>,
		frame: Option<u32>
	},
	ListContents {
		list: Value,
		expr: Option<String>,
		frame: Option<u32>
	},
	ListPair {
		key: Value,
		of: Value,
		entry: Option<String>,
		frame: Option<u32>
	},
	Pointee {
		pointer: Value,
		expr: Option<String>,
		frame: Option<u32>
	}
}

impl Variables {
	const fn frame(&self) -> Option<u32> {
		match self {
			Variables::Arguments { frame } | Variables::Locals { frame } | Variables::Globals { frame } => Some(*frame),
			Variables::ObjectVars { frame, .. }
			| Variables::ListContents { frame, .. }
			| Variables::ListPair { frame, .. }
			| Variables::Pointee { frame, .. } => *frame,
			Variables::Builtins => None
		}
	}
}

pub(crate) fn visible_locals(frame: &debug::StackFrame, asleep: bool) -> Vec<Option<String>> {
	let names: Vec<String> = frame.locals.iter().map(|(name, _)| String::from(name)).collect();
	let shared = |name: &String| names.iter().filter(|other| *other == name).count() > 1;
	if !names.iter().any(shared) {
		return names.into_iter().map(Some).collect();
	}
	let at = if asleep {
		(frame.offset as u32).saturating_sub(1)
	} else {
		frame.offset as u32
	};
	let bound = crate::local_scopes::for_frame(frame);
	let old_code = Codes::old_code_of(frame);
	let before = old_code.is_none() && crate::instruction_hooking::hooked_at(&frame.proc, at as usize);
	let code = old_code.unwrap_or_else(|| code_index::of(&frame.proc));
	resolve_visible_locals(&names, &code, bound.as_deref(), at, before)
}

fn resolve_visible_locals(
	names: &[String],
	code: &Code,
	bound: Option<&crate::local_scopes::BoundScopes>,
	at: u32,
	before: bool
) -> Vec<Option<String>> {
	let shared = |name: &String| names.iter().filter(|other| *other == name).count() > 1;
	if !names.iter().any(shared) {
		return names.iter().cloned().map(Some).collect();
	}
	let scope_at = code.scope_offset(at, before);
	let rank = |slot: usize| {
		code.local_use(slot as u32)
			.filter(|(first, _)| *first <= at)
			.map(|(first, last)| (at <= last, first))
	};
	names
		.iter()
		.enumerate()
		.map(|(slot, name)| {
			if !shared(name) {
				return Some(name.clone());
			}
			if let Some(bound) = bound {
				let choice = match scope_at {
					Some(offset) => bound.choice(name, offset),
					None => Some(crate::local_scopes::SlotChoice::Hidden)
				};
				if let Some(choice) = choice {
					match choice {
						crate::local_scopes::SlotChoice::Slot(chosen) => return (chosen == slot as u32).then(|| name.clone()),
						crate::local_scopes::SlotChoice::Hidden => return None,
						crate::local_scopes::SlotChoice::Fallback => {}
					}
				}
			}
			let mine = rank(slot)?;
			let meant = names
				.iter()
				.enumerate()
				.filter(|(other, other_name)| *other != slot && *other_name == name)
				.filter_map(|(other, _)| rank(other))
				.all(|theirs| theirs < mine);
			meant.then(|| name.clone())
		})
		.collect()
}

pub(super) const fn primitive_fields(value: &Value) -> Option<&'static [&'static str]> {
	match value.raw().tag {
		ValueTag::Vector => Some(&["x", "y", "z", "len", "size"]),
		ValueTag::PixLoc => Some(&["x", "y", "z", "step_x", "step_y", "loc"]),
		ValueTag::Callee => Some(&["proc", "file", "line", "src", "usr", "args", "caller"]),
		ValueTag::SaveFile => Some(&["type", "name", "cd", "dir", "eof", "byond_version", "byond_build"]),
		_ => None
	}
}

const BUILDS_WHERE_IMAGE_VARS_NAME_PIXLOC: std::ops::RangeInclusive<u32> = 1665..=1668;

const IMAGE_BUILTIN_VARS_NAMING_PIXLOC: [&str; 60] = [
	"animate_movement",
	"loc",
	"x",
	"y",
	"z",
	"screen_loc",
	"pixel_step_size",
	"glide_size",
	"vis_contents",
	"type",
	"parent_type",
	"tag",
	"name",
	"desc",
	"suffix",
	"text",
	"icon",
	"icon_state",
	"overlays",
	"underlays",
	"dir",
	"visibility",
	"luminosity",
	"opacity",
	"density",
	"layer",
	"gender",
	"mouse_over_pointer",
	"mouse_drag_pointer",
	"mouse_drop_pointer",
	"mouse_drop_zone",
	"verbs",
	"vars",
	"contents",
	"invisibility",
	"infra_luminosity",
	"pixel_x",
	"pixel_y",
	"mouse_opacity",
	"pixel_z",
	"override",
	"maptext",
	"maptext_width",
	"maptext_height",
	"transform",
	"alpha",
	"color",
	"blend_mode",
	"appearance",
	"maptext_x",
	"maptext_y",
	"plane",
	"appearance_flags",
	"pixel_w",
	"filters",
	"render_source",
	"render_target",
	"icon_w",
	"icon_z",
	"pixloc"
];

const IMAGE_VAR_UNREADABLE: &str = "BYOND 516.1665 to 516.1668 cannot read this variable";

pub(super) const IMAGE_VARS_BY_POSITION: &str = "BYOND 516.1665 to 516.1668 cannot index an image's vars list by position";

pub(super) fn image_listed_by_name(vars: &Value) -> Option<Value> {
	let unlistable = vars.raw().tag == ValueTag::ImageVars && BUILDS_WHERE_IMAGE_VARS_NAME_PIXLOC.contains(&auxtools::internals::version::get().1);
	unlistable.then(|| unsafe { Value::new(ValueTag::Image, vars.raw().data) })
}

fn declared_var_names(image: &Value) -> Vec<String> {
	let Ok(path) = image.get(byond_string!("type")) else {
		return vec![];
	};
	let Ok(table) = (unsafe { runtime_tables::type_field(path.raw().data.id, runtime_tables::type_fields::VAR_TABLE) }) else {
		return vec![];
	};
	let entries = unsafe { runtime_tables::misc_words(table) }.unwrap_or_default();
	entries
		.as_chunks::<4>()
		.0
		.iter()
		.map(|&[name, ..]| String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(name)) }))
		.collect()
}

pub(super) fn image_var_names(image: &Value) -> Vec<String> {
	let mut names: Vec<String> = declared_var_names(image)
		.into_iter()
		.filter(|name| !IMAGE_BUILTIN_VARS_NAMING_PIXLOC.contains(&name.as_str()))
		.collect();
	names.extend(IMAGE_BUILTIN_VARS_NAMING_PIXLOC.iter().map(|&name| name.to_owned()));
	names
}

pub(super) fn image_vars(image: &Value) -> Vec<(String, DMResult)> {
	image_var_names(image)
		.into_iter()
		.map(|name| {
			let read = crate::byond().string_ref(name.as_str()).and_then(|var| image.get(var));
			(name, read.map_err(|_| Error::new(ErrorKind::VarRead, IMAGE_VAR_UNREADABLE)))
		})
		.collect()
}

pub(super) fn is_object(value: &Value) -> bool {
	if value == &crate::byond().global() {
		return true;
	}

	primitive_fields(value).is_some() || value.get(byond_string!("vars")).is_ok_and(|vars| List::is_list(&vars))
}

pub(super) fn stringify(value: &Value) -> String {
	if let Some(image) = image_listed_by_name(value) {
		return format!("/list {{len = {}}}", image_var_names(&image).len());
	}
	if List::is_list(value) {
		match List::from_value(value) {
			Ok(list) => format!("/{} {{len = {}}}", if list.is_alist() { "alist" } else { "list" }, list.len()),
			Err(error) => format!("/list (could not read length: {:?})", error.message())
		}
	} else {
		match value.format() {
			Ok(v) if v.is_empty() => match value.raw().tag {
				ValueTag::World => "world".to_owned(),
				ValueTag::Pointer => "pointer (target no longer exists)".to_owned(),
				ValueTag::Image => value
					.get(byond_string!("type"))
					.map_or_else(|_| "/image".to_owned(), |path| stringify(&path)),
				ValueTag::Appearance => "appearance".to_owned(),
				_ => value.raw().to_string()
			},
			Ok(value) => value,
			Err(error) => {
				format!("{} (could not format value: {:?})", value.raw(), error.message())
			}
		}
	}
}

pub(super) fn kind(value: &Value) -> Option<String> {
	use ValueTag as Tag;
	if List::is_list(value) {
		return Some(
			if List::from_value(value).is_ok_and(|list| list.is_alist()) {
				"/alist"
			} else {
				"/list"
			}
			.to_owned()
		);
	}
	let word = match value.raw().tag {
		Tag::Null => "null",
		Tag::Number => "num",
		Tag::String => "text",
		Tag::World => "/world",
		Tag::Resource | Tag::File => "file",
		Tag::ProcRef => "proc",
		Tag::Pointer => "pointer",
		Tag::Appearance => "appearance",
		Tag::Vector => "/vector",
		Tag::PixLoc => "/pixloc",
		Tag::Callee => "/callee",
		Tag::MobTypepath
		| Tag::ObjTypepath
		| Tag::TurfTypepath
		| Tag::AreaTypepath
		| Tag::DatumTypepath
		| Tag::SaveFileTypepath
		| Tag::ListTypepath
		| Tag::ClientTypepath
		| Tag::ImageTypepath
		| Tag::BuiltinTypepath => "path",
		_ => return value.get(byond_string!("type")).ok().map(|path| stringify(&path))
	};
	Some(word.to_owned())
}

pub(super) fn literal(value: &Value) -> Option<String> {
	use ValueTag as Tag;
	match value.raw().tag {
		Tag::String => {
			let string = StringRef::from_value(value.clone())?;
			text_literal(unsafe { string.as_bytes() })
		}
		Tag::Number | Tag::MobTypepath | Tag::ObjTypepath | Tag::TurfTypepath | Tag::AreaTypepath | Tag::DatumTypepath => Some(stringify(value)),
		_ => None
	}
}

pub(super) fn text_literal(bytes: &[u8]) -> Option<String> {
	let mut literal = String::with_capacity(bytes.len() + 2);
	literal.push('"');
	for c in std::str::from_utf8(bytes).ok()?.chars() {
		match c {
			'\\' | '"' | '[' | ']' => {
				literal.push('\\');
				literal.push(c);
			}
			'\n' => literal.push_str("\\n"),
			'\t' => literal.push_str("\\t"),
			_ if c.is_control() => return None,
			_ => literal.push(c)
		}
	}
	literal.push('"');
	Some(literal)
}

pub(super) fn associated(list: &List, key: &Value) -> Option<Value> {
	if key.raw().tag == ValueTag::Number {
		return None;
	}
	crate::entry(list, key).ok().filter(|value| value.raw().tag != ValueTag::Null)
}

pub(super) fn entry_expr(list: &str, key: &Value, position: Option<u32>) -> Option<String> {
	use ValueTag as Tag;
	if let Some(key) = literal(key) {
		return Some(format!("{}[{}]", list, key));
	}
	let locatable = matches!(
		key.raw().tag,
		Tag::Turf | Tag::Obj | Tag::Mob | Tag::Area | Tag::Client | Tag::Image | Tag::Datum | Tag::List | Tag::Alist
	);
	if locatable {
		return Some(format!("{}[locate(\"\\{}\")]", list, render::reference(key)));
	}
	position.map(|i| format!("{}[{}[{}]]", list, list, i))
}

pub(super) fn entries(value: &Value) -> Option<u32> {
	if let Some(image) = image_listed_by_name(value) {
		return Some(image_var_names(&image).len() as u32);
	}
	if !List::is_list(value) {
		return None;
	}
	List::from_value(value).ok().map(|list| list.len())
}

pub(super) type ListedValues = Vec<(String, Result<Value, String>)>;

pub(super) fn listed_globals(builtin: bool) -> Result<(ListedValues, usize), Error> {
	let builtins = builtin_constants();
	let slot_value = |slot: u32| {
		unsafe { runtime_tables::global_value(slot) }
			.map(|value| unsafe { Value::from_raw_borrowed(value) })
			.map_err(|message| Error::new(ErrorKind::Other, message))
	};
	let mut listed = vec![];
	let mut constants = 0;
	for (name, row) in hot_reload::listed_globals() {
		if builtins.contains(&name) != builtin {
			constants += 1;
			continue;
		}
		listed.push(match row {
			hot_reload::ListedGlobal::Global(Ok(slot)) => (name, Ok(slot_value(slot)?)),
			hot_reload::ListedGlobal::Global(Err(slots)) => {
				let why = dmasm::compiler::CompileError::AmbiguousGlobal { name: name.clone(), slots }.to_string();
				(name, Err(why))
			}
			hot_reload::ListedGlobal::TypeStatic { owner, slot } => (format!("{}::{}", owner, name), Ok(slot_value(slot)?))
		});
	}
	Ok((listed, constants))
}

pub(super) fn builtin_constants() -> std::collections::HashSet<String> {
	let mut names = std::collections::HashSet::new();
	let mut in_consts = false;
	for line in crate::stddef::get_stddef(crate::byond()).unwrap_or_default().lines() {
		if line.trim_end() == "var/const" {
			in_consts = true;
		} else if in_consts && line.starts_with([' ', '\t']) {
			if let Some(name) = line.split(['=', '/']).next().map(str::trim).filter(|name| !name.is_empty()) {
				names.insert(name.to_owned());
			}
		} else if !line.trim().is_empty() {
			in_consts = false;
		}
	}
	names
}

pub(super) fn frame_arguments(frame: &debug::StackFrame) -> Vec<(String, String, &Value)> {
	let mut values = vec![
		("src".to_owned(), "src".to_owned(), &frame.src),
		("usr".to_owned(), "usr".to_owned(), &frame.usr),
	];

	let mut unnamed_count = 0;
	for (i, (name, value)) in frame.args.iter().enumerate() {
		let (name, expr) = match name {
			Some(name) => (String::from(name), String::from(name)),
			None => {
				unnamed_count += 1;
				(format!("extra argument #{}", unnamed_count), format!("args[{}]", i + 1))
			}
		};
		values.push((name, expr, value));
	}

	values
}

pub(super) fn argument_index(frame: &debug::StackFrame, name: &str) -> Option<usize> {
	let unnamed: Option<usize> = name.strip_prefix("extra argument #").and_then(|n| n.parse().ok());
	let mut without_names = 0;
	frame.args.iter().position(|(arg, _)| match arg {
		Some(arg) => String::from(arg) == name,
		None => {
			without_names += 1;
			unnamed == Some(without_names)
		}
	})
}

pub(super) fn frame_locals(frame: &debug::StackFrame, asleep: bool) -> Vec<(String, &Value)> {
	let mut values = vec![(".".to_owned(), &frame.dot)];
	let visible = visible_locals(frame, asleep).into_iter().zip(&frame.locals);
	values.extend(visible.filter_map(|(name, (_, local))| Some((name?, local))));
	values
}

pub(super) fn types_of(value: &Value) -> Vec<String> {
	let mut types = vec![];
	let mut path = value.get(byond_string!("type")).ok();
	while let Some(this) = path.filter(|path| path.raw().tag != ValueTag::Null) {
		let name = stringify(&this);
		if !name.starts_with('/') || types.contains(&name) || types.len() > 64 {
			break;
		}
		types.push(name);
		path = this.get(byond_string!("parent_type")).ok();
	}
	types
}

pub(super) fn members_of(value: &Value, found: &mut BTreeMap<String, bool>) {
	if let Some(fields) = primitive_fields(value) {
		found.extend(fields.iter().map(|&name| (name.to_owned(), false)));
	} else if let Some(image) = value.get(byond_string!("vars")).ok().and_then(|vars| image_listed_by_name(&vars)) {
		found.extend(image_var_names(&image).into_iter().map(|name| (name, false)));
	} else if let Ok(vars) = value.get(byond_string!("vars")).and_then(|vars| List::from_value(&vars)) {
		for i in 1..=vars.len() {
			if let Ok(name) = crate::entry(&vars, i).and_then(|name| name.to_string_lossy()) {
				found.insert(name, false);
			}
		}
	}

	let types = types_of(value);
	if types.is_empty() {
		return;
	}
	each_proc(|owner, name| {
		if types.iter().any(|path| path == owner) {
			found.entry(name.to_owned()).or_insert(true);
		}
	});
}

fn each_proc(mut each: impl FnMut(&str, &str)) {
	for id in 0..unsafe { auxtools::internals::runtime_tables::proc_count() } {
		let Some(proc) = crate::proc_by_id(raw_types::procs::ProcId::new(id)) else {
			continue;
		};
		let Some((owner, name)) = proc.path().rsplit_once('/') else {
			continue;
		};
		if name.starts_with("auxtools_") || name.ends_with(')') || name.is_empty() {
			continue;
		}
		if !crate::byond().proc_overrides(proc.path()).iter().any(|linked| linked.id() == proc.id()) {
			continue;
		}
		each(owner, name);
	}
}

fn root_procs(found: &mut BTreeMap<String, bool>) {
	each_proc(|owner, name| {
		if owner.is_empty() {
			found.entry(name.to_owned()).or_insert(true);
		}
	});
}

fn global_names(found: &mut BTreeMap<String, bool>) {
	if let Ok(names) = List::from_value(&unsafe { Value::new(ValueTag::GlobalVars, ValueData { id: 0 }) }) {
		for i in 1..=names.len() {
			if let Ok(name) = crate::entry(&names, i).and_then(|name| name.to_string_lossy()) {
				found.entry(name).or_insert(false);
			}
		}
	}
	for name in hot_reload::added_globals() {
		found.entry(name).or_insert(false);
	}
}

pub(super) fn entry_number(name: &str) -> Option<u32> {
	name.strip_prefix('[')?.strip_suffix(']')?.parse().ok().filter(|&n| n > 0)
}

impl Server {
	pub(super) fn handle_scopes(&mut self, frame_id: u32) {
		let response = match &self.pause.state {
			Some(state) if self.pause.get_stack_frame(frame_id).is_some() => Response::Scopes {
				arguments: Some(state.get_ref(Variables::Arguments { frame: frame_id })),
				locals: Some(state.get_ref(Variables::Locals { frame: frame_id })),
				globals: Some(state.get_ref(Variables::Globals { frame: frame_id }))
			},
			_ => Response::Scopes {
				arguments: None,
				locals: None,
				globals: None
			}
		};

		self.answer(response);
	}

	pub(super) fn handle_variables(&mut self, vars: VariablesRef, start: Option<u32>, count: Option<u32>) {
		let listed = match self.pause.state.as_ref().and_then(|state| state.get_variables(vars)) {
			Some(container) => self.pause.list_variables(container, start, count),
			None => Ok(vec![])
		};

		let vars = listed.unwrap_or_else(|e| {
			self.notify(format!("Could not list variables: {}", e.message()));
			vec![]
		});
		self.answer(Response::Variables { vars });
	}

	pub(super) fn complete(&mut self, frame_id: Option<u32>, base: Option<&str>, prefix: &str) -> Vec<Completion> {
		self.complete_in(frame_id, base, prefix, true)
	}

	pub(super) fn complete_in(&mut self, frame_id: Option<u32>, base: Option<&str>, prefix: &str, allow_type_paths: bool) -> Vec<Completion> {
		let mut found: BTreeMap<String, bool> = BTreeMap::new();
		match base {
			Some(base) => {
				let Ok(value) = self.read_expr_in(frame_id, base, allow_type_paths) else {
					return vec![];
				};
				if value == crate::byond().global() {
					global_names(&mut found);
					root_procs(&mut found);
				} else {
					members_of(&value, &mut found);
				}
			}

			None => {
				let mut src = None;
				if let Some(frame_id) = frame_id {
					let asleep = self.pause.frame_asleep(frame_id);
					if let Some(frame) = self.pause.get_stack_frame(frame_id) {
						for name in [".", "src", "usr", "args"] {
							found.insert(name.to_owned(), false);
						}
						found.extend(
							frame
								.args
								.iter()
								.filter_map(|(name, _)| name.as_ref())
								.map(|name| (String::from(name), false))
						);
						found.extend(visible_locals(frame, asleep).into_iter().flatten().map(|name| (name, false)));
						src = Some(frame.src.clone()).filter(|src| *src != crate::byond().null());
					}
				}
				if let Some(src) = &src {
					members_of(src, &mut found);
				}

				for name in ["world", "global"] {
					found.entry(name.to_owned()).or_insert(false);
				}
				global_names(&mut found);
				root_procs(&mut found);
			}
		}

		let prefix = prefix.to_lowercase();
		found
			.into_iter()
			.filter(|(name, _)| name.to_lowercase().starts_with(&prefix))
			.take(MOST_COMPLETIONS)
			.map(|(name, proc)| Completion { name, proc })
			.collect()
	}

	pub(super) fn set_variable(&mut self, vars: VariablesRef, name: &str, value: &str, notes: &mut EvalNotes) -> Result<Variable, String> {
		let container = self
			.pause
			.state
			.as_ref()
			.and_then(|state| state.get_variables(vars))
			.ok_or("variable reference expired after execution resumed")?;
		let outcome = self.eval_expr(EvalRequest::new(container.frame(), value));
		*notes = outcome.notes;
		if let Some(state) = self.pause.state.as_mut() {
			state.invalidate_stacks();
		}
		let value = outcome.value?;

		auxtools::internals::instruction_hook::hear_all();
		Evaluation::forget_error();
		let world = crate::WorldWatch::start();
		let written = self.pause.write_variable(&container, name, &value);
		world.stop_if_ended();
		self.refresh_watches();
		if let Some(state) = self.pause.state.as_mut() {
			state.invalidate_stacks();
		}
		if let Some(error) = Evaluation::take_error() {
			return Err(format!("runtime error: {}", error));
		}
		written?;

		if let Variables::ListPair { entry, .. } = &container {
			return Ok(self.pause.value_to_variable(name.to_owned(), &value, entry.clone(), container.frame()));
		}

		let (start, count) = match &container {
			Variables::ListContents { .. } => (entry_number(name).map(|n| n - 1), Some(1)),
			_ => (None, None)
		};
		let listed = self.pause.list_variables(container, start, count).map_err(|e| e.message().to_owned())?;
		listed
			.into_iter()
			.find(|variable| variable.name == name)
			.ok_or_else(|| format!("variable {} no longer exists", name))
	}
}

impl Pausing {
	pub(super) fn value_to_variable(&self, name: String, value: &Value, expr: Option<String>, frame: Option<u32>) -> Variable {
		Variable {
			name,
			value: stringify(value),
			variables: self.value_to_variables_ref(value, expr.clone(), frame),
			kind: kind(value),
			entries: entries(value),
			expr
		}
	}

	pub(super) fn value_to_variables_ref(&self, value: &Value, expr: Option<String>, frame: Option<u32>) -> Option<VariablesRef> {
		match self.state.as_ref() {
			Some(state) if List::is_list(value) => Some(state.get_ref(Variables::ListContents {
				list: value.clone(),
				expr,
				frame
			})),

			Some(state) if is_object(value) => Some(state.get_ref(Variables::ObjectVars {
				object: value.clone(),
				expr,
				frame
			})),

			Some(state) if value.raw().tag == ValueTag::Pointer && auxtools::internals::pointer::read_raw(value).is_some() => {
				Some(state.get_ref(Variables::Pointee {
					pointer: value.clone(),
					expr,
					frame
				}))
			}

			_ => None
		}
	}

	pub(super) fn list_to_variables(
		&mut self,
		value: &Value,
		expr: Option<&str>,
		frame: Option<u32>,
		start: Option<u32>,
		count: Option<u32>
	) -> Result<Vec<Variable>, Error> {
		let state = self.state.as_ref().unwrap();
		if let Some(image) = image_listed_by_name(value) {
			return self.image_vars_to_entries(&image, value, expr, frame, start, count);
		}
		let list = List::from_value(value)?;
		let len = list.len();
		let first = start.unwrap_or(0).min(len);
		let last = count.map_or(len, |count| first.saturating_add(count).min(len));

		let alist = list.is_alist();
		let pair = |i: u32, key: Value, value: Value| {
			let entry = expr.and_then(|list| entry_expr(list, &key, (!alist).then_some(i)));
			Variable {
				name: format!("[{}]", i),
				value: format!("{} = {}", stringify(&key), stringify(&value)),
				kind: kind(&value),
				entries: None,
				expr: entry.clone(),
				variables: Some(state.get_ref(Variables::ListPair {
					key,
					of: Value::from(&list),
					entry,
					frame
				}))
			}
		};

		if alist {
			return Ok(list
				.alist_pairs()?
				.into_iter()
				.enumerate()
				.skip(first as usize)
				.take((last - first) as usize)
				.map(|(i, (key, value))| pair(i as u32 + 1, key, value))
				.collect());
		}

		let mut variables = vec![];

		for i in first + 1..=last {
			let key = crate::entry(&list, i)?;

			if let Some(value) = associated(&list, &key) {
				variables.push(pair(i, key, value));
				continue;
			}

			variables.push(self.value_to_variable(format!("[{}]", i), &key, expr.map(|list| format!("{}[{}]", list, i)), frame));
		}

		Ok(variables)
	}

	fn image_vars_to_entries(
		&mut self,
		image: &Value,
		list: &Value,
		expr: Option<&str>,
		frame: Option<u32>,
		start: Option<u32>,
		count: Option<u32>
	) -> Result<Vec<Variable>, Error> {
		let state = self.state.as_ref().unwrap();
		let read = image_vars(image);
		let len = read.len();
		let first = (start.unwrap_or(0) as usize).min(len);
		let last = count.map_or(len, |count| first.saturating_add(count as usize).min(len));
		let mut variables = vec![];
		for (i, (name, read)) in read.into_iter().enumerate().take(last).skip(first) {
			let position = format!("[{}]", i + 1);
			let key = crate::byond().string(name.as_str())?;
			let variable = match read {
				Ok(value) => {
					let entry = expr.and_then(|list| entry_expr(list, &key, None));
					Variable {
						name: position,
						value: format!("{} = {}", stringify(&key), stringify(&value)),
						kind: kind(&value),
						entries: None,
						expr: entry.clone(),
						variables: Some(state.get_ref(Variables::ListPair {
							key,
							of: list.clone(),
							entry,
							frame
						}))
					}
				}
				Err(unreadable) => unreadable_variable(position, &unreadable)
			};
			variables.push(variable);
		}
		Ok(variables)
	}

	pub(super) fn object_to_variables(&mut self, value: &Value, expr: Option<&str>, frame: Option<u32>) -> Result<Vec<Variable>, Error> {
		let member = |name: &str| expr.map(|object| format!("{}.{}", object, name));

		if let Some(fields) = primitive_fields(value) {
			return fields
				.iter()
				.map(|&name| Ok(self.value_to_variable(name.to_owned(), &value.get(crate::byond().string_ref(name)?)?, member(name), frame)))
				.collect();
		}

		let vars = value.get(byond_string!("vars"))?;
		let read = match image_listed_by_name(&vars) {
			Some(image) => image_vars(&image),
			None => {
				let vars = List::from_value(&vars)?;
				let mut read = vec![];
				for i in 1..=vars.len() {
					let name = crate::entry(&vars, i)?.to_string_lossy()?;
					let value = value.get(crate::byond().string_ref(name.as_str())?)?;
					read.push((name, Ok(value)));
				}
				read
			}
		};

		let mut variables = vec![];
		let mut listed_first = vec![];

		for (name, read) in read {
			let expr = member(&name);
			let variable = match read {
				Ok(value) => self.value_to_variable(name, &value, expr, frame),
				Err(unreadable) => unreadable_variable(name, &unreadable)
			};
			if variable.name == "type" {
				listed_first.push(variable);
			} else {
				variables.push(variable);
			}
		}

		variables.sort_by_key(|a| a.name.to_lowercase());
		listed_first.append(&mut variables);

		Ok(listed_first)
	}

	pub(super) fn globals_to_variables(&mut self, builtin: bool, frame: Option<u32>) -> Result<Vec<Variable>, Error> {
		let (listed, constants) = listed_globals(builtin)?;
		let mut variables = vec![];
		for (name, value) in listed {
			match value {
				Ok(value) => {
					let expr = if name.contains("::") { name.clone() } else { format!("global.{}", name) };
					variables.push(self.value_to_variable(name, &value, Some(expr), frame));
				}
				Err(value) => variables.push(Variable {
					name,
					value,
					variables: None,
					kind: None,
					expr: None,
					entries: None
				})
			}
		}
		variables.sort_by_key(|a| a.name.to_lowercase());

		if !builtin && constants > 0 {
			variables.push(Variable {
				name: "(BYOND built-ins)".to_owned(),
				value: format!("{} constants", constants),
				variables: self.state.as_ref().map(|state| state.get_ref(Variables::Builtins)),
				kind: None,
				expr: None,
				entries: None
			});
		}
		Ok(variables)
	}

	pub(super) fn get_args(&mut self, frame_index: u32) -> Vec<Variable> {
		let Some(frame) = self.get_stack_frame(frame_index) else {
			return vec![];
		};
		frame_arguments(frame)
			.into_iter()
			.map(|(name, expr, value)| self.value_to_variable(name, value, Some(expr), Some(frame_index)))
			.collect()
	}

	pub(super) fn get_locals(&mut self, frame_index: u32) -> Vec<Variable> {
		let asleep = self.frame_asleep(frame_index);
		let Some(frame) = self.get_stack_frame(frame_index) else {
			return vec![];
		};
		frame_locals(frame, asleep)
			.into_iter()
			.map(|(name, value)| self.value_to_variable(name.clone(), value, Some(name), Some(frame_index)))
			.collect()
	}

	pub(super) fn list_variables(&mut self, container: Variables, start: Option<u32>, count: Option<u32>) -> Result<Vec<Variable>, Error> {
		match container {
			Variables::Arguments { frame } => Ok(self.get_args(frame)),
			Variables::Locals { frame } => Ok(self.get_locals(frame)),
			Variables::Globals { frame } => self.globals_to_variables(false, Some(frame)),
			Variables::Builtins => self.globals_to_variables(true, None),
			Variables::ObjectVars { object, expr, frame } => self.object_to_variables(&object, expr.as_deref(), frame),
			Variables::ListContents { list, expr, frame } => self.list_to_variables(&list, expr.as_deref(), frame, start, count),
			Variables::ListPair { key, of, entry, frame } => {
				let value = crate::entry(&List::from_value(&of)?, &key)?;
				Ok(vec![
					self.value_to_variable("key".to_owned(), &key, None, frame),
					self.value_to_variable("value".to_owned(), &value, entry, frame),
				])
			}
			Variables::Pointee { pointer, expr, frame } => Ok(match auxtools::internals::pointer::read(&pointer) {
				Some(named) => vec![self.value_to_variable("*".to_owned(), &named, expr.map(|pointer| format!("*{}", pointer)), frame)],
				None => vec![]
			})
		}
	}

	pub(super) fn write_variable(&mut self, container: &Variables, name: &str, value: &Value) -> Result<(), String> {
		let runtime = |e: Error| format!("runtime error: {}", e.message());
		unsafe fn put(slot: *mut raw_types::values::Value, value: &Value) {
			unsafe {
				let _ = Value::from_raw_owned(*slot);
				let value = value.clone();
				*slot = value.raw();
				std::mem::forget(value);
			}
		}

		match container {
			Variables::Locals { frame } => {
				let asleep = self.frame_asleep(*frame);
				let frame = self.get_stack_frame(*frame).ok_or("frame no longer exists")?;
				if name == "." {
					unsafe { put((*frame.context).dot_mut(), value) };
					return Ok(());
				}
				let visible = visible_locals(frame, asleep);
				let mut named = visible.iter().enumerate().filter(|(_, local)| local.as_deref() == Some(name));
				match (named.next(), named.next()) {
					(Some((index, _)), None) => {
						unsafe { put((*(*frame.context).locals()).add(index), value) };
						Ok(())
					}
					(Some(_), Some(_)) => Err(format!("proc has more than one local variable named {}", name)),
					_ => Err(format!("frame has no local variable named {}", name))
				}
			}

			Variables::Arguments { frame } => {
				let frame = self.get_stack_frame(*frame).ok_or("frame no longer exists")?;
				match name {
					"src" => unsafe { put(&raw mut (*frame.instance).src, value) },
					"usr" => unsafe { put(&raw mut (*frame.instance).usr, value) },
					_ => {
						let index = argument_index(frame, name).ok_or_else(|| format!("frame has no argument named {}", name))?;
						unsafe { put((*frame.instance).args().add(index), value) };
					}
				}
				Ok(())
			}

			Variables::Globals { .. } => unsafe { runtime_tables::set_global_value(hot_reload::listed_global_slot(name)?, value.clone()) },
			Variables::Builtins => Err("BYOND built-in constants cannot be modified".to_owned()),
			Variables::ObjectVars { object, .. } => object.set(crate::byond().string_ref(name).map_err(runtime)?, value).map_err(runtime),

			Variables::ListContents { list, .. } => {
				if image_listed_by_name(list).is_some() {
					return Err(IMAGE_VARS_BY_POSITION.to_owned());
				}
				let list = List::from_value(list).map_err(runtime)?;
				let number = entry_number(name)
					.filter(|&n| n <= list.len())
					.ok_or_else(|| format!("the list has no entry {}", name))?;
				if list.is_alist() {
					let (key, _) = list
						.alist_pairs()
						.map_err(runtime)?
						.into_iter()
						.nth(number as usize - 1)
						.ok_or("the list has changed")?;
					return crate::set_entry(&list, &key, value).map_err(runtime);
				}
				let key = crate::entry(&list, number).map_err(runtime)?;
				if associated(&list, &key).is_some() {
					crate::set_entry(&list, &key, value).map_err(runtime)
				} else {
					crate::set_entry(&list, number, value).map_err(runtime)
				}
			}

			Variables::ListPair { key, of, .. } => match name {
				"value" => crate::set_entry(&List::from_value(of).map_err(runtime)?, key, value).map_err(runtime),
				_ => Err("list keys cannot be edited. Remove the entry and add a new one".to_owned())
			},

			Variables::Pointee { .. } => Err("assign to the target variable to change the pointed-to value".to_owned())
		}
	}
}

fn unreadable_variable(name: String, unreadable: &Error) -> Variable {
	Variable {
		name,
		value: unreadable.to_string(),
		variables: None,
		kind: None,
		expr: None,
		entries: None
	}
}

#[cfg(test)]
mod tests {
	use auxtools_protocol::{LocalBlock, LocalDeclaration, LocalStatement, ProcLocalScopes};
	use dmasm::{reload::ProcKey, Instruction, Node, Variable};

	use super::resolve_visible_locals;
	use crate::{code_index::Code, local_scopes};

	struct Env(Vec<String>);

	impl dmasm::disassembler::DisassembleEnv for Env {
		fn get_string_data(&mut self, index: u32) -> Option<Vec<u8>> {
			self.0.get(index as usize).map(|s| s.as_bytes().to_vec())
		}

		fn get_variable_name(&mut self, index: u32) -> Option<Vec<u8>> {
			Some(format!("v{}", index).into_bytes())
		}

		fn get_proc_name(&mut self, index: u32) -> Option<String> {
			Some(format!("/proc/p{}", index))
		}

		fn value_to_string_data(&mut self, _tag: u32, _data: u32) -> Option<Vec<u8>> {
			None
		}
	}

	struct AsmEnv(Vec<String>);

	impl dmasm::assembler::AssembleEnv for AsmEnv {
		fn get_string_index(&mut self, data: &[u8]) -> Option<u32> {
			let text = String::from_utf8_lossy(data).into_owned();
			let at = self.0.iter().position(|had| *had == text).unwrap_or_else(|| {
				self.0.push(text);
				self.0.len() - 1
			});
			Some(at as u32)
		}

		fn get_variable_name_index(&mut self, _: &[u8]) -> Option<u32> {
			Some(0)
		}

		fn get_proc_index(&mut self, _: &str) -> Option<u32> {
			Some(0)
		}

		fn get_type(&mut self, _: &str) -> Option<(u8, u32)> {
			Some((0x20, 0))
		}

		fn get_global_index(&mut self, _: &[u8], _: Option<&dmasm::StaticScope>) -> Option<u32> {
			Some(0)
		}

		fn get_resource_index(&mut self, _: &str) -> Option<u32> {
			Some(0)
		}

		fn get_instance(&mut self, _: &str, _: &[u32]) -> Option<u32> {
			Some(0)
		}
	}

	fn ins(instruction: Instruction) -> Node {
		Node::Instruction(instruction, ())
	}

	#[test]
	fn resolve_visible_locals_uses_validated_binding_and_falls_back_when_absent() {
		let nodes = vec![
			ins(Instruction::DbgFile(dmasm::DMString(b"code.dm".to_vec()))),
			ins(Instruction::DbgLine(10)),
			ins(Instruction::PushInt(1)),
			ins(Instruction::SetVar(Variable::Local(0))),
			ins(Instruction::DbgLine(11)),
			ins(Instruction::PushInt(0)),
			ins(Instruction::Pop),
			ins(Instruction::DbgLine(13)),
			ins(Instruction::DbgLine(14)),
			ins(Instruction::PushInt(0)),
			ins(Instruction::Pop),
			ins(Instruction::DbgLine(15)),
			ins(Instruction::PushInt(0)),
			ins(Instruction::Pop),
			ins(Instruction::End),
		];
		let mut asm = AsmEnv(vec![]);
		let bytecode = dmasm::assembler::assemble(&nodes, &mut asm).unwrap();
		let code = Code::read(&bytecode, &mut Env(asm.0));
		let scopes = ProcLocalScopes {
			proc: ProcKey {
				path: "/f".to_owned(),
				override_id: 0
			},
			files: vec!["code.dm".to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 1,
					statement: 0,
					line: 10
				},
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 2,
					statement: 2,
					line: 13
				},
				LocalDeclaration {
					name: "unique".to_owned(),
					block: 0,
					statement: 0,
					line: 10
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 5
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 0,
					end_statement: 2
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 2,
					end_statement: 4
				},
			],
			statements: vec![
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 11,
					last_line: 11
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 13,
					last_line: 13
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 14,
					last_line: 14
				},
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 15,
					last_line: 15
				},
			]
		};
		let names = vec!["twin".to_owned(), "twin".to_owned(), "unique".to_owned()];
		let bound = local_scopes::bind(&scopes, &names, &code).unwrap();

		let at_11 = code.offset_of(11, None).unwrap();
		let at_14 = code.offset_of(14, None).unwrap();
		let at_15 = code.offset_of(15, None).unwrap();

		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), at_11, false), [
			Some("twin".to_owned()),
			None,
			Some("unique".to_owned())
		]);
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), at_14, false), [
			None,
			Some("twin".to_owned()),
			Some("unique".to_owned())
		]);
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), at_15, false), [
			None,
			Some("twin".to_owned()),
			Some("unique".to_owned())
		]);
		assert_eq!(resolve_visible_locals(&names, &code, None, at_14, false), [
			Some("twin".to_owned()),
			None,
			Some("unique".to_owned())
		]);
	}

	#[test]
	fn hooked_line_mark_on_no_code_line_does_not_expose_following_declaration() {
		let nodes = vec![
			ins(Instruction::DbgFile(dmasm::DMString(b"code.dm".to_vec()))),
			ins(Instruction::DbgLine(9)),
			ins(Instruction::DbgLine(10)),
			ins(Instruction::PushInt(1)),
			ins(Instruction::SetVar(Variable::Local(1))),
			ins(Instruction::DbgLine(12)),
			ins(Instruction::DbgLine(13)),
			ins(Instruction::PushInt(2)),
			ins(Instruction::SetVar(Variable::Local(3))),
			ins(Instruction::End),
		];
		let mut asm = AsmEnv(vec![]);
		let bytecode = dmasm::assembler::assemble(&nodes, &mut asm).unwrap();
		let code = Code::read(&bytecode, &mut Env(asm.0));
		let scopes = ProcLocalScopes {
			proc: ProcKey {
				path: "/nocode".to_owned(),
				override_id: 0
			},
			files: vec!["code.dm".to_owned()],
			declarations: vec![
				LocalDeclaration {
					name: "unset".to_owned(),
					block: 0,
					statement: 0,
					line: 9
				},
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 1,
					statement: 1,
					line: 10
				},
				LocalDeclaration {
					name: "unset_mid".to_owned(),
					block: 2,
					statement: 2,
					line: 12
				},
				LocalDeclaration {
					name: "twin".to_owned(),
					block: 2,
					statement: 3,
					line: 13
				},
			],
			blocks: vec![
				LocalBlock {
					parent: None,
					first_statement: 0,
					end_statement: 4
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 1,
					end_statement: 2
				},
				LocalBlock {
					parent: Some(0),
					first_statement: 2,
					end_statement: 4
				},
			],
			statements: vec![
				LocalStatement {
					block: 0,
					file: Some(0),
					first_line: 9,
					last_line: 9
				},
				LocalStatement {
					block: 1,
					file: Some(0),
					first_line: 10,
					last_line: 10
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 12,
					last_line: 12
				},
				LocalStatement {
					block: 2,
					file: Some(0),
					first_line: 13,
					last_line: 13
				},
			]
		};
		let names = vec!["unset".to_owned(), "twin".to_owned(), "unset_mid".to_owned(), "twin".to_owned()];
		let bound = local_scopes::bind(&scopes, &names, &code).unwrap();

		let bp_before_first = code.offset_of(9, None).unwrap();
		assert_eq!(code.place(bp_before_first, true), Some((Some("code.dm"), 9)));
		assert_eq!(code.scope_offset(bp_before_first, true), Some(bp_before_first - 1));
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), bp_before_first, true), [
			Some("unset".to_owned()),
			None,
			Some("unset_mid".to_owned()),
			None
		]);
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), bp_before_first, false), [
			Some("unset".to_owned()),
			Some("twin".to_owned()),
			Some("unset_mid".to_owned()),
			None
		]);

		let bp_before_second = code.offset_of(12, None).unwrap();
		assert_eq!(code.place(bp_before_second, true), Some((Some("code.dm"), 12)));
		assert_eq!(code.scope_offset(bp_before_second, true), Some(bp_before_second - 1));
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), bp_before_second, true), [
			Some("unset".to_owned()),
			Some("twin".to_owned()),
			Some("unset_mid".to_owned()),
			None
		]);
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), bp_before_second, false), [
			Some("unset".to_owned()),
			None,
			Some("unset_mid".to_owned()),
			Some("twin".to_owned())
		]);

		let first_line_mark = 2u32;
		assert_eq!(code.place(first_line_mark, true), Some((Some("code.dm"), 10)));
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), first_line_mark, true), [
			Some("unset".to_owned()),
			Some("twin".to_owned()),
			Some("unset_mid".to_owned()),
			None
		]);
		assert_eq!(resolve_visible_locals(&names, &code, Some(&bound), first_line_mark, false), [
			Some("unset".to_owned()),
			None,
			Some("unset_mid".to_owned()),
			None
		]);
	}
}

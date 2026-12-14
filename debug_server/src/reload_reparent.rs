use super::*;

#[derive(Default)]
pub(super) struct PreparedReparents {
	parents: Vec<(u32, u32)>,
	tree: Option<runtime_tables::ParentPlan>,
	name_maps: Vec<(u32, Vec<(u32, Vec<u32>, u8)>)>,
	map_plans: Vec<runtime_tables::NameMapPlan>,
	relinks: Vec<(u32, u32)>,
	builtins: Vec<InheritedBuiltins>,
	names: Vec<StringRef>
}

struct InheritedBuiltins {
	type_id: u32,
	parent: u32,
	own: HashSet<u32>,
	own_names: HashSet<String>,
	name: TypeString,
	text: TypeString
}

static STAGED_PARENTS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

#[must_use]
pub(super) struct StagedParents(());

impl StagedParents {
	fn begin() -> Self {
		*STAGED_PARENTS.lock().unwrap() = Some(HashMap::new());
		Self(())
	}

	fn stage(&self, type_id: u32, parent: u32) {
		if let Some(staged) = STAGED_PARENTS.lock().unwrap().as_mut() {
			staged.insert(type_id, parent);
		}
	}
}

impl Drop for StagedParents {
	fn drop(&mut self) {
		*STAGED_PARENTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
	}
}

pub(super) fn parent_of(type_id: u32) -> Result<u32, String> {
	if let Some(&parent) = STAGED_PARENTS.lock().unwrap().as_ref().and_then(|staged| staged.get(&type_id)) {
		return Ok(parent);
	}
	unsafe { runtime_tables::type_field(type_id, type_fields::PARENT) }
}

fn string_id(text: &str, names: &mut Vec<StringRef>) -> Result<u32, String> {
	let name = crate::byond().string_ref(text).map_err(|_| format!("could not create string {}", text))?;
	let id = name.id().index();
	names.push(name);
	Ok(id)
}

pub(super) fn prepare(
	reparented: &[Reparented],
	type_vars: &mut TypeVars,
	staged: &mut StagedProcs,
	prepared: &mut Prepared,
	errors: &mut Vec<String>
) -> StagedParents {
	let staged_parents = StagedParents::begin();
	let mut tops = vec![];
	for r in reparented {
		match find_type(&r.type_path).and_then(|top| Ok((top, find_type(&r.parent)?))) {
			Ok((top, parent)) => tops.push((r, top, parent)),
			Err(e) => errors.push(format!("{}: parent type changed: {}", r.type_path, e))
		}
	}
	if tops.is_empty() {
		return staged_parents;
	}
	if let Err(e) = type_vars.subtree(tops[0].1) {
		errors.push(e);
		return staged_parents;
	}
	for &(_, top, parent) in &tops {
		type_vars.parents.as_mut().unwrap()[top as usize] = parent;
		staged_parents.stage(top, parent);
		prepared.reparent.parents.push((top, parent));
	}
	tops.sort_by_key(|&(_, top, _)| type_and_ancestors(top).len());
	let mut maps = HashMap::new();
	for (r, top, parent) in tops {
		if type_and_ancestors(parent).contains(&top) {
			errors.push(format!(
				"{}: parent type changed: the new parent {} is a subtype of this type",
				r.type_path, r.parent
			));
			continue;
		}
		if let Err(e) = prepare_one(r, top, parent, &mut maps, type_vars, staged, prepared) {
			errors.push(format!("{}: parent type changed: {}", r.type_path, e));
		}
	}
	if !errors.is_empty() {
		return staged_parents;
	}
	match unsafe { runtime_tables::plan_parents(&prepared.reparent.parents) } {
		Ok(plan) => prepared.reparent.tree = Some(plan),
		Err(e) => errors.push(format!("could not apply parent changes: {}", e))
	}
	for (type_id, map) in &prepared.reparent.name_maps {
		match unsafe { runtime_tables::plan_name_map(*type_id, map) } {
			Ok(plan) => prepared.reparent.map_plans.push(plan),
			Err(e) => errors.push(format!("{}: could not prepare proc-name map: {}", type_path(*type_id), e))
		}
	}
	staged_parents
}

fn map_of(maps: &HashMap<u32, Vec<(u32, Vec<u32>, u8)>>, type_id: u32) -> Result<Vec<(u32, Vec<u32>, u8)>, String> {
	match maps.get(&type_id) {
		Some(map) => Ok(map.clone()),
		None => unsafe { runtime_tables::name_map_entries(type_id) }
	}
}

fn prepare_one(
	r: &Reparented,
	top: u32,
	parent: u32,
	maps: &mut HashMap<u32, Vec<(u32, Vec<u32>, u8)>>,
	type_vars: &mut TypeVars,
	staged: &mut StagedProcs,
	prepared: &mut Prepared
) -> Result<(), String> {
	let subtree = type_vars.subtree(top)?;
	let mut by_path = HashMap::new();
	for t in &r.types {
		let id = find_type(&t.path)?;
		if !subtree.contains(&id) {
			return Err(format!("{} is outside the reparented subtree in the running world", t.path));
		}
		by_path.insert(id, t);
	}
	let depth = |t: u32| type_and_ancestors(t).len();
	let mut order = subtree.clone();
	order.sort_by_key(|&t| depth(t));

	let own_procs = |t: u32| -> Vec<u32> {
		unsafe { runtime_tables::misc_words(runtime_tables::type_field(t, type_fields::PROCS).unwrap_or(NONE)) }.unwrap_or_default()
	};
	let chain_procs = |t: u32| -> HashSet<u32> {
		let mut procs = HashSet::new();
		for a in type_and_ancestors(t) {
			procs.extend(own_procs(a));
			if a == top {
				break;
			}
		}
		procs
	};
	let parent_map = map_of(maps, parent)?;
	let parent_lookup: HashMap<u32, (Vec<u32>, u8)> = parent_map.iter().map(|(k, ids, nl)| (*k, (ids.clone(), *nl))).collect();

	for &t in &order {
		let Some(own) = by_path.get(&t) else {
			return Err(format!("{} is missing from the reparent request", type_path(t)));
		};
		let up = parent_of(t)?;

		let names = &mut prepared.reparent.names;
		let declares: HashSet<u32> = own.declares.iter().map(|n| string_id(n, names)).collect::<Result<_, _>>()?;
		let sets: HashSet<u32> = own
			.sets
			.iter()
			.chain(&own.declares)
			.map(|n| string_id(n, names))
			.collect::<Result<_, _>>()?;
		let builtins: HashSet<u32> = own.builtins.iter().map(|n| string_id(n, names)).collect::<Result<_, _>>()?;
		let own_builtins: HashSet<u32> = if inherit::builtin_in_table(t, "") {
			builtins.clone()
		} else {
			HashSet::new()
		};
		let parent_declared = type_vars.declared(up)?.clone();
		let parent_table = type_vars.table(up)?.clone();
		let current_declared = type_vars.declared(t)?.clone();
		let current_table = type_vars.table(t)?.clone();
		let mut declared: Vec<[u32; 2]> = parent_declared.chunks(2).map(|c| [c[0], c[1]]).collect();
		for c in current_declared.chunks(2) {
			if declares.contains(&type_vars.name_of(c[0])) {
				declared.push([c[0], c[1]]);
			}
		}
		declared.sort_by_key(|e| type_vars.name_of(e[0]));
		let var_of = |name: u32| declared.iter().find(|e| type_vars.name_of(e[0]) == name).map(|e| e[0]);
		let mut table: BTreeMap<u32, [u32; 4]> = parent_table.chunks(4).map(|c| (c[0], [c[0], c[1], c[2], c[3]])).collect();
		for c in current_table.chunks(4) {
			if sets.contains(&c[0]) {
				let var = var_of(c[0]).ok_or_else(|| format!("{}: variable name ID {} has no declaration", type_path(t), c[0]))?;
				table.insert(c[0], [c[0], var, c[2], c[3]]);
			} else if own_builtins.contains(&c[0]) {
				table.insert(c[0], [c[0], c[1], c[2], c[3]]);
			}
		}
		*type_vars.declared(t)? = declared.into_iter().flatten().collect();
		*type_vars.table(t)? = table.into_values().flatten().collect();

		let chain = chain_procs(t);
		let current = map_of(maps, t)?;
		let mut map: BTreeMap<u32, (Vec<u32>, u8)> = BTreeMap::new();
		for (key, ids, no_link) in &current {
			let kept: Vec<u32> = ids.iter().copied().filter(|id| chain.contains(id)).collect();
			if !kept.is_empty() {
				map.insert(*key, (kept, *no_link));
			}
		}
		for (key, (ids, no_link)) in &parent_lookup {
			let entry = map.entry(*key).or_insert_with(|| (vec![], *no_link));
			entry.0.extend(ids.iter().copied());
		}
		for (key, ..) in &current {
			staged
				.maps
				.insert((t, *key), map.get(key).map(|(ids, _)| ids.clone()).unwrap_or_default());
		}
		for (key, (ids, _)) in &map {
			staged.maps.insert((t, *key), ids.clone());
		}
		let entries: Vec<(u32, Vec<u32>, u8)> = map.into_iter().map(|(k, (ids, nl))| (k, ids, nl)).collect();
		maps.insert(t, entries.clone());
		prepared.reparent.name_maps.push((t, entries));

		for proc in own_procs(t) {
			let Some(entry) = staged.entry(proc) else { continue };
			let next = entry.0[ProcEntryWords::NEXT_OVERRIDE];
			if chain.contains(&next) {
				continue;
			}
			let name = entry.0[1];
			let target = parent_lookup
				.get(&name)
				.filter(|(_, no_link)| *no_link == 0)
				.and_then(|(ids, _)| ids.first().copied())
				.unwrap_or(NONE);
			if target != next {
				staged.next_override.insert(proc, target);
				prepared.reparent.relinks.push((proc, target));
			}
		}

		prepared.reparent.builtins.push(InheritedBuiltins {
			type_id: t,
			parent: up,
			own: builtins,
			own_names: own.builtins.iter().cloned().collect(),
			name: match &own.name {
				ConstValue::String(name) => made_string(name)?,
				_ => TypeString::Built(NONE)
			},
			text: match &own.text {
				ConstValue::String(text) => made_string(text)?,
				_ => TypeString::Built(NONE)
			}
		});
		prepared.appearances.insert(t);
	}
	Ok(())
}

pub(super) fn apply_tree(prepared: &mut PreparedReparents) {
	let Some(tree) = prepared.tree.take() else {
		return;
	};
	unsafe { tree.write() };
	for plan in prepared.map_plans.drain(..) {
		unsafe { plan.write() };
	}
	for &(proc, next) in &prepared.relinks {
		unsafe { runtime_tables::set_proc_entry_word(raw_types::procs::ProcId::new(proc), ProcEntryWords::NEXT_OVERRIDE, next) };
	}
}

pub(super) fn apply_builtins(prepared: &PreparedReparents, warnings: &mut Vec<String>, failures: &mut Vec<String>) {
	for inherited in &prepared.builtins {
		match inherit_builtins(inherited) {
			Ok(None) => {}
			Ok(Some(BoundsWarning::Unsupported(bounds))) => warnings.push(format!(
				"{}: unsupported bounds \"{}\". Expected \"x1,y1 to x2,y2\", \"W,H\", or a number. The type record's cached bounds keep the \
				 parent's values until a rebuild",
				type_path(inherited.type_id),
				bounds
			)),
			Ok(Some(BoundsWarning::MissingIconSize)) => warnings.push(format!(
				"{}: could not read world.icon_size for bounds fallback. The type record's cached bounds keep the parent's values until a rebuild",
				type_path(inherited.type_id)
			)),
			Err(e) => failures.push(format!(
				"{}: could not inherit built-in variables from the new parent: {}",
				type_path(inherited.type_id),
				e
			))
		}
	}
}

pub(super) fn inherit_all_builtins(type_id: u32, parent: u32) -> Result<(), String> {
	inherit_builtins(&InheritedBuiltins {
		type_id,
		parent,
		own: HashSet::new(),
		own_names: HashSet::new(),
		name: type_string(parent, TextPlace::Field(type_fields::NAME))?,
		text: type_string(parent, TextPlace::Field(type_fields::TEXT))?
	})
	.map(|_| ())
}

const RECORD_BUILTINS: &[&str] = &[
	"desc",
	"icon",
	"icon_state",
	"suffix",
	"maptext",
	"layer",
	"dir",
	"maptext_x",
	"maptext_y",
	"maptext_width",
	"maptext_height",
	"opacity",
	"density",
	"mouse_drop_zone",
	"gender",
	"mouse_opacity",
	"animate_movement",
	"appearance_flags",
	"key",
	"sight",
	"see_in_dark",
	"see_invisible"
];

enum BoundsWarning {
	Unsupported(String),
	MissingIconSize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IconSize {
	width: i16,
	height: i16
}

impl IconSize {
	fn from_number(size: f32) -> Option<Self> {
		if !size.is_finite() || size < 1.0 || size > i16::MAX as f32 {
			return None;
		}
		let size = size as i16;
		Some(Self { width: size, height: size })
	}

	fn parse(text: &str) -> Option<Self> {
		let (width, height) = text.trim().split_once(['x', 'X'])?;
		let width = width.trim().parse::<i16>().ok().filter(|&n| n > 0)?;
		let height = height.trim().parse::<i16>().ok().filter(|&n| n > 0)?;
		Some(Self { width, height })
	}

	const fn default_bounds(self) -> [i16; 4] {
		[0, 0, self.width, self.height]
	}
}

fn world_icon_size() -> Option<IconSize> {
	let value = crate::byond().world().get("icon_size").ok()?;
	if let Ok(size) = value.as_number() {
		IconSize::from_number(size)
	} else if let Ok(text) = value.to_string_lossy() {
		IconSize::parse(&text)
	} else {
		None
	}
}

fn inherit_builtins(b: &InheritedBuiltins) -> Result<Option<BoundsWarning>, String> {
	use runtime_tables::{set_type_field, type_field};
	let (t, p) = (b.type_id, b.parent);
	for var in RECORD_BUILTINS.iter().filter(|var| !b.own_names.contains(**var)) {
		inherit::copy_builtin(t, p, var)?;
	}
	if !b.own_names.contains("transform") {
		unsafe { runtime_tables::copy_type_matrix(t, p, type_fields::TRANSFORM) }?;
	}
	if !b.own_names.contains("color") {
		unsafe { runtime_tables::copy_type_matrix(t, p, type_fields::COLOR_MATRIX) }?;
	}
	set_type_string(t, TextPlace::Field(type_fields::NAME), b.name.clone())?;
	set_type_string(t, TextPlace::Field(type_fields::TEXT), b.text.clone())?;

	let parent_list =
		inherit::listed_entries(&unsafe { runtime_tables::misc_words(type_field(p, type_fields::BUILTIN_VALUES)?) }.unwrap_or_default());
	let own_values = unsafe { runtime_tables::misc_words(type_field(t, type_fields::BUILTIN_VALUES)?) }.unwrap_or_default();
	let mut words = vec![];
	for entry in parent_list.iter().filter(|e| !b.own.contains(&e[0])) {
		words.extend_from_slice(entry);
	}
	for entry in inherit::listed_entries(&own_values).iter().filter(|e| b.own.contains(&e[0])) {
		words.extend_from_slice(entry);
	}
	let list = if words.is_empty() {
		NONE
	} else {
		unsafe { runtime_tables::intern_misc(&words) }?
	};
	unsafe { set_type_field(t, type_fields::BUILTIN_VALUES, list) }?;
	let inherited: BTreeSet<u32> = listed_held_by(t)
		.into_iter()
		.chain(listed_held_by(p))
		.filter(|name| !b.own.contains(name))
		.collect();
	for name in inherited {
		inherit_listed(t, p, name);
	}

	let mut block = [0u32; 5];
	for (i, word) in block.iter_mut().enumerate() {
		*word = unsafe { type_field(p, 0x40 + i * 4) }?;
	}
	let warning = bounds_block(&mut block, &own_values, &b.own);
	for (i, word) in block.iter().enumerate() {
		unsafe { set_type_field(t, 0x40 + i * 4, *word) }?;
	}
	Ok(warning)
}

fn write_bounds(block: &mut [u32; 5], [x, y, width, height]: [i16; 4]) {
	block[0] = u32::from(x as u16) | (u32::from(y as u16) << 16);
	block[1] = u32::from(width as u16) | (u32::from(height as u16) << 16);
}

fn bounds_block(block: &mut [u32; 5], values: &[u32], own: &HashSet<u32>) -> Option<BoundsWarning> {
	let id = |name: &str| crate::byond().string_ref(name).ok().map(|name| name.id().index());
	let bounds = id("bounds");
	let steps = ["step_x", "step_y", "step_size"].map(id);
	let bound = ["bound_x", "bound_y", "bound_width", "bound_height"].map(id);
	let half = |word: &mut u32, high: bool, value: u32| {
		let shift = if high { 16 } else { 0 };
		*word = (*word & !(0xFFFF << shift)) | ((value & 0xFFFF) << shift);
	};
	let mut cached_icon_size: Option<Option<IconSize>> = None;
	let mut icon_size = || *cached_icon_size.get_or_insert_with(world_icon_size);
	let mut warning = None;
	let mut at = 0;
	while at + 2 < values.len() {
		let (name, tag) = (values[at], values[at + 1]);
		let len = if tag & 0xFF == 0x2A { 4 } else { 3 };
		if own.contains(&name) {
			if tag & 0xFF == 0x2A && at + 3 < values.len() {
				let number = f32::from_bits((values[at + 2] << 16) | (values[at + 3] & 0xFFFF));
				if Some(name) == bounds {
					write_bounds(block, numeric_bounds(number));
				} else if let Some(step) = steps.iter().position(|id| *id == Some(name)) {
					block[2 + step] = number.to_bits();
				} else if let Some(n) = bound.iter().position(|id| *id == Some(name)) {
					let value = if n < 2 { number as i32 as u32 } else { number as u32 };
					half(&mut block[n / 2], n % 2 == 1, value);
				}
			} else if Some(name) == bounds {
				if tag & 0xFF == 0x06 {
					let id = ((tag & 0xFF00) << 8) | values[at + 2];
					let text = String::from(unsafe { StringRef::from_id(raw_types::strings::StringId::new(id)) });
					match parse_bounds(&text) {
						ParsedBounds::Box(rect) => write_bounds(block, rect),
						ParsedBounds::Invalid => match icon_size() {
							Some(size) => write_bounds(block, size.default_bounds()),
							None => warning = Some(BoundsWarning::MissingIconSize)
						},
						ParsedBounds::Unsupported => warning = Some(BoundsWarning::Unsupported(text))
					}
				} else {
					match icon_size() {
						Some(size) => write_bounds(block, size.default_bounds()),
						None => warning = Some(BoundsWarning::MissingIconSize)
					}
				}
			}
		}
		at += len;
	}
	warning
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParsedBounds {
	Box([i16; 4]),
	Invalid,
	Unsupported
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoordError {
	Invalid,
	Unsupported
}

fn numeric_bounds(number: f32) -> [i16; 4] {
	let size = if number.is_nan() || number <= 1.0 {
		1
	} else if number >= i16::MAX as f32 {
		i16::MAX
	} else {
		number as i16
	};
	[0, 0, size, size]
}

fn skip_ws(s: &str) -> &str {
	s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c'])
}

fn is_screen_keyword_prefix(s: &str) -> bool {
	const KEYWORDS: &[&str] = &[
		"NORTH",
		"SOUTH",
		"EAST",
		"WEST",
		"NORTHEAST",
		"NORTHWEST",
		"SOUTHEAST",
		"SOUTHWEST",
		"CENTER",
		"TOP",
		"BOTTOM",
		"LEFT",
		"RIGHT",
		"TOPRIGHT",
		"TOPLEFT",
		"BOTTOMRIGHT",
		"BOTTOMLEFT",
		"MIDDLE",
		"SCREEN_NORTH",
		"SCREEN_SOUTH",
		"SCREEN_EAST",
		"SCREEN_WEST",
		"SCREEN_NORTHEAST",
		"SCREEN_NORTHWEST",
		"SCREEN_SOUTHEAST",
		"SCREEN_SOUTHWEST",
		"SCREEN_EX"
	];
	let end = s
		.find([' ', '\t', '\n', '\r', '\x0b', '\x0c', ',', ')', '+', '-', ':'])
		.unwrap_or(s.len());
	let token = &s[..end];
	!token.is_empty()
		&& KEYWORDS
			.iter()
			.any(|keyword| token.len() <= keyword.len() && keyword[..token.len()].eq_ignore_ascii_case(token))
}

fn consume_base_zero_int(s: &str) -> Option<&str> {
	let bytes = s.as_bytes();
	let mut j = 0;
	if matches!(bytes.get(j), Some(b'+' | b'-')) {
		j += 1;
	}
	match bytes.get(j) {
		Some(b'0') => {
			if matches!(bytes.get(j + 1), Some(b'x' | b'X')) {
				j += 2;
				let start = j;
				while matches!(bytes.get(j), Some(b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F')) {
					j += 1;
				}
				if j == start {
					return None;
				}
			} else {
				j += 1;
				while matches!(bytes.get(j), Some(b'0'..=b'7')) {
					j += 1;
				}
			}
		}
		Some(b'1'..=b'9') => {
			j += 1;
			while matches!(bytes.get(j), Some(b'0'..=b'9')) {
				j += 1;
			}
		}
		_ => return None
	}
	Some(&s[j..])
}

fn coord_to_i16(n: f32) -> i16 {
	if !n.is_finite() || n >= 2147483648.0 || n < -2147483648.0 {
		0
	} else {
		(n as i32) as i16
	}
}

fn parse_coord(s: &str) -> Result<(i16, &str), CoordError> {
	let s = skip_ws(s);
	if s.starts_with(':') || is_screen_keyword_prefix(s) {
		return Err(CoordError::Unsupported);
	}
	let bytes = s.as_bytes();
	let mut i = 0;
	if matches!(bytes.get(i), Some(b'+' | b'-')) {
		i += 1;
	}
	if bytes.get(i) == Some(&b'0') && matches!(bytes.get(i + 1), Some(b'x' | b'X')) {
		return Err(CoordError::Unsupported);
	}
	let digit_start = i;
	while matches!(bytes.get(i), Some(b'0'..=b'9')) {
		i += 1;
	}
	let mut has_digits = i > digit_start;
	if bytes.get(i) == Some(&b'.') {
		i += 1;
		let frac_start = i;
		while matches!(bytes.get(i), Some(b'0'..=b'9')) {
			i += 1;
		}
		has_digits |= i > frac_start;
	}
	if !has_digits {
		return Err(CoordError::Invalid);
	}
	if matches!(bytes.get(i), Some(b'e' | b'E')) {
		let mut exp = i + 1;
		if matches!(bytes.get(exp), Some(b'+' | b'-')) {
			exp += 1;
		}
		let exp_start = exp;
		while matches!(bytes.get(exp), Some(b'0'..=b'9')) {
			exp += 1;
		}
		if exp > exp_start {
			i = exp;
		}
	}
	let value = s[..i].parse::<f64>().map_err(|_| CoordError::Invalid)? as f32;
	let mut rest = skip_ws(&s[i..]);
	if rest.starts_with('%') {
		return Err(CoordError::Unsupported);
	}
	while let Some(after_colon) = rest.strip_prefix(':') {
		let after_colon = skip_ws(after_colon);
		let after_int = consume_base_zero_int(after_colon).ok_or(CoordError::Invalid)?;
		rest = skip_ws(after_int);
	}
	if rest.starts_with('+') || rest.starts_with('-') {
		return Err(CoordError::Unsupported);
	}
	Ok((coord_to_i16(value), rest))
}

fn strip_to_sep(s: &str) -> Option<&str> {
	let bytes = s.as_bytes();
	if bytes.len() >= 3 && bytes[0].eq_ignore_ascii_case(&b't') && bytes[1].eq_ignore_ascii_case(&b'o') && bytes[2] == b' ' {
		Some(&s[3..])
	} else {
		None
	}
}

const UNSET_COORD: i16 = -1053;

fn parse_point(s: &str) -> Result<((i16, i16), &str), CoordError> {
	let mut rest = skip_ws(s);
	let paren = if let Some(after) = rest.strip_prefix('(') {
		rest = after;
		true
	} else {
		false
	};
	if skip_ws(rest).starts_with(',') {
		return Err(CoordError::Unsupported);
	}
	let (first, after_x) = parse_coord(rest)?;
	let Some(after_comma) = skip_ws(after_x).strip_prefix(',') else {
		return Err(CoordError::Invalid);
	};
	let after_comma_ws = skip_ws(after_comma);
	if after_comma_ws.is_empty() || after_comma_ws.starts_with(')') || strip_to_sep(after_comma_ws).is_some() {
		return Err(CoordError::Unsupported);
	}
	let (second, after_y) = parse_coord(after_comma)?;
	let mut rest = skip_ws(after_y);
	if paren {
		rest = rest.strip_prefix(')').ok_or(CoordError::Invalid)?;
	}
	let point = if first == UNSET_COORD { (second, UNSET_COORD) } else { (first, second) };
	Ok((point, rest))
}

const fn bounds_rect((x1, y1): (i16, i16), (x2, y2): (i16, i16)) -> [i16; 4] {
	let (x1, x2) = if x2 < x1 { (x2, x1) } else { (x1, x2) };
	let (y1, y2) = if y2 < y1 { (y2, y1) } else { (y1, y2) };
	let bx = x1.wrapping_sub(1);
	let by = y1.wrapping_sub(1);
	let bw = match x2.wrapping_sub(bx) {
		0 => 1,
		w => w
	};
	let bh = match y2.wrapping_sub(by) {
		0 => 1,
		h => h
	};
	[bx, by, bw, bh]
}

fn parse_bounds(text: &str) -> ParsedBounds {
	let rest = skip_ws(text);
	if rest.is_empty() {
		return ParsedBounds::Invalid;
	}
	let (p1, rest) = match parse_point(rest) {
		Ok(v) => v,
		Err(CoordError::Invalid) => return ParsedBounds::Invalid,
		Err(CoordError::Unsupported) => return ParsedBounds::Unsupported
	};
	let rest = skip_ws(rest);
	if rest.is_empty() {
		return ParsedBounds::Box(bounds_rect((1, 1), p1));
	}
	if let Some(after_to) = strip_to_sep(rest) {
		let (p2, tail) = match parse_point(after_to) {
			Ok(v) => v,
			Err(CoordError::Invalid) => return ParsedBounds::Invalid,
			Err(CoordError::Unsupported) => return ParsedBounds::Unsupported
		};
		if skip_ws(tail).is_empty() {
			ParsedBounds::Box(bounds_rect(p1, p2))
		} else {
			ParsedBounds::Invalid
		}
	} else {
		ParsedBounds::Invalid
	}
}

#[cfg(test)]
mod tests {
	use super::{numeric_bounds, parent_of, parse_bounds, IconSize, ParsedBounds, StagedParents, STAGED_PARENTS};

	#[test]
	fn icon_size_parses_square_numbers_and_rectangular_text() {
		assert_eq!(IconSize::from_number(32.0), Some(IconSize { width: 32, height: 32 }));
		assert_eq!(IconSize::from_number(16.0), Some(IconSize { width: 16, height: 16 }));
		assert_eq!(IconSize::from_number(0.0), None);
		assert_eq!(IconSize::from_number(-16.0), None);
		assert_eq!(IconSize::from_number(f32::NAN), None);
		assert_eq!(IconSize::from_number(40000.0), None);
		assert_eq!(IconSize::parse("32x48"), Some(IconSize { width: 32, height: 48 }));
		assert_eq!(IconSize::parse("48X16"), Some(IconSize { width: 48, height: 16 }));
		assert_eq!(IconSize::parse(" 48 x 16 "), Some(IconSize { width: 48, height: 16 }));
		assert_eq!(IconSize::parse("0x16"), None);
		assert_eq!(IconSize::parse("32"), None);
		assert_eq!(IconSize { width: 48, height: 16 }.default_bounds(), [0, 0, 48, 16]);
	}

	#[test]
	fn numeric_bounds_match_byond() {
		assert_eq!(numeric_bounds(24.0), [0, 0, 24, 24]);
		assert_eq!(numeric_bounds(12.9), [0, 0, 12, 12]);
		assert_eq!(numeric_bounds(1.0), [0, 0, 1, 1]);
		assert_eq!(numeric_bounds(0.9), [0, 0, 1, 1]);
		assert_eq!(numeric_bounds(0.0), [0, 0, 1, 1]);
		assert_eq!(numeric_bounds(-5.0), [0, 0, 1, 1]);
		assert_eq!(numeric_bounds(32767.0), [0, 0, 32767, 32767]);
		assert_eq!(numeric_bounds(32768.0), [0, 0, 32767, 32767]);
		assert_eq!(numeric_bounds(100000.0), [0, 0, 32767, 32767]);
		assert_eq!(numeric_bounds(f32::NAN), [0, 0, 1, 1]);
	}

	#[test]
	fn bounds_strings_match_byond() {
		let cases = [
			("1,1 to 32,32", ParsedBounds::Box([0, 0, 32, 32])),
			("5,9 to 20,24", ParsedBounds::Box([4, 8, 16, 16])),
			("32,32", ParsedBounds::Box([0, 0, 32, 32])),
			("64,48", ParsedBounds::Box([0, 0, 64, 48])),
			("1,1", ParsedBounds::Box([0, 0, 1, 1])),
			("0,0", ParsedBounds::Box([-1, -1, 2, 2])),
			("-5,-9", ParsedBounds::Box([-6, -10, 7, 11])),
			("0,5", ParsedBounds::Box([-1, 0, 2, 5])),
			("5,0", ParsedBounds::Box([0, -1, 5, 2])),
			("20,24 to 5,9", ParsedBounds::Box([4, 8, 16, 16])),
			("20,9 to 5,24", ParsedBounds::Box([4, 8, 16, 16])),
			("5,24 to 20,9", ParsedBounds::Box([4, 8, 16, 16])),
			("5,9 to 5,9", ParsedBounds::Box([4, 8, 1, 1])),
			("-5,-9 to 20,24", ParsedBounds::Box([-6, -10, 26, 34])),
			("0,0 to 32,32", ParsedBounds::Box([-1, -1, 33, 33])),
			("1:1,1:1 to 2:32,2:32", ParsedBounds::Box([0, 0, 2, 2])),
			("2:5,3:9 to 4:20,5:24", ParsedBounds::Box([1, 2, 3, 3])),
			("1:5,9 to 2:4,24", ParsedBounds::Box([0, 8, 2, 16])),
			("5,1:9 to 20,2:8", ParsedBounds::Box([4, 0, 16, 2])),
			("1:5,2:6", ParsedBounds::Box([0, 0, 1, 2])),
			("1 : -5 , 2 : +6 to 10 : 7 , 20 : 8", ParsedBounds::Box([0, 1, 10, 19])),
			("1:5:6,2:7:8", ParsedBounds::Box([0, 0, 1, 2])),
			("5:0,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:00,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:07,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:010,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:0x10,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:0X1f,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:-0x10,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:+0x10,9", ParsedBounds::Box([0, 0, 5, 9])),
			("5:0x10:07,9", ParsedBounds::Box([0, 0, 5, 9])),
			("-1053,9", ParsedBounds::Box([0, -1054, 9, 1055])),
			("64483,9", ParsedBounds::Box([0, -1054, 9, 1055])),
			("-1053,9 to 20,24", ParsedBounds::Box([8, -1054, 12, 1078])),
			("5,-1053", ParsedBounds::Box([0, -1054, 5, 1055])),
			("5,9 to -1053,24", ParsedBounds::Box([4, -1054, 20, 1063])),
			("5,9 to 20,-1053", ParsedBounds::Box([4, -1054, 16, 1063])),
			("-1053,-1053", ParsedBounds::Box([-1054, -1054, 1055, 1055])),
			("-1053,-1053 to 20,24", ParsedBounds::Box([-1054, -1054, 1074, 1078])),
			("-1053,9 to -1053,24", ParsedBounds::Box([8, -1054, 16, 1])),
			("(64,48)", ParsedBounds::Box([0, 0, 64, 48])),
			("(5,9) to (20,24)", ParsedBounds::Box([4, 8, 16, 16])),
			("(5,9) to 20,24", ParsedBounds::Box([4, 8, 16, 16])),
			("5,9 to (20,24)", ParsedBounds::Box([4, 8, 16, 16])),
			("(1,1)to (2,2)", ParsedBounds::Box([0, 0, 2, 2])),
			("5,9 TO 20,24", ParsedBounds::Box([4, 8, 16, 16])),
			("5,9 To 20,24", ParsedBounds::Box([4, 8, 16, 16])),
			("5,9to 20,24", ParsedBounds::Box([4, 8, 16, 16])),
			(" 5 , 9  to  20 , 24 ", ParsedBounds::Box([4, 8, 16, 16])),
			("\t5,9\tto 20,24\n", ParsedBounds::Box([4, 8, 16, 16])),
			("+5,+9 to +20,+24", ParsedBounds::Box([4, 8, 16, 16])),
			("5.9,9.9 to 20.9,24.9", ParsedBounds::Box([4, 8, 16, 16])),
			("-1.9,-2.9 to 10.9,20.9", ParsedBounds::Box([-2, -3, 12, 23])),
			("1e2,2e1", ParsedBounds::Box([0, 0, 100, 20])),
			("1e20,1e20", ParsedBounds::Box([-1, -1, 2, 2])),
			("32767,32767", ParsedBounds::Box([0, 0, 32767, 32767])),
			("-32768,-32768", ParsedBounds::Box([32767, 32767, -32766, -32766])),
			("32767,32767 to 32768,32768", ParsedBounds::Box([32767, 32767, 1, 1])),
			("-32768,-32768 to 32767,32767", ParsedBounds::Box([32767, 32767, 1, 1])),
			("-32767,-32767 to 32767,32767", ParsedBounds::Box([-32768, -32768, -1, -1])),
			("65535,65535", ParsedBounds::Box([-2, -2, 3, 3])),
			("100000,100000", ParsedBounds::Box([-31073, -31073, 31074, 31074])),
			("1,1 to 40000,40000", ParsedBounds::Box([-25537, -25537, 25538, 25538])),
			("64x48", ParsedBounds::Invalid),
			("64X48", ParsedBounds::Invalid),
			("", ParsedBounds::Invalid),
			("abc", ParsedBounds::Invalid),
			("32", ParsedBounds::Invalid),
			("5,9to20,24", ParsedBounds::Invalid),
			("5,9 to20,24", ParsedBounds::Invalid),
			("5,9 to\n20,24", ParsedBounds::Invalid),
			("5,9 to 20", ParsedBounds::Invalid),
			("5,9 to 20,24;", ParsedBounds::Invalid),
			("5,9 to 20,24 to 30,30", ParsedBounds::Invalid),
			("1,1,32,32", ParsedBounds::Invalid),
			("(5,9", ParsedBounds::Invalid),
			("5,9)", ParsedBounds::Invalid),
			("(5,9 to 20,24)", ParsedBounds::Invalid),
			("1:abc,2:def", ParsedBounds::Invalid),
			("1:,2:", ParsedBounds::Invalid),
			("1:2.5,3:-4.5", ParsedBounds::Invalid),
			("1.5:2.5,3.5:4.5 to 10.5:20.5,30.5:40.5", ParsedBounds::Invalid),
			("5:08,9", ParsedBounds::Invalid),
			("5:09,9", ParsedBounds::Invalid),
			("5:-08,9", ParsedBounds::Invalid),
			("5:0x,9", ParsedBounds::Invalid),
			("5:0xg,9", ParsedBounds::Invalid),
			("5:0x10.5,9", ParsedBounds::Invalid),
			("NE,SW", ParsedBounds::Invalid),
			("X,Y", ParsedBounds::Invalid),
			("NA,WB", ParsedBounds::Invalid),
			("NORTH,WEST", ParsedBounds::Unsupported),
			("N,W", ParsedBounds::Unsupported),
			("S,E", ParsedBounds::Unsupported),
			("C,S", ParsedBounds::Unsupported),
			("C", ParsedBounds::Unsupported),
			("T,B", ParsedBounds::Unsupported),
			("L,R", ParsedBounds::Unsupported),
			("M,S", ParsedBounds::Unsupported),
			("NO,WE", ParsedBounds::Unsupported),
			("NOR,WES", ParsedBounds::Unsupported),
			("SCREEN_N,W", ParsedBounds::Unsupported),
			("N,5", ParsedBounds::Unsupported),
			("5,N", ParsedBounds::Unsupported),
			("50%,50%", ParsedBounds::Unsupported),
			("1+5,1+9 to 2+20,2+24", ParsedBounds::Unsupported),
			("1-5,1-9", ParsedBounds::Unsupported),
			("1:10+5,2:20+6", ParsedBounds::Unsupported),
			("0x10,0x20", ParsedBounds::Unsupported),
			("5,", ParsedBounds::Unsupported),
			(",9", ParsedBounds::Unsupported),
			(":5,:6", ParsedBounds::Unsupported)
		];
		for (input, expected) in cases {
			assert_eq!(parse_bounds(input), expected, "bounds {:?}", input);
		}
	}

	#[test]
	fn staged_parents_end_with_their_guard_even_on_panic() {
		let staged = StagedParents::begin();
		staged.stage(7, 3);
		assert_eq!(parent_of(7), Ok(3));
		drop(staged);
		assert!(STAGED_PARENTS.lock().unwrap().is_none());

		let unwound = std::panic::catch_unwind(|| {
			let staged = StagedParents::begin();
			staged.stage(7, 3);
			panic!("staging failed");
		});
		assert!(unwound.is_err());
		assert!(STAGED_PARENTS.lock().unwrap().is_none());
	}
}

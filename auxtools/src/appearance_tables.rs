use std::{
	collections::{BTreeMap, HashMap, HashSet, VecDeque},
	sync::OnceLock
};

use byond_scan::Module;

use crate::registry::{self, builds, Platform};

const LEFT: usize = 0x0;
const RIGHT: usize = 0x4;
const PARENT: usize = 0x8;
const LARGER: usize = 0xC;
const SMALLER: usize = 0x10;
const ID: usize = 0x14;
const COLOR: usize = 0x18;
const ICON: usize = 0x30;
const OVERLAYS: usize = 0x38;
const UNDERLAYS: usize = 0x3C;
const UNUSED_ID: usize = 0xFFFF;
const RED: u16 = 0;
const BLACK: u16 = 1;
const FREE: u16 = 0xFFFF;
const MAX_TREE_DEPTH: usize = 128;

const TREE: usize = 0x14;
const TABLE: usize = 0x40;
const CAPACITY: usize = 0x44;

const POINTERS_515: usize = 0x70;
const POINTERS_516: usize = 0x74;
const EXTRA_515: [usize; 3] = [0x88, 0x8C, 0x90];
const EXTRA_516: [usize; 3] = [0x8C, 0x90, 0x94];
const REFCOUNT_515_LINUX: usize = 0xE4;
const REFCOUNT_516_LINUX: usize = 0xE8;
const REFCOUNT_515_WINDOWS: usize = 0xE8;
const REFCOUNT_516_WINDOWS: usize = 0xEC;
const NODE_STEP_X: usize = 0x54;
const NODE_STEP_Y: usize = 0x58;
const OBJ_APPEARANCE: usize = 0x64;
const OBJ_SECONDARY_APPEARANCES: [usize; 2] = [0x68, 0x6C];
const MOB_APPEARANCE: usize = 0x64;
const MOB_SECONDARY_APPEARANCES: [usize; 2] = [0x68, 0x6C];
const AREA_APPEARANCE: usize = 0x04;
const IMAGE_APPEARANCE: usize = 0x00;
const TURF_RECORD_APPEARANCE: usize = 0x04;
const TURF_RECORD_MISC: usize = 0x0C;
const TURF_RECORD_PINNED: usize = 0x10;
const TAG_TURF: u32 = 0x01;
const TAG_OBJ: u32 = 0x02;
const TAG_MOB: u32 = 0x03;
const TAG_AREA: u32 = 0x04;
const TAG_IMAGE: u32 = 0x0D;
const RESOURCE_TAG: u8 = 0x0C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerField {
	pub tag: usize,
	pub data: usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppearanceLayout {
	pub left: usize,
	pub right: usize,
	pub parent: usize,
	pub larger: usize,
	pub smaller: usize,
	pub id: usize,
	pub color: usize,
	pub icon: usize,
	pub overlays: usize,
	pub underlays: usize,
	pub pointers: [PointerField; 3],
	pub manager_tree: usize,
	pub manager_table: usize,
	pub manager_capacity: usize
}

impl AppearanceLayout {
	const fn expected(build: u32) -> Self {
		let base = if build >= builds::FIRST_516 { POINTERS_516 } else { POINTERS_515 };
		Self {
			left: LEFT,
			right: RIGHT,
			parent: PARENT,
			larger: LARGER,
			smaller: SMALLER,
			id: ID,
			color: COLOR,
			icon: ICON,
			overlays: OVERLAYS,
			underlays: UNDERLAYS,
			pointers: [
				PointerField { tag: base, data: base + 4 },
				PointerField {
					tag: base + 8,
					data: base + 12
				},
				PointerField {
					tag: base + 16,
					data: base + 20
				}
			],
			manager_tree: TREE,
			manager_table: TABLE,
			manager_capacity: CAPACITY
		}
	}

	pub fn validate(&self, build: u32) -> Result<(), String> {
		let manager_fields = [
			("manager tree", self.manager_tree, 12usize, 4usize),
			("manager table", self.manager_table, 4, 4),
			("manager capacity", self.manager_capacity, 4, 4)
		];
		check_field_ranges(&manager_fields)?;

		let node_fields = [
			("left link", self.left, 4usize, 4usize),
			("right link", self.right, 4, 4),
			("parent link", self.parent, 4, 4),
			("larger link", self.larger, 4, 4),
			("smaller link", self.smaller, 4, 4),
			("node ID", self.id, 4, 4),
			("node color", self.color, 2, 2),
			("icon", self.icon, 4, 4),
			("overlays", self.overlays, 4, 4),
			("underlays", self.underlays, 4, 4),
			("mouse pointer 0 tag", self.pointers[0].tag, 4, 4),
			("mouse pointer 0 data", self.pointers[0].data, 4, 4),
			("mouse pointer 1 tag", self.pointers[1].tag, 4, 4),
			("mouse pointer 1 data", self.pointers[1].data, 4, 4),
			("mouse pointer 2 tag", self.pointers[2].tag, 4, 4),
			("mouse pointer 2 data", self.pointers[2].data, 4, 4)
		];
		check_field_ranges(&node_fields)?;

		for (index, pointer) in self.pointers.iter().enumerate() {
			if pointer.tag.checked_add(4) != Some(pointer.data) {
				return Err(format!(
					"mouse pointer {index} data offset 0x{:X} does not follow tag offset 0x{:X} by 4 bytes",
					pointer.data, pointer.tag
				));
			}
		}
		for index in 0..2 {
			let current = self.pointers[index].tag;
			let next = self.pointers[index + 1].tag;
			if current.checked_add(8) != Some(next) {
				return Err(format!(
					"mouse pointer {} at 0x{:X} does not follow pointer {index} at 0x{:X} by 8 bytes",
					index + 1,
					next,
					current
				));
			}
		}

		let expected = Self::expected(build);
		let checks = [
			("manager tree", self.manager_tree, expected.manager_tree),
			("manager table", self.manager_table, expected.manager_table),
			("manager capacity", self.manager_capacity, expected.manager_capacity),
			("left link", self.left, expected.left),
			("right link", self.right, expected.right),
			("parent link", self.parent, expected.parent),
			("larger link", self.larger, expected.larger),
			("smaller link", self.smaller, expected.smaller),
			("node ID", self.id, expected.id),
			("node color", self.color, expected.color),
			("icon", self.icon, expected.icon),
			("overlays", self.overlays, expected.overlays),
			("underlays", self.underlays, expected.underlays),
			("mouse pointers", self.pointers[0].tag, expected.pointers[0].tag)
		];
		for (name, actual, want) in checks {
			if actual != want {
				return Err(format!("appearance {name} offset is 0x{actual:X}, expected 0x{want:X}"));
			}
		}
		Ok(())
	}
}

fn check_field_ranges(fields: &[(&str, usize, usize, usize)]) -> Result<(), String> {
	for &(name, offset, width, align) in fields {
		if offset % align != 0 {
			return Err(format!("appearance {name} offset 0x{offset:X} is not {align}-byte aligned"));
		}
		if offset.checked_add(width).is_none() {
			return Err(format!("appearance {name} offset 0x{offset:X} overflows"));
		}
	}
	for (i, &(name_a, start_a, width_a, _)) in fields.iter().enumerate() {
		let end_a = start_a + width_a;
		for &(name_b, start_b, width_b, _) in &fields[i + 1..] {
			let end_b = start_b + width_b;
			if start_a < end_b && start_b < end_a {
				return Err(format!(
					"appearance {name_a} (0x{start_a:X}..0x{end_a:X}) overlaps {name_b} (0x{start_b:X}..0x{end_b:X})"
				));
			}
		}
	}
	Ok(())
}

fn resolve_executable(module: &Module, platform: Platform, version: (u32, u32), name: &str) -> Result<usize, String> {
	let found = registry::resolve_traced(module, platform, version, name)?;
	if !module.is_executable(found.extraction_address) {
		return Err(format!(
			"{name} recipe at 0x{:X} is not in an executable section",
			found.extraction_address
		));
	}
	Ok(found.value)
}

fn resolve_layout_offsets(module: &Module, platform: Platform, version: (u32, u32)) -> Result<AppearanceLayout, String> {
	let get = |name| resolve_executable(module, platform, version, name);
	Ok(AppearanceLayout {
		left: get("appearance_node_left")?,
		right: get("appearance_node_right")?,
		parent: get("appearance_node_parent")?,
		larger: get("appearance_node_larger")?,
		smaller: get("appearance_node_smaller")?,
		id: get("appearance_node_id")?,
		color: get("appearance_node_color")?,
		icon: get("appearance_icon")?,
		overlays: get("appearance_overlays")?,
		underlays: get("appearance_underlays")?,
		pointers: [
			PointerField {
				tag: get("appearance_pointer_0_tag")?,
				data: get("appearance_pointer_0_data")?
			},
			PointerField {
				tag: get("appearance_pointer_1_tag")?,
				data: get("appearance_pointer_1_data")?
			},
			PointerField {
				tag: get("appearance_pointer_2_tag")?,
				data: get("appearance_pointer_2_data")?
			}
		],
		manager_tree: get("appearance_manager_tree")?,
		manager_table: get("appearance_manager_table")?,
		manager_capacity: get("appearance_manager_capacity")?
	})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HolderLayout {
	pub obj_appearance: usize,
	pub obj_secondary: [usize; 2],
	pub mob_appearance: usize,
	pub mob_secondary: [usize; 2],
	pub area_appearance: usize,
	pub image_appearance: usize,
	pub turf_record_appearance: usize,
	pub turf_record_misc: usize,
	pub turf_record_pinned: usize,
	pub node_step_x: usize,
	pub node_step_y: usize,
	pub extra_appearances: [usize; 3],
	pub refcount: usize
}

impl HolderLayout {
	const fn expected(platform: Platform, build: u32) -> Self {
		let is_516 = build >= builds::FIRST_516;
		let extra_appearances = if is_516 { EXTRA_516 } else { EXTRA_515 };
		let refcount = match (platform, is_516) {
			(Platform::Linux, false) => REFCOUNT_515_LINUX,
			(Platform::Linux, true) => REFCOUNT_516_LINUX,
			(Platform::Windows, false) => REFCOUNT_515_WINDOWS,
			(Platform::Windows, true) => REFCOUNT_516_WINDOWS
		};
		Self {
			obj_appearance: OBJ_APPEARANCE,
			obj_secondary: OBJ_SECONDARY_APPEARANCES,
			mob_appearance: MOB_APPEARANCE,
			mob_secondary: MOB_SECONDARY_APPEARANCES,
			area_appearance: AREA_APPEARANCE,
			image_appearance: IMAGE_APPEARANCE,
			turf_record_appearance: TURF_RECORD_APPEARANCE,
			turf_record_misc: TURF_RECORD_MISC,
			turf_record_pinned: TURF_RECORD_PINNED,
			node_step_x: NODE_STEP_X,
			node_step_y: NODE_STEP_Y,
			extra_appearances,
			refcount
		}
	}

	fn validate(&self, appearance: &AppearanceLayout, platform: Platform, build: u32) -> Result<(), String> {
		check_field_ranges(&[
			("obj appearance", self.obj_appearance, 4, 4),
			("obj secondary appearance 0", self.obj_secondary[0], 4, 4),
			("obj secondary appearance 1", self.obj_secondary[1], 4, 4)
		])?;
		check_field_ranges(&[
			("mob appearance", self.mob_appearance, 4, 4),
			("mob secondary appearance 0", self.mob_secondary[0], 4, 4),
			("mob secondary appearance 1", self.mob_secondary[1], 4, 4)
		])?;
		check_field_ranges(&[("area appearance", self.area_appearance, 4, 4)])?;
		check_field_ranges(&[("image appearance", self.image_appearance, 4, 4)])?;
		check_field_ranges(&[
			("turf record appearance", self.turf_record_appearance, 4, 4),
			("turf record misc", self.turf_record_misc, 4, 4),
			("turf record pinned", self.turf_record_pinned, 1, 1)
		])?;
		check_field_ranges(&[
			("left link", appearance.left, 4, 4),
			("right link", appearance.right, 4, 4),
			("parent link", appearance.parent, 4, 4),
			("larger link", appearance.larger, 4, 4),
			("smaller link", appearance.smaller, 4, 4),
			("node ID", appearance.id, 4, 4),
			("node color", appearance.color, 2, 2),
			("icon", appearance.icon, 4, 4),
			("overlays", appearance.overlays, 4, 4),
			("underlays", appearance.underlays, 4, 4),
			("node step_x", self.node_step_x, 4, 4),
			("node step_y", self.node_step_y, 4, 4),
			("mouse pointer 0 tag", appearance.pointers[0].tag, 1, 4),
			("mouse pointer 0 data", appearance.pointers[0].data, 4, 4),
			("mouse pointer 1 tag", appearance.pointers[1].tag, 1, 4),
			("mouse pointer 1 data", appearance.pointers[1].data, 4, 4),
			("mouse pointer 2 tag", appearance.pointers[2].tag, 1, 4),
			("mouse pointer 2 data", appearance.pointers[2].data, 4, 4),
			("extra appearance 0", self.extra_appearances[0], 4, 4),
			("extra appearance 1", self.extra_appearances[1], 4, 4),
			("extra appearance 2", self.extra_appearances[2], 4, 4),
			("node refcount", self.refcount, 4, 4)
		])?;
		if appearance.pointers[2].data.checked_add(4) != Some(self.extra_appearances[0]) {
			return Err(format!(
				"extra appearance 0 at 0x{:X} does not follow mouse pointer 2 data at 0x{:X} by 4 bytes",
				self.extra_appearances[0], appearance.pointers[2].data
			));
		}
		for index in 0..2 {
			let current = self.extra_appearances[index];
			let next = self.extra_appearances[index + 1];
			if current.checked_add(4) != Some(next) {
				return Err(format!(
					"extra appearance {} at 0x{:X} does not follow extra appearance {index} at 0x{:X} by 4 bytes",
					index + 1,
					next,
					current
				));
			}
		}
		let expected = Self::expected(platform, build);
		for (name, actual, want) in [
			("obj appearance", self.obj_appearance, expected.obj_appearance),
			("obj secondary appearance 0", self.obj_secondary[0], expected.obj_secondary[0]),
			("obj secondary appearance 1", self.obj_secondary[1], expected.obj_secondary[1]),
			("mob appearance", self.mob_appearance, expected.mob_appearance),
			("mob secondary appearance 0", self.mob_secondary[0], expected.mob_secondary[0]),
			("mob secondary appearance 1", self.mob_secondary[1], expected.mob_secondary[1]),
			("area appearance", self.area_appearance, expected.area_appearance),
			("image appearance", self.image_appearance, expected.image_appearance),
			("turf record appearance", self.turf_record_appearance, expected.turf_record_appearance),
			("turf record misc", self.turf_record_misc, expected.turf_record_misc),
			("turf record pinned", self.turf_record_pinned, expected.turf_record_pinned),
			("node step_x", self.node_step_x, expected.node_step_x),
			("node step_y", self.node_step_y, expected.node_step_y),
			("extra appearances", self.extra_appearances[0], expected.extra_appearances[0]),
			("node refcount", self.refcount, expected.refcount)
		] {
			if actual != want {
				return Err(format!("appearance {name} offset is 0x{actual:X}, expected 0x{want:X}"));
			}
		}
		Ok(())
	}
}

fn resolve_holder_layout(module: &Module, platform: Platform, version: (u32, u32)) -> Result<HolderLayout, String> {
	let get = |name| resolve_executable(module, platform, version, name);
	Ok(HolderLayout {
		obj_appearance: get("appearance_obj_appearance")?,
		obj_secondary: [get("appearance_obj_secondary_0")?, get("appearance_obj_secondary_1")?],
		mob_appearance: get("appearance_mob_appearance")?,
		mob_secondary: [get("appearance_mob_secondary_0")?, get("appearance_mob_secondary_1")?],
		area_appearance: get("appearance_area_appearance")?,
		image_appearance: get("appearance_image_appearance")?,
		turf_record_appearance: get("appearance_turf_record_appearance")?,
		turf_record_misc: get("appearance_turf_record_misc")?,
		turf_record_pinned: get("appearance_turf_record_pinned")?,
		node_step_x: get("appearance_node_step_x")?,
		node_step_y: get("appearance_node_step_y")?,
		extra_appearances: [get("appearance_extra_0")?, get("appearance_extra_1")?, get("appearance_extra_2")?],
		refcount: get("appearance_node_refcount")?
	})
}

#[derive(Clone, Copy)]
struct HolderGlobals {
	obj_count: usize,
	obj_table: usize,
	mob_count: usize,
	mob_table: usize,
	area_count: usize,
	area_table: usize,
	image_count: usize,
	image_table: usize,
	turf_count: usize,
	turf_indices: usize,
	turf_records: usize,
	turf_record_count: usize,
	turf_gc_last: usize,
	type_count: usize,
	type_cache: usize
}

struct ResolvedCore {
	manager_global: usize,
	connection_count: usize,
	connections: usize,
	send: usize,
	compare: usize,
	unlink: usize,
	rebalance: usize,
	bounds: usize,
	layout: AppearanceLayout
}

struct ResolvedDedup {
	holders: HolderGlobals,
	retain: usize,
	release: usize,
	set_appearance: usize,
	turf_set: usize,
	turf_gc: usize,
	misc_release: usize,
	holder_layout: HolderLayout
}

fn check_executable_functions(module: &Module, functions: &[(&str, usize)]) -> Result<(), String> {
	for &(name, addr) in functions {
		if addr == 0 {
			return Err(format!("{name} resolved to a null address"));
		}
		if !module.is_executable(addr) {
			return Err(format!("{name} at 0x{addr:X} is not in an executable section"));
		}
	}
	for (i, &(name_a, addr_a)) in functions.iter().enumerate() {
		for &(name_b, addr_b) in &functions[i + 1..] {
			if addr_a == addr_b {
				return Err(format!("{name_a} and {name_b} resolved to the same address 0x{addr_a:X}"));
			}
		}
	}
	Ok(())
}

fn check_writable_globals(module: &Module, globals: &[(&str, usize)]) -> Result<(), String> {
	for &(name, addr) in globals {
		if addr == 0 {
			return Err(format!("{name} resolved to a null address"));
		}
		if addr % 4 != 0 {
			return Err(format!("{name} at 0x{addr:X} is not 4-byte aligned"));
		}
		let end = addr
			.checked_add(4)
			.ok_or_else(|| format!("{name} at 0x{addr:X} overflows the address space"))?;
		if !(addr..end).all(|byte| module.is_writable(byte)) {
			return Err(format!("{name} at 0x{addr:X}..0x{end:X} is not within a writable section"));
		}
	}
	for (i, &(name_a, start_a)) in globals.iter().enumerate() {
		let end_a = start_a + 4;
		for &(name_b, start_b) in &globals[i + 1..] {
			let end_b = start_b + 4;
			if start_a < end_b && start_b < end_a {
				return Err(format!(
					"{name_a} (0x{start_a:X}..0x{end_a:X}) overlaps {name_b} (0x{start_b:X}..0x{end_b:X})"
				));
			}
		}
	}
	Ok(())
}

fn validate_core_symbols(module: &Module, core: &ResolvedCore, build: u32) -> Result<(), String> {
	core.layout.validate(build)?;
	if core.unlink != 0 && core.unlink == core.rebalance {
		return Err("could not distinguish appearance-tree unlink and rebalance functions".to_owned());
	}
	let functions = [
		("appearance_send", core.send),
		("appearance_compare", core.compare),
		("appearance_tree_unlink", core.unlink),
		("appearance_tree_rebalance", core.rebalance),
		("appearance_update_bounds", core.bounds)
	];
	check_executable_functions(module, &functions)?;
	let globals = [
		("appearance_manager", core.manager_global),
		("connection_count", core.connection_count),
		("connections", core.connections)
	];
	check_writable_globals(module, &globals)
}

fn validate_dedup_symbols(module: &Module, core: &ResolvedCore, dedup: &ResolvedDedup, platform: Platform, build: u32) -> Result<(), String> {
	dedup.holder_layout.validate(&core.layout, platform, build)?;
	if dedup.retain != 0 && dedup.retain == dedup.release {
		return Err("could not distinguish appearance retain and release functions".to_owned());
	}
	if dedup.set_appearance != 0 && dedup.set_appearance == dedup.turf_set {
		return Err("could not distinguish appearance_set and appearance_turf_set functions".to_owned());
	}
	if dedup.turf_gc != 0 && dedup.turf_gc == dedup.misc_release {
		return Err("could not distinguish appearance_turf_gc and appearance_misc_release functions".to_owned());
	}
	let functions = [
		("appearance_send", core.send),
		("appearance_compare", core.compare),
		("appearance_tree_unlink", core.unlink),
		("appearance_tree_rebalance", core.rebalance),
		("appearance_update_bounds", core.bounds),
		("appearance_retain", dedup.retain),
		("appearance_release", dedup.release),
		("appearance_set", dedup.set_appearance),
		("appearance_turf_set", dedup.turf_set),
		("appearance_turf_gc", dedup.turf_gc),
		("appearance_misc_release", dedup.misc_release)
	];
	check_executable_functions(module, &functions)?;
	let h = dedup.holders;
	let globals = [
		("appearance_manager", core.manager_global),
		("connection_count", core.connection_count),
		("connections", core.connections),
		("appearance_obj_count", h.obj_count),
		("appearance_obj_table", h.obj_table),
		("appearance_mob_count", h.mob_count),
		("appearance_mob_table", h.mob_table),
		("appearance_area_count", h.area_count),
		("appearance_area_table", h.area_table),
		("appearance_image_count", h.image_count),
		("appearance_image_table", h.image_table),
		("appearance_turf_count", h.turf_count),
		("appearance_turf_indices", h.turf_indices),
		("appearance_turf_records", h.turf_records),
		("appearance_turf_record_count", h.turf_record_count),
		("appearance_turf_gc_last", h.turf_gc_last),
		("obj_type_count", h.type_count),
		("type_appearance_cache", h.type_cache)
	];
	check_writable_globals(module, &globals)
}

fn resolve_and_validate_core(module: &Module, platform: Platform, version: (u32, u32)) -> Result<ResolvedCore, String> {
	let get = |name| resolve_executable(module, platform, version, name);
	let core = ResolvedCore {
		manager_global: get("appearance_manager")?,
		connection_count: get("connection_count")?,
		connections: get("connections")?,
		send: get("appearance_send")?,
		compare: get("appearance_compare")?,
		unlink: get("appearance_tree_unlink")?,
		rebalance: get("appearance_tree_rebalance")?,
		bounds: get("appearance_update_bounds")?,
		layout: resolve_layout_offsets(module, platform, version)?
	};
	validate_core_symbols(module, &core, version.1)?;
	Ok(core)
}

fn resolve_and_validate_dedup(module: &Module, core: &ResolvedCore, platform: Platform, version: (u32, u32)) -> Result<ResolvedDedup, String> {
	let get = |name| resolve_executable(module, platform, version, name);
	let dedup = ResolvedDedup {
		holders: HolderGlobals {
			obj_count: get("appearance_obj_count")?,
			obj_table: get("appearance_obj_table")?,
			mob_count: get("appearance_mob_count")?,
			mob_table: get("appearance_mob_table")?,
			area_count: get("appearance_area_count")?,
			area_table: get("appearance_area_table")?,
			image_count: get("appearance_image_count")?,
			image_table: get("appearance_image_table")?,
			turf_count: get("appearance_turf_count")?,
			turf_indices: get("appearance_turf_indices")?,
			turf_records: get("appearance_turf_records")?,
			turf_record_count: get("appearance_turf_record_count")?,
			turf_gc_last: get("appearance_turf_gc_last")?,
			type_count: get("obj_type_count")?,
			type_cache: get("type_appearance_cache")?
		},
		retain: get("appearance_retain")?,
		release: get("appearance_release")?,
		set_appearance: get("appearance_set")?,
		turf_set: get("appearance_turf_set")?,
		turf_gc: get("appearance_turf_gc")?,
		misc_release: get("appearance_misc_release")?,
		holder_layout: resolve_holder_layout(module, platform, version)?
	};
	validate_dedup_symbols(module, core, &dedup, platform, version.1)?;
	Ok(dedup)
}

pub fn check_module(module: &Module, platform: Platform, version: (u32, u32)) -> Result<AppearanceLayout, String> {
	let core = resolve_and_validate_core(module, platform, version)?;
	resolve_and_validate_dedup(module, &core, platform, version)?;
	Ok(core.layout)
}

#[cfg(windows)]
type Compare = extern "thiscall" fn(*const u8, *const u8) -> i32;
#[cfg(windows)]
type TreeFn = extern "thiscall" fn(*mut u8, *mut u8) -> *mut u8;
#[cfg(windows)]
type Bounds = extern "thiscall" fn(*mut u8);
#[cfg(windows)]
pub(crate) type RefFn = extern "cdecl" fn(u32);
#[cfg(windows)]
type TurfGcFn = extern "cdecl" fn(u8);
#[cfg(unix)]
type Compare = extern "C" fn(*const u8, *const u8) -> i32;
#[cfg(unix)]
type TreeFn = extern "C" fn(*mut u8, *mut u8) -> *mut u8;
#[cfg(unix)]
type Bounds = extern "C" fn(*mut u8);
#[cfg(unix)]
pub(crate) type RefFn = extern "C" fn(u32);
#[cfg(unix)]
type TurfGcFn = extern "C" fn(u8);

struct DedupTables {
	holders: HolderGlobals,
	retain: RefFn,
	release: RefFn,
	set_appearance: usize,
	turf_gc: TurfGcFn,
	misc_release: RefFn,
	holder_layout: HolderLayout
}

struct Tables {
	manager_global: usize,
	connection_count: usize,
	connections: usize,
	send: usize,
	compare: Compare,
	unlink: TreeFn,
	rebalance: TreeFn,
	bounds: Bounds,
	layout: AppearanceLayout,
	dedup: Result<DedupTables, String>
}

static TABLES: OnceLock<Result<Tables, String>> = OnceLock::new();

unsafe fn build_tables(core: ResolvedCore, dedup: Result<ResolvedDedup, String>) -> Tables {
	let dedup = dedup.map(|d| DedupTables {
		holders: d.holders,
		retain: std::mem::transmute::<usize, RefFn>(d.retain),
		release: std::mem::transmute::<usize, RefFn>(d.release),
		set_appearance: d.set_appearance,
		turf_gc: std::mem::transmute::<usize, TurfGcFn>(d.turf_gc),
		misc_release: std::mem::transmute::<usize, RefFn>(d.misc_release),
		holder_layout: d.holder_layout
	});
	Tables {
		manager_global: core.manager_global,
		connection_count: core.connection_count,
		connections: core.connections,
		send: core.send,
		compare: std::mem::transmute::<usize, Compare>(core.compare),
		unlink: std::mem::transmute::<usize, TreeFn>(core.unlink),
		rebalance: std::mem::transmute::<usize, TreeFn>(core.rebalance),
		bounds: std::mem::transmute::<usize, Bounds>(core.bounds),
		layout: core.layout,
		dedup
	}
}

fn find() -> Result<Tables, String> {
	let (module, version) = registry::current_module_and_version()?;
	let core = resolve_and_validate_core(&module, Platform::RUNNING, version)?;
	let dedup = resolve_and_validate_dedup(&module, &core, Platform::RUNNING, version);
	Ok(unsafe { build_tables(core, dedup) })
}

fn tables() -> Result<&'static Tables, String> {
	TABLES
		.get_or_init(find)
		.as_ref()
		.map_err(|e| format!("resource reload unavailable on this BYOND build: {e}"))
}

pub(crate) fn release_fn() -> Result<RefFn, String> {
	tables()?.dedup.as_ref().map(|d| d.release).map_err(Clone::clone)
}

pub unsafe fn check() -> Result<(), String> {
	let tables = tables()?;
	unsafe { Appearances::new(tables)?.check().map_err(unexpected) }
}

fn unexpected(why: String) -> String {
	format!("BYOND's appearance tree is not laid out as expected ({why}), so the resource reload made no changes")
}

const unsafe fn word(at: *mut u8, offset: usize) -> *mut *mut u8 {
	at.add(offset) as *mut *mut u8
}
unsafe fn link(node: *mut u8, offset: usize) -> *mut u8 {
	*word(node, offset)
}
unsafe fn set_link(node: *mut u8, offset: usize, to: *mut u8) {
	*word(node, offset) = to;
}
const unsafe fn color_at(node: *mut u8, offset: usize) -> u16 {
	if node.is_null() {
		BLACK
	} else {
		*(node.add(offset) as *const u16)
	}
}
unsafe fn set_color_at(node: *mut u8, offset: usize, color: u16) {
	*(node.add(offset) as *mut u16) = color;
}

struct Appearances<'a> {
	tables: &'a Tables,
	manager: *mut u8,
	tree: *mut *mut u8,
	table: *mut *mut u8,
	capacity: usize
}

impl<'a> Appearances<'a> {
	unsafe fn new(tables: &'a Tables) -> Result<Self, String> {
		let manager = *(tables.manager_global as *const *mut u8);
		if manager.is_null() {
			return Err("the appearance manager is not initialized yet".to_owned());
		}
		let layout = tables.layout;
		let tree = manager.add(layout.manager_tree) as *mut *mut u8;
		let table = *(manager.add(layout.manager_table) as *const *mut *mut u8);
		let capacity = *(manager.add(layout.manager_capacity) as *const u32) as usize;
		if table.is_null() && (capacity > 0 || !(*tree).is_null()) {
			return Err("the appearance table is not initialized yet".to_owned());
		}
		Ok(Appearances {
			tables,
			manager,
			tree,
			table,
			capacity
		})
	}

	const unsafe fn refresh(&mut self) {
		let layout = self.layout();
		self.table = *(self.manager.add(layout.manager_table) as *const *mut *mut u8);
		self.capacity = *(self.manager.add(layout.manager_capacity) as *const u32) as usize;
	}

	const fn layout(&self) -> AppearanceLayout {
		self.tables.layout
	}

	const unsafe fn color(&self, node: *mut u8) -> u16 {
		color_at(node, self.layout().color)
	}

	unsafe fn set_color(&self, node: *mut u8, color: u16) {
		set_color_at(node, self.layout().color, color);
	}

	const unsafe fn node_id(&self, node: *mut u8) -> u32 {
		*(node.add(self.layout().id) as *const u32)
	}

	const unsafe fn node_refcount(&self, node: *mut u8, holder_layout: HolderLayout) -> u32 {
		*(node.add(holder_layout.refcount) as *const u32)
	}

	unsafe fn lookup(&self, id: u32) -> Option<*mut u8> {
		let index = id as usize;
		if index >= self.capacity || index == UNUSED_ID || self.table.is_null() {
			return None;
		}
		let node = *self.table.add(index);
		(!node.is_null() && self.color(node) != FREE).then_some(node)
	}

	unsafe fn live(&self) -> impl Iterator<Item = *mut u8> + '_ {
		(0..self.capacity).filter_map(move |id| {
			let node = *self.table.add(id);
			(!node.is_null() && self.color(node) != FREE).then_some(node)
		})
	}

	unsafe fn root(&self) -> *mut u8 {
		*self.tree
	}

	unsafe fn check(&self) -> Result<(), String> {
		let layout = self.layout();
		let live = self.live().count();
		let bad = |why: &str| Err(why.to_owned());
		let root = self.root();
		if !root.is_null() && !link(root, layout.parent).is_null() {
			return bad("the root has a parent");
		}
		if self.color(root) != BLACK {
			return bad("the root is not black");
		}
		let mut black_height = None;
		let mut count = 0usize;
		let mut skipped_id = 0usize;
		let mut previous: *mut u8 = std::ptr::null_mut();
		let mut node = root;
		let mut steps = 0usize;
		while !node.is_null() && !link(node, layout.left).is_null() {
			steps += 1;
			if steps >= MAX_TREE_DEPTH {
				return bad("the tree exceeds the maximum red-black depth");
			}
			node = link(node, layout.left);
		}
		if node != *self.tree.add(1) {
			return bad("the smallest node does not match the header");
		}
		while !node.is_null() {
			count += 1;
			if count > live + 1 {
				return bad("the tree has more nodes than appearances");
			}
			if link(node, layout.smaller) != previous {
				return bad("the threaded list does not follow the tree");
			}
			let node_color = self.color(node);
			if node_color != RED && node_color != BLACK {
				return bad("a node is neither red nor black");
			}
			let mut leaf = false;
			for child in [layout.left, layout.right] {
				let child = link(node, child);
				leaf |= child.is_null();
				if !child.is_null() && link(child, layout.parent) != node {
					return bad("a child does not point to its parent");
				}
				if node_color == RED && self.color(child) == RED {
					return bad("a red node has a red child");
				}
			}
			if leaf {
				let (mut blacks, mut depth, mut at) = (0, 0, node);
				while !at.is_null() && depth < MAX_TREE_DEPTH {
					blacks += usize::from(self.color(at) == BLACK);
					depth += 1;
					at = link(at, layout.parent);
				}
				if *black_height.get_or_insert(blacks) != blacks || depth == MAX_TREE_DEPTH {
					return bad("the tree is not balanced as a red-black tree");
				}
			}
			if !previous.is_null() && self.compare(previous, node) > 0 {
				return bad("the nodes are not in comparator order");
			}
			let id = self.node_id(node) as usize;
			let listed = id < self.capacity && *self.table.add(id) == node;
			if !listed {
				let unlisted = id == UNUSED_ID && (id >= self.capacity || (*self.table.add(id)).is_null());
				if !unlisted || skipped_id > 0 {
					return bad("a node's ID does not map back to it");
				}
				skipped_id += 1;
			}
			previous = node;
			if !link(node, layout.right).is_null() {
				node = link(node, layout.right);
				let mut steps = 0usize;
				while !link(node, layout.left).is_null() {
					steps += 1;
					if steps >= MAX_TREE_DEPTH {
						return bad("the tree exceeds the maximum red-black depth");
					}
					node = link(node, layout.left);
				}
			} else {
				let mut child = node;
				node = link(node, layout.parent);
				let mut steps = 0usize;
				while !node.is_null() && link(node, layout.right) == child {
					steps += 1;
					if steps >= MAX_TREE_DEPTH {
						return bad("the tree exceeds the maximum red-black depth");
					}
					child = node;
					node = link(node, layout.parent);
				}
			}
			if link(previous, layout.larger) != node {
				return bad("the threaded list does not follow the tree");
			}
		}
		if previous != *self.tree.add(2) {
			return bad("the largest node does not match the header");
		}
		if count - skipped_id != live {
			return bad("some appearances are not in the tree");
		}
		Ok(())
	}

	unsafe fn compare(&self, a: *mut u8, b: *mut u8) -> i32 {
		(self.tables.compare)(a, b)
	}

	unsafe fn rotate(&self, x: *mut u8, left: bool) {
		let layout = self.layout();
		let (toward, away) = if left {
			(layout.left, layout.right)
		} else {
			(layout.right, layout.left)
		};
		let y = link(x, away);
		set_link(x, away, link(y, toward));
		if !link(y, toward).is_null() {
			set_link(link(y, toward), layout.parent, x);
		}
		let parent = link(x, layout.parent);
		set_link(y, layout.parent, parent);
		if parent.is_null() {
			*self.tree = y;
		} else if link(parent, layout.left) == x {
			set_link(parent, layout.left, y);
		} else {
			set_link(parent, layout.right, y);
		}
		set_link(y, toward, x);
		set_link(x, layout.parent, y);
	}

	unsafe fn insert(&self, node: *mut u8) {
		let layout = self.layout();
		set_link(node, layout.left, std::ptr::null_mut());
		set_link(node, layout.right, std::ptr::null_mut());
		self.set_color(node, RED);
		let root = self.root();
		if root.is_null() {
			set_link(node, layout.parent, std::ptr::null_mut());
			set_link(node, layout.larger, std::ptr::null_mut());
			set_link(node, layout.smaller, std::ptr::null_mut());
			*self.tree = node;
			*self.tree.add(1) = node;
			*self.tree.add(2) = node;
			self.set_color(node, BLACK);
			return;
		}
		let mut parent = root;
		let mut order;
		loop {
			order = self.compare(node, parent);
			let child = link(parent, if order > 0 { layout.right } else { layout.left });
			if child.is_null() {
				break;
			}
			parent = child;
		}
		set_link(node, layout.parent, parent);
		if order > 0 {
			set_link(parent, layout.right, node);
			let mut at = parent;
			while !link(at, layout.larger).is_null() && self.compare(node, link(at, layout.larger)) > 0 {
				at = link(at, layout.larger);
			}
			let larger = link(at, layout.larger);
			set_link(node, layout.smaller, at);
			set_link(node, layout.larger, larger);
			if larger.is_null() {
				*self.tree.add(2) = node;
			} else {
				set_link(larger, layout.smaller, node);
			}
			set_link(at, layout.larger, node);
		} else {
			set_link(parent, layout.left, node);
			let mut at = parent;
			while !link(at, layout.smaller).is_null() && self.compare(link(at, layout.smaller), node) > 0 {
				at = link(at, layout.smaller);
			}
			let smaller = link(at, layout.smaller);
			set_link(node, layout.larger, at);
			set_link(node, layout.smaller, smaller);
			if smaller.is_null() {
				*self.tree.add(1) = node;
			} else {
				set_link(smaller, layout.larger, node);
			}
			set_link(at, layout.smaller, node);
		}

		let mut z = node;
		while self.color(link(z, layout.parent)) == RED {
			let parent = link(z, layout.parent);
			let grand = link(parent, layout.parent);
			let on_left = link(grand, layout.left) == parent;
			let uncle = link(grand, if on_left { layout.right } else { layout.left });
			if self.color(uncle) == RED {
				self.set_color(parent, BLACK);
				self.set_color(uncle, BLACK);
				self.set_color(grand, RED);
				z = grand;
				continue;
			}
			if z == link(parent, if on_left { layout.right } else { layout.left }) {
				z = parent;
				self.rotate(z, on_left);
			}
			let parent = link(z, layout.parent);
			let grand = link(parent, layout.parent);
			self.set_color(parent, BLACK);
			self.set_color(grand, RED);
			self.rotate(grand, !on_left);
		}
		self.set_color(self.root(), BLACK);
	}
}

pub struct Repointed {
	pub appearances: Vec<u32>,
	pub counts: HashMap<u32, u32>,
	pub pointers: usize,
	pub warnings: Vec<String>
}

pub unsafe fn repoint(mappings: &[(u32, u32)]) -> Result<Repointed, String> {
	let tables = tables()?;
	let mut new_of: HashMap<u32, u32> = HashMap::new();
	for &(old, new) in mappings {
		if old != new {
			new_of.entry(old).or_insert(new);
		}
	}
	unsafe {
		let mut appearances = Appearances::new(tables)?;
		appearances.check().map_err(unexpected)?;
		let layout = appearances.layout();
		let points = |node: *mut u8, field: PointerField| -> Option<u32> {
			if *node.add(field.tag) != RESOURCE_TAG {
				return None;
			}
			new_of.get(&*(node.add(field.data) as *const u32)).copied()
		};
		let changing: Vec<*mut u8> = appearances
			.live()
			.filter(|&node| {
				new_of.contains_key(&*(node.add(layout.icon) as *const u32)) || layout.pointers.iter().any(|&field| points(node, field).is_some())
			})
			.collect();
		if changing.is_empty() {
			return Ok(Repointed {
				appearances: vec![],
				counts: HashMap::new(),
				pointers: 0,
				warnings: vec![]
			});
		}
		let changing_ids: Vec<u32> = changing.iter().map(|&node| appearances.node_id(node)).collect();
		let changed_set: HashSet<u32> = changing_ids.iter().copied().collect();
		let shown_in = appearances.shown_in();

		let tree = appearances.tree as *mut u8;
		for &node in &changing {
			let unlinked = (tables.unlink)(tree, node);
			if appearances.color(unlinked) != RED {
				(tables.rebalance)(tree, unlinked);
			}
		}
		let mut counts: HashMap<u32, u32> = HashMap::new();
		let mut pointers = 0;
		for &node in &changing {
			let icon = node.add(layout.icon) as *mut u32;
			let mut to = None;
			if let Some(&new) = new_of.get(&*icon) {
				*icon = new;
				to = Some(new);
			}
			for field in layout.pointers {
				if let Some(new) = points(node, field) {
					*(node.add(field.data) as *mut u32) = new;
					pointers += 1;
					to = to.or(Some(new));
				}
			}
			if let Some(to) = to {
				*counts.entry(to).or_default() += 1;
			}
		}
		for node in appearances.bounds_order(&changing, &shown_in) {
			(tables.bounds)(node);
		}
		for &node in &changing {
			appearances.insert(node);
		}

		let mut warnings = vec![];
		let mut changed_or_rebuilt: HashSet<u32> = changed_set;
		let mut released: HashSet<u32> = HashSet::new();
		let mut warned_pairs: HashSet<(u32, u32)> = HashSet::new();
		match &tables.dedup {
			Ok(dedup) => {
				let holders = HolderTables::from_globals(dedup.holders);
				let mut touched_for_bounds: HashSet<u32> = changing_ids.iter().copied().collect();
				let mut pending: VecDeque<u32> = changing_ids.iter().copied().collect();
				let mut in_queue: HashSet<u32> = changing_ids.iter().copied().collect();
				let mut any_rebuilt = false;
				let max_merges = appearances.capacity.saturating_mul(2).max(16);
				let mut merges = 0usize;

				while let Some(candidate_id) = pending.pop_front() {
					in_queue.remove(&candidate_id);
					if released.contains(&candidate_id) || merges >= max_merges {
						continue;
					}
					let Some(node) = appearances.lookup(candidate_id) else {
						continue;
					};
					let class = appearances.equal_class(node);
					if class.len() < 2 {
						continue;
					}
					let misc_available = crate::runtime_tables::misc_intern_available();
					let mut unmovable: HashSet<u32> = HashSet::new();
					for &id in &class {
						let census = appearances.census(id, dedup.holder_layout, &holders, |misc| crate::runtime_tables::misc_words(misc));
						if !census.is_movable() || (!census.parent_refs.is_empty() && !misc_available) {
							unmovable.insert(id);
						}
					}
					let survivor = choose_survivor(&class, &changed_or_rebuilt, &unmovable);
					let Some(survivor_node) = appearances.lookup(survivor) else {
						released.insert(survivor);
						continue;
					};
					if appearances.node_refcount(survivor_node, dedup.holder_layout).checked_add(1).is_none() {
						for &dup_id in &class {
							if dup_id == survivor || released.contains(&dup_id) {
								continue;
							}
							let pair = if dup_id <= survivor { (dup_id, survivor) } else { (survivor, dup_id) };
							if warned_pairs.insert(pair) {
								warnings.push(format!(
									"appearance {dup_id} now duplicates appearance {survivor}, keeping both IDs (reference count headroom exhausted)"
								));
							}
						}
						continue;
					}
					(dedup.retain)(survivor);
					for &dup_id in &class {
						if dup_id == survivor || released.contains(&dup_id) || merges >= max_merges {
							continue;
						}
						if appearances.lookup(dup_id).is_none() {
							released.insert(dup_id);
							continue;
						}
						let census = appearances.census(dup_id, dedup.holder_layout, &holders, |misc| crate::runtime_tables::misc_words(misc));
						if !census.is_movable() || (!census.parent_refs.is_empty() && !misc_available) {
							continue;
						}
						let outcome = appearances.merge_duplicate(dedup, dup_id, survivor, &census, &holders);
						if !outcome.rebuilt_parents.is_empty() {
							any_rebuilt = true;
						}
						for parent_id in outcome.rebuilt_parents {
							changed_or_rebuilt.insert(parent_id);
							touched_for_bounds.insert(parent_id);
							if in_queue.insert(parent_id) {
								pending.push_back(parent_id);
							}
						}
						if outcome.dup_released {
							merges += 1;
							released.insert(dup_id);
							touched_for_bounds.insert(survivor);
						}
						if let Some(why) = outcome.error {
							let pair = if dup_id <= survivor { (dup_id, survivor) } else { (survivor, dup_id) };
							warned_pairs.insert(pair);
							warnings.push(why);
						}
					}
					(dedup.release)(survivor);
					appearances.refresh();
					if appearances.lookup(survivor).is_none() {
						released.insert(survivor);
					}
				}

				if any_rebuilt {
					let shown_after = appearances.shown_in();
					let surviving_touched: Vec<*mut u8> = touched_for_bounds
						.iter()
						.copied()
						.filter(|id| !released.contains(id))
						.filter_map(|id| appearances.lookup(id))
						.collect();
					for node in appearances.bounds_order(&surviving_touched, &shown_after) {
						(tables.bounds)(node);
					}
				}

				let mut sorted_touched: Vec<u32> = changed_or_rebuilt.iter().copied().collect();
				sorted_touched.sort_unstable();
				let misc_available = crate::runtime_tables::misc_intern_available();
				for &id in &sorted_touched {
					if released.contains(&id) {
						continue;
					}
					let Some(node) = appearances.lookup(id) else {
						continue;
					};
					let class = appearances.equal_class(node);
					if class.len() < 2 {
						continue;
					}
					let unmovable: HashSet<u32> = class.iter().copied().collect();
					let survivor = choose_survivor(&class, &changed_or_rebuilt, &unmovable);
					for &other_id in &class {
						if other_id == survivor {
							continue;
						}
						let pair = if other_id <= survivor {
							(other_id, survivor)
						} else {
							(survivor, other_id)
						};
						if warned_pairs.insert(pair) {
							let mut census =
								appearances.census(other_id, dedup.holder_layout, &holders, |misc| crate::runtime_tables::misc_words(misc));
							if census.blocked.is_none() && !census.parent_refs.is_empty() && !misc_available {
								census.blocked = Some(CensusBlock::MiscInternUnavailable);
							}
							warnings.push(duplicate_warning(other_id, survivor, &census));
						}
					}
				}
			}
			Err(why) => {
				for &candidate_id in &changing_ids {
					let Some(node) = appearances.lookup(candidate_id) else {
						continue;
					};
					let class = appearances.equal_class(node);
					if class.len() < 2 {
						continue;
					}
					let unmovable: HashSet<u32> = class.iter().copied().collect();
					let survivor = choose_survivor(&class, &changed_or_rebuilt, &unmovable);
					for &other_id in &class {
						if other_id == survivor {
							continue;
						}
						let pair = if other_id <= survivor {
							(other_id, survivor)
						} else {
							(survivor, other_id)
						};
						if warned_pairs.insert(pair) {
							warnings.push(format!(
								"appearance {other_id} now duplicates appearance {survivor}, keeping both IDs (duplicate merging unavailable: {why})"
							));
						}
					}
				}
			}
		}

		let mut sorted_touched: Vec<u32> = changed_or_rebuilt.iter().copied().collect();
		sorted_touched.sort_unstable();
		if let Err(why) = appearances.check() {
			warnings.push(format!(
				"appearance-tree validation failed after reload ({why}). Restart the world to avoid incorrect behavior."
			));
		}
		let mut remaining: Vec<u32> = sorted_touched
			.into_iter()
			.filter(|id| !released.contains(id) && appearances.lookup(*id).is_some())
			.collect();
		remaining.sort_unstable();
		remaining.dedup();
		Ok(Repointed {
			appearances: remaining,
			counts,
			pointers,
			warnings
		})
	}
}

impl Appearances<'_> {
	unsafe fn shown_in(&self) -> HashMap<u32, Vec<*mut u8>> {
		let layout = self.layout();
		let mut shown_in: HashMap<u32, Vec<*mut u8>> = HashMap::new();
		for node in self.live() {
			let mut shown: Vec<u32> = [layout.overlays, layout.underlays]
				.iter()
				.flat_map(|&list| crate::runtime_tables::misc_words(*(node.add(list) as *const u32)).unwrap_or_default())
				.collect();
			shown.sort_unstable();
			shown.dedup();
			for id in shown {
				shown_in.entry(id).or_default().push(node);
			}
		}
		shown_in
	}

	unsafe fn bounds_order(&self, changed: &[*mut u8], shown_in: &HashMap<u32, Vec<*mut u8>>) -> Vec<*mut u8> {
		let id = |node: *mut u8| self.node_id(node);
		let mut affected: Vec<*mut u8> = changed.to_vec();
		let mut seen: HashSet<*mut u8> = affected.iter().copied().collect();
		let mut at = 0;
		while at < affected.len() {
			for &parent in shown_in.get(&id(affected[at])).into_iter().flatten() {
				if seen.insert(parent) {
					affected.push(parent);
				}
			}
			at += 1;
		}
		let mut waiting: HashMap<*mut u8, usize> = affected.iter().map(|&node| (node, 0)).collect();
		for &node in &affected {
			for &parent in shown_in.get(&id(node)).into_iter().flatten() {
				*waiting.get_mut(&parent).unwrap() += 1;
			}
		}
		let mut ready: Vec<*mut u8> = affected.iter().copied().filter(|node| waiting[node] == 0).collect();
		let mut order = Vec::with_capacity(affected.len());
		while let Some(node) = ready.pop() {
			order.push(node);
			for &parent in shown_in.get(&id(node)).into_iter().flatten() {
				let count = waiting.get_mut(&parent).unwrap();
				*count -= 1;
				if *count == 0 {
					ready.push(parent);
				}
			}
		}
		if order.len() < affected.len() {
			let placed: HashSet<*mut u8> = order.iter().copied().collect();
			order.extend(affected.iter().copied().filter(|node| !placed.contains(node)));
		}
		order
	}

	unsafe fn equal_class(&self, node: *mut u8) -> Vec<u32> {
		let layout = self.layout();
		let mut ids = Vec::new();
		let id = self.node_id(node);
		if id != UNUSED_ID as u32 {
			ids.push(id);
		}
		for dir in [layout.smaller, layout.larger] {
			let mut cursor = link(node, dir);
			let mut steps = 0usize;
			while !cursor.is_null() && steps <= self.capacity && self.compare(node, cursor) == 0 {
				let other_id = self.node_id(cursor);
				if other_id != UNUSED_ID as u32 {
					ids.push(other_id);
				}
				cursor = link(cursor, dir);
				steps += 1;
			}
		}
		ids.sort_unstable();
		ids.dedup();
		ids
	}

	unsafe fn collect_turf_misc_headroom(
		&self,
		census: &OwnershipCensus,
		holder_layout: HolderLayout
	) -> Result<(Vec<TurfMiscHeadroom>, HashMap<u32, u32>), String> {
		let mut turf_miscs = Vec::new();
		let mut child_refcounts = HashMap::new();
		for owner in &census.direct_owners {
			let DirectOwner::TurfRecord { turfs, misc_id, .. } = owner else {
				continue;
			};
			if turfs.is_empty() || *misc_id == UNUSED_ID as u32 {
				continue;
			}
			let misc_refcount = crate::raw_types::misc::refcount(crate::raw_types::misc::MiscId::from_raw(*misc_id))
				.ok_or_else(|| format!("could not read turf misc entry {misc_id} refcount"))?;
			let words = crate::runtime_tables::misc_words(*misc_id).ok_or_else(|| format!("could not read turf misc entry {misc_id}"))?;
			for &word in &words {
				if word != UNUSED_ID as u32 && !child_refcounts.contains_key(&word) {
					let Some(node) = self.lookup(word) else {
						return Err(format!("child appearance {word} in turf misc entry {misc_id} is missing"));
					};
					child_refcounts.insert(word, self.node_refcount(node, holder_layout));
				}
			}
			turf_miscs.push(TurfMiscHeadroom {
				misc_id: *misc_id,
				misc_refcount,
				turf_count: turfs.len(),
				words
			});
		}
		Ok((turf_miscs, child_refcounts))
	}

	unsafe fn prepare_misc_replacement(old_misc: u32, old_words: Vec<u32>, new_words: Vec<u32>) -> Result<PreparedMiscList, String> {
		let new_misc = if new_words.is_empty() {
			UNUSED_ID as u32
		} else {
			let id = crate::runtime_tables::intern_misc_unretained(&new_words)?;
			if !crate::raw_types::misc::add_ref(&crate::raw_types::misc::MiscId::from_raw(id)) {
				return Err(format!("could not retain rebuilt misc entry {id}"));
			}
			id
		};
		Ok(PreparedMiscList {
			old_misc,
			new_misc,
			old_words,
			new_words
		})
	}

	unsafe fn commit_misc_replacement(&self, dedup: &DedupTables, parent_node: *mut u8, field: usize, prepared: PreparedMiscList) {
		if prepared.new_misc != UNUSED_ID as u32 {
			for &word in &prepared.new_words {
				if word != UNUSED_ID as u32 {
					(dedup.retain)(word);
				}
			}
		}
		*(parent_node.add(field) as *mut u32) = prepared.new_misc;
		if prepared.old_misc != UNUSED_ID as u32 {
			for &word in prepared.old_words.iter().rev() {
				if word != UNUSED_ID as u32 {
					(dedup.release)(word);
				}
			}
			(dedup.misc_release)(prepared.old_misc);
		}
	}

	unsafe fn rebuild_parent(&self, dedup: &DedupTables, plan: ParentRebuildPlan, dup_id: u32, survivor_id: u32) -> Result<bool, String> {
		let Some(parent_node) = self.lookup(plan.parent_id) else {
			return Ok(false);
		};
		let layout = self.layout();
		let tables = self.tables;
		let prepared_overlays = match plan.overlays {
			Some((old_misc, old_words, new_words)) => Some(Self::prepare_misc_replacement(old_misc, old_words, new_words)?),
			None => None
		};
		let prepared_underlays = match plan.underlays {
			Some((old_misc, old_words, new_words)) => match Self::prepare_misc_replacement(old_misc, old_words, new_words) {
				Ok(prepared) => Some(prepared),
				Err(why) => {
					if let Some(ov) = prepared_overlays {
						if ov.new_misc != UNUSED_ID as u32 {
							(dedup.misc_release)(ov.new_misc);
						}
					}
					return Err(why);
				}
			},
			None => None
		};

		let tree = self.tree as *mut u8;
		let unlinked = (tables.unlink)(tree, parent_node);
		if self.color(unlinked) != RED {
			(tables.rebalance)(tree, unlinked);
		}

		if let Some(prepared) = prepared_overlays {
			self.commit_misc_replacement(dedup, parent_node, layout.overlays, prepared);
		}
		if let Some(prepared) = prepared_underlays {
			self.commit_misc_replacement(dedup, parent_node, layout.underlays, prepared);
		}
		for &slot in &plan.extra_slots {
			let field = dedup.holder_layout.extra_appearances[slot];
			let ptr = parent_node.add(field) as *mut u32;
			if *ptr == dup_id {
				(dedup.retain)(survivor_id);
				*ptr = survivor_id;
				(dedup.release)(dup_id);
			}
		}

		self.insert(parent_node);
		Ok(true)
	}

	unsafe fn plan_parent_rebuilds(&self, dup_id: u32, survivor_id: u32, census: &OwnershipCensus) -> Result<Vec<ParentRebuildPlan>, String> {
		let mut parent_updates: BTreeMap<u32, ParentUpdate> = BTreeMap::new();
		for &entry in &census.parent_refs {
			match entry {
				ParentRef::Overlay { parent_id, .. } => {
					parent_updates.entry(parent_id).or_default().overlays = true;
				}
				ParentRef::Underlay { parent_id, .. } => {
					parent_updates.entry(parent_id).or_default().underlays = true;
				}
				ParentRef::Extra { parent_id, slot } => {
					parent_updates.entry(parent_id).or_default().extra_slots.push(slot);
				}
			}
		}
		let layout = self.layout();
		let mut plans = Vec::with_capacity(parent_updates.len());
		for (parent_id, update) in parent_updates {
			let Some(parent_node) = self.lookup(parent_id) else {
				continue;
			};
			let overlays = if update.overlays {
				let old_misc = *(parent_node.add(layout.overlays) as *const u32);
				let old_words = crate::runtime_tables::misc_words(old_misc)
					.ok_or_else(|| format!("could not read overlay misc entry {old_misc} on appearance {parent_id}"))?;
				let new_words: Vec<u32> = old_words.iter().map(|&word| if word == dup_id { survivor_id } else { word }).collect();
				Some((old_misc, old_words, new_words))
			} else {
				None
			};
			let underlays = if update.underlays {
				let old_misc = *(parent_node.add(layout.underlays) as *const u32);
				let old_words = crate::runtime_tables::misc_words(old_misc)
					.ok_or_else(|| format!("could not read underlay misc entry {old_misc} on appearance {parent_id}"))?;
				let new_words: Vec<u32> = old_words.iter().map(|&word| if word == dup_id { survivor_id } else { word }).collect();
				Some((old_misc, old_words, new_words))
			} else {
				None
			};
			plans.push(ParentRebuildPlan {
				parent_id,
				overlays,
				underlays,
				extra_slots: update.extra_slots
			});
		}
		Ok(plans)
	}

	unsafe fn check_merge_headroom(
		&self,
		holder_layout: HolderLayout,
		dup_id: u32,
		survivor_id: u32,
		census: &OwnershipCensus,
		plans: &[ParentRebuildPlan]
	) -> Result<(), String> {
		let Some(survivor_node) = self.lookup(survivor_id) else {
			return Err(format!(
				"appearance {survivor_id} disappeared before merging duplicate appearance {dup_id}"
			));
		};
		let survivor_refcount = self.node_refcount(survivor_node, holder_layout);
		let (turf_miscs, mut child_refcounts) = self.collect_turf_misc_headroom(census, holder_layout)?;
		for plan in plans {
			for list in [plan.overlays.as_ref(), plan.underlays.as_ref()].into_iter().flatten() {
				for &word in &list.2 {
					if word != UNUSED_ID as u32 && word != survivor_id && !child_refcounts.contains_key(&word) {
						let Some(node) = self.lookup(word) else {
							return Err(format!(
								"child appearance {word} in parent {} disappeared before merging {dup_id} into {survivor_id}",
								plan.parent_id
							));
						};
						child_refcounts.insert(word, self.node_refcount(node, holder_layout));
					}
				}
			}
		}
		if !has_full_merge_headroom(
			census.live_refcount,
			survivor_refcount,
			survivor_id,
			census,
			plans,
			&turf_miscs,
			&child_refcounts
		) {
			return Err(format!(
				"appearance {dup_id} now duplicates appearance {survivor_id}, keeping both IDs (reference count headroom exhausted)"
			));
		}
		Ok(())
	}

	unsafe fn merge_duplicate(
		&mut self,
		dedup: &DedupTables,
		dup_id: u32,
		survivor_id: u32,
		census: &OwnershipCensus,
		holders: &HolderTables
	) -> MergeOutcome {
		let plans = match self.plan_parent_rebuilds(dup_id, survivor_id, census) {
			Ok(plans) => plans,
			Err(why) => {
				return MergeOutcome {
					rebuilt_parents: vec![],
					dup_released: false,
					error: Some(format!(
						"could not rebuild parent appearance while merging {dup_id} into {survivor_id}: {why}"
					))
				};
			}
		};
		if let Err(why) = self.check_merge_headroom(dedup.holder_layout, dup_id, survivor_id, census, &plans) {
			return MergeOutcome {
				rebuilt_parents: vec![],
				dup_released: false,
				error: Some(why)
			};
		}

		(dedup.retain)(dup_id);

		let mut rebuilt_parents = Vec::with_capacity(plans.len());
		let mut parent_error: Option<String> = None;
		for plan in plans {
			let parent_id = plan.parent_id;
			match self.rebuild_parent(dedup, plan, dup_id, survivor_id) {
				Ok(true) => rebuilt_parents.push(parent_id),
				Ok(false) => {}
				Err(why) => {
					parent_error = Some(why);
					break;
				}
			}
		}

		if let Some(why) = parent_error {
			(dedup.release)(dup_id);
			self.refresh();
			return MergeOutcome {
				rebuilt_parents,
				dup_released: self.lookup(dup_id).is_none(),
				error: Some(format!(
					"could not rebuild parent appearance while merging {dup_id} into {survivor_id}: {why}"
				))
			};
		}

		let mut need_turf_gc = false;
		for owner in &census.direct_owners {
			match owner {
				DirectOwner::Obj(id) => set_appearance(dedup.set_appearance, TAG_OBJ, *id, survivor_id),
				DirectOwner::ObjCacheSlot { id, offset } => {
					if let Some(ptr) = holders.objs().and_then(|objs| objs.get(*id as usize)).copied().filter(|p| !p.is_null()) {
						let slot = ptr.add(*offset) as *mut u32;
						if *slot == dup_id {
							*slot = UNUSED_ID as u32;
							(dedup.release)(dup_id);
						}
					}
				}
				DirectOwner::Mob(id) => set_appearance(dedup.set_appearance, TAG_MOB, *id, survivor_id),
				DirectOwner::MobCacheSlot { id, offset } => {
					if let Some(ptr) = holders.mobs().and_then(|mobs| mobs.get(*id as usize)).copied().filter(|p| !p.is_null()) {
						let slot = ptr.add(*offset) as *mut u32;
						if *slot == dup_id {
							*slot = UNUSED_ID as u32;
							(dedup.release)(dup_id);
						}
					}
				}
				DirectOwner::Area(id) => set_appearance(dedup.set_appearance, TAG_AREA, *id, survivor_id),
				DirectOwner::Image(id) => set_appearance(dedup.set_appearance, TAG_IMAGE, *id, survivor_id),
				DirectOwner::TurfRecord { turfs, .. } => {
					for &turf_id in turfs {
						set_appearance(dedup.set_appearance, TAG_TURF, turf_id, survivor_id);
					}
					need_turf_gc = true;
				}
			}
		}
		for &type_id in &census.type_caches {
			if let Some(slot) = holders.type_cache_slot_mut(type_id) {
				(dedup.retain)(survivor_id);
				*slot = survivor_id;
				(dedup.release)(dup_id);
			}
		}
		if need_turf_gc {
			*(dedup.holders.turf_gc_last as *mut u32) = 0;
			(dedup.turf_gc)(1);
		}

		(dedup.release)(dup_id);
		self.refresh();
		if self.lookup(dup_id).is_some() {
			return MergeOutcome {
				rebuilt_parents,
				dup_released: false,
				error: Some(format!(
					"appearance {dup_id} remained live after redirecting owners to appearance {survivor_id}"
				))
			};
		}
		MergeOutcome {
			rebuilt_parents,
			dup_released: true,
			error: None
		}
	}

	unsafe fn census(
		&self,
		target_id: u32,
		holder_layout: HolderLayout,
		holders: &HolderTables,
		misc_words: impl Fn(u32) -> Option<Vec<u32>>
	) -> OwnershipCensus {
		let mut census = OwnershipCensus {
			appearance_id: target_id,
			live_refcount: 0,
			direct_owners: vec![],
			type_caches: vec![],
			parent_refs: vec![],
			blocked: None
		};
		let Some(target_node) = self.lookup(target_id) else {
			census.blocked = Some(CensusBlock::MissingAppearance);
			return census;
		};
		let live_refcount = self.node_refcount(target_node, holder_layout);
		census.live_refcount = live_refcount;
		if live_refcount == 0 {
			census.blocked = Some(CensusBlock::ZeroRefcount);
			return census;
		}
		let step_x = *(target_node.add(holder_layout.node_step_x) as *const u32);
		let step_y = *(target_node.add(holder_layout.node_step_y) as *const u32);
		let has_step = step_x != 0 || step_y != 0;

		if let Some(objs) = holders.objs() {
			for (id, &ptr) in objs.iter().enumerate() {
				if ptr.is_null() {
					continue;
				}
				for offset in holder_layout.obj_secondary {
					if *(ptr.add(offset) as *const u32) == target_id {
						census.direct_owners.push(DirectOwner::ObjCacheSlot { id: id as u32, offset });
					}
				}
				if *(ptr.add(holder_layout.obj_appearance) as *const u32) == target_id {
					if has_step {
						census.blocked.get_or_insert(CensusBlock::StepOffsetAppearance);
					} else {
						census.direct_owners.push(DirectOwner::Obj(id as u32));
					}
				}
			}
		}

		if let Some(mobs) = holders.mobs() {
			for (id, &ptr) in mobs.iter().enumerate() {
				if ptr.is_null() {
					continue;
				}
				for offset in holder_layout.mob_secondary {
					if *(ptr.add(offset) as *const u32) == target_id {
						census.direct_owners.push(DirectOwner::MobCacheSlot { id: id as u32, offset });
					}
				}
				if *(ptr.add(holder_layout.mob_appearance) as *const u32) == target_id {
					if has_step {
						census.blocked.get_or_insert(CensusBlock::StepOffsetAppearance);
					} else {
						census.direct_owners.push(DirectOwner::Mob(id as u32));
					}
				}
			}
		}

		if let Some(areas) = holders.areas() {
			for (id, &ptr) in areas.iter().enumerate() {
				if !ptr.is_null() && *(ptr.add(holder_layout.area_appearance) as *const u32) == target_id {
					census.direct_owners.push(DirectOwner::Area(id as u32));
				}
			}
		}

		if let Some(images) = holders.images() {
			for (id, &ptr) in images.iter().enumerate() {
				if !ptr.is_null() && *(ptr.add(holder_layout.image_appearance) as *const u32) == target_id {
					census.direct_owners.push(DirectOwner::Image(id as u32));
				}
			}
		}

		if let Some(records) = holders.turf_records() {
			let mut matching_records = Vec::new();
			for (record_id, &record) in records.iter().enumerate() {
				if record.is_null() {
					continue;
				}
				let misc_id = *(record.add(holder_layout.turf_record_misc) as *const u32);
				if misc_id != UNUSED_ID as u32 {
					match misc_words(misc_id) {
						Some(words) if words.contains(&target_id) => {
							census.blocked.get_or_insert(CensusBlock::TurfRecordMiscRef);
						}
						None => {
							census.blocked.get_or_insert(CensusBlock::UnreadableMiscEntry);
						}
						Some(_) => {}
					}
				}
				if *(record.add(holder_layout.turf_record_appearance) as *const u32) == target_id {
					if *record.add(holder_layout.turf_record_pinned) != 0 {
						census.blocked.get_or_insert(CensusBlock::PinnedTurfRecord);
					} else {
						matching_records.push((record_id as u32, misc_id));
					}
				}
			}
			if !matching_records.is_empty() {
				let record_set: HashSet<u32> = matching_records.iter().map(|&(id, _)| id).collect();
				let mut turfs_by_record: HashMap<u32, Vec<u32>> = HashMap::new();
				if let Some(indices) = holders.turf_indices() {
					for (turf_id, &record_id) in indices.iter().enumerate() {
						if record_set.contains(&record_id) {
							turfs_by_record.entry(record_id).or_default().push(turf_id as u32);
						}
					}
				}
				for (record_id, misc_id) in matching_records {
					let turfs = turfs_by_record.remove(&record_id).unwrap_or_default();
					census.direct_owners.push(DirectOwner::TurfRecord { record_id, turfs, misc_id });
				}
			}
		}

		if let Some(cache) = holders.type_cache() {
			for (type_id, &cached) in cache.iter().enumerate() {
				if cached == target_id {
					census.type_caches.push(type_id as u32);
				}
			}
		}

		let layout = self.layout();
		for node in self.live() {
			let parent_id = self.node_id(node);
			if parent_id == UNUSED_ID as u32 || self.node_refcount(node, holder_layout) == 0 {
				continue;
			}
			for (is_overlay, field) in [(true, layout.overlays), (false, layout.underlays)] {
				let misc_id = *(node.add(field) as *const u32);
				if misc_id == UNUSED_ID as u32 {
					continue;
				}
				match misc_words(misc_id) {
					Some(words) => {
						let count = words.iter().filter(|&&word| word == target_id).count();
						if count > 0 {
							if parent_id == target_id {
								census.blocked.get_or_insert(CensusBlock::SelfReference);
							} else if is_overlay {
								census.parent_refs.push(ParentRef::Overlay { parent_id, count });
							} else {
								census.parent_refs.push(ParentRef::Underlay { parent_id, count });
							}
						}
					}
					None => {
						census.blocked.get_or_insert(CensusBlock::UnreadableMiscEntry);
					}
				}
			}
			for (slot, &field) in holder_layout.extra_appearances.iter().enumerate() {
				if *(node.add(field) as *const u32) == target_id {
					if parent_id == target_id {
						census.blocked.get_or_insert(CensusBlock::SelfReference);
					} else {
						census.parent_refs.push(ParentRef::Extra { parent_id, slot });
					}
				}
			}
		}

		let accounted = census.accounted_refs();
		if census.blocked.is_none() && accounted != live_refcount as usize {
			census.blocked = Some(CensusBlock::UnaccountedRefs { live_refcount, accounted });
		}
		census
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DirectOwner {
	Obj(u32),
	ObjCacheSlot {
		id: u32,
		offset: usize
	},
	Mob(u32),
	MobCacheSlot {
		id: u32,
		offset: usize
	},
	Area(u32),
	Image(u32),
	TurfRecord {
		#[allow(dead_code)]
		record_id: u32,
		turfs: Vec<u32>,
		misc_id: u32
	}
}

#[derive(Default)]
struct ParentUpdate {
	overlays: bool,
	underlays: bool,
	extra_slots: Vec<usize>
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParentRef {
	Overlay { parent_id: u32, count: usize },
	Underlay { parent_id: u32, count: usize },
	Extra { parent_id: u32, slot: usize }
}

impl ParentRef {
	const fn ref_count(self) -> usize {
		match self {
			Self::Overlay { count, .. } | Self::Underlay { count, .. } => count,
			Self::Extra { .. } => 1
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CensusBlock {
	MissingAppearance,
	ZeroRefcount,
	StepOffsetAppearance,
	PinnedTurfRecord,
	TurfRecordMiscRef,
	SelfReference,
	UnreadableMiscEntry,
	MiscInternUnavailable,
	UnaccountedRefs { live_refcount: u32, accounted: usize }
}

struct OwnershipCensus {
	appearance_id: u32,
	live_refcount: u32,
	direct_owners: Vec<DirectOwner>,
	type_caches: Vec<u32>,
	parent_refs: Vec<ParentRef>,
	blocked: Option<CensusBlock>
}

impl OwnershipCensus {
	fn accounted_refs(&self) -> usize {
		let parent_total: usize = self.parent_refs.iter().map(|entry| entry.ref_count()).sum();
		self.direct_owners.len() + self.type_caches.len() + parent_total
	}

	const fn is_movable(&self) -> bool {
		self.blocked.is_none()
	}
}

struct HolderTables {
	obj_count: *const u32,
	obj_table: *const *const *mut u8,
	mob_count: *const u32,
	mob_table: *const *const *mut u8,
	area_count: *const u32,
	area_table: *const *const *mut u8,
	image_count: *const u32,
	image_table: *const *const *mut u8,
	turf_count: *const u32,
	turf_indices: *const *const u32,
	turf_records: *const *const *mut u8,
	turf_record_count: *const u32,
	type_count: *const u32,
	type_cache: *const *mut u32
}

impl HolderTables {
	const fn from_globals(globals: HolderGlobals) -> Self {
		Self {
			obj_count: globals.obj_count as *const u32,
			obj_table: globals.obj_table as *const *const *mut u8,
			mob_count: globals.mob_count as *const u32,
			mob_table: globals.mob_table as *const *const *mut u8,
			area_count: globals.area_count as *const u32,
			area_table: globals.area_table as *const *const *mut u8,
			image_count: globals.image_count as *const u32,
			image_table: globals.image_table as *const *const *mut u8,
			turf_count: globals.turf_count as *const u32,
			turf_indices: globals.turf_indices as *const *const u32,
			turf_records: globals.turf_records as *const *const *mut u8,
			turf_record_count: globals.turf_record_count as *const u32,
			type_count: globals.type_count as *const u32,
			type_cache: globals.type_cache as *const *mut u32
		}
	}

	const unsafe fn ptr_slice<'a>(count_ptr: *const u32, table_ptr: *const *const *mut u8) -> Option<&'a [*mut u8]> {
		if count_ptr.is_null() || table_ptr.is_null() {
			return None;
		}
		let count = *count_ptr as usize;
		let table = *table_ptr;
		if count == 0 || table.is_null() {
			return None;
		}
		Some(std::slice::from_raw_parts(table, count))
	}

	const unsafe fn u32_slice<'a>(count_ptr: *const u32, table_ptr: *const *const u32) -> Option<&'a [u32]> {
		if count_ptr.is_null() || table_ptr.is_null() {
			return None;
		}
		let count = *count_ptr as usize;
		let table = *table_ptr;
		if count == 0 || table.is_null() {
			return None;
		}
		Some(std::slice::from_raw_parts(table, count))
	}

	const unsafe fn objs(&self) -> Option<&[*mut u8]> {
		Self::ptr_slice(self.obj_count, self.obj_table)
	}

	const unsafe fn mobs(&self) -> Option<&[*mut u8]> {
		Self::ptr_slice(self.mob_count, self.mob_table)
	}

	const unsafe fn areas(&self) -> Option<&[*mut u8]> {
		Self::ptr_slice(self.area_count, self.area_table)
	}

	const unsafe fn images(&self) -> Option<&[*mut u8]> {
		Self::ptr_slice(self.image_count, self.image_table)
	}

	const unsafe fn turf_indices(&self) -> Option<&[u32]> {
		Self::u32_slice(self.turf_count, self.turf_indices)
	}

	const unsafe fn turf_records(&self) -> Option<&[*mut u8]> {
		Self::ptr_slice(self.turf_record_count, self.turf_records)
	}

	const unsafe fn type_cache(&self) -> Option<&[u32]> {
		Self::u32_slice(self.type_count, self.type_cache as *const *const u32)
	}

	const unsafe fn type_cache_slot_mut(&self, type_id: u32) -> Option<*mut u32> {
		if self.type_count.is_null() || self.type_cache.is_null() {
			return None;
		}
		let count = *self.type_count;
		let table = *self.type_cache;
		if type_id >= count || table.is_null() {
			return None;
		}
		Some(table.add(type_id as usize))
	}
}

struct TurfMiscHeadroom {
	misc_id: u32,
	misc_refcount: u32,
	turf_count: usize,
	words: Vec<u32>
}

struct PreparedMiscList {
	old_misc: u32,
	new_misc: u32,
	old_words: Vec<u32>,
	new_words: Vec<u32>
}

struct ParentRebuildPlan {
	parent_id: u32,
	overlays: Option<(u32, Vec<u32>, Vec<u32>)>,
	underlays: Option<(u32, Vec<u32>, Vec<u32>)>,
	extra_slots: Vec<usize>
}

struct MergeOutcome {
	rebuilt_parents: Vec<u32>,
	dup_released: bool,
	error: Option<String>
}

fn check_turf_misc_headroom(
	turf_miscs: &[TurfMiscHeadroom],
	parent_misc_adds: &HashMap<&[u32], u32>,
	survivor_id: u32,
	survivor_refcount: &mut u32,
	child_refcounts: &HashMap<u32, u32>
) -> bool {
	let mut misc_adds: HashMap<u32, (u32, u32)> = HashMap::new();
	let mut child_adds: HashMap<u32, u32> = HashMap::new();
	for tm in turf_miscs {
		let Ok(turf_add) = u32::try_from(tm.turf_count) else {
			return false;
		};
		let entry = misc_adds
			.entry(tm.misc_id)
			.or_insert_with(|| (tm.misc_refcount, parent_misc_adds.get(tm.words.as_slice()).copied().unwrap_or(0)));
		let Some(next_misc_add) = entry.1.checked_add(turf_add) else {
			return false;
		};
		if entry.0.checked_add(next_misc_add).is_none() {
			return false;
		}
		entry.1 = next_misc_add;
		for &word in &tm.words {
			if word == UNUSED_ID as u32 {
				continue;
			}
			if word == survivor_id {
				let Some(next) = survivor_refcount.checked_add(turf_add) else {
					return false;
				};
				*survivor_refcount = next;
			} else {
				let child_entry = child_adds.entry(word).or_default();
				let Some(next) = child_entry.checked_add(turf_add) else {
					return false;
				};
				*child_entry = next;
			}
		}
	}
	for (word, add) in child_adds {
		let Some(&base) = child_refcounts.get(&word) else {
			return false;
		};
		if base.checked_add(add).is_none() {
			return false;
		}
	}
	true
}

fn direct_survivor_peak_add(census: &OwnershipCensus) -> Option<u32> {
	let mut add: u32 = 0;
	for owner in &census.direct_owners {
		let delta = match owner {
			DirectOwner::Obj(_) | DirectOwner::Mob(_) | DirectOwner::Area(_) | DirectOwner::Image(_) => 1usize,
			DirectOwner::ObjCacheSlot { .. } | DirectOwner::MobCacheSlot { .. } => 0usize,
			DirectOwner::TurfRecord { turfs, .. } => turfs.len()
		};
		add = add.checked_add(u32::try_from(delta).ok()?)?;
	}
	add.checked_add(u32::try_from(census.type_caches.len()).ok()?)
}

fn has_full_merge_headroom(
	dup_refcount: u32,
	survivor_refcount: u32,
	survivor_id: u32,
	census: &OwnershipCensus,
	plans: &[ParentRebuildPlan],
	turf_miscs: &[TurfMiscHeadroom],
	child_refcounts: &HashMap<u32, u32>
) -> bool {
	if dup_refcount.checked_add(1).is_none() {
		return false;
	}
	let mut cur_survivor = survivor_refcount;
	let mut parent_misc_adds: HashMap<&[u32], u32> = HashMap::new();
	for plan in plans {
		let mut counts: HashMap<u32, u32> = HashMap::new();
		let mut old_survivor: usize = 0;
		let mut new_survivor: usize = 0;
		for list in [plan.overlays.as_ref(), plan.underlays.as_ref()].into_iter().flatten() {
			if !list.2.is_empty() {
				let misc_entry = parent_misc_adds.entry(list.2.as_slice()).or_default();
				let Some(next) = misc_entry.checked_add(1) else {
					return false;
				};
				*misc_entry = next;
			}
			for &word in &list.2 {
				if word != UNUSED_ID as u32 {
					let entry = counts.entry(word).or_default();
					let Some(next) = entry.checked_add(1) else {
						return false;
					};
					*entry = next;
				}
			}
			old_survivor += list.1.iter().filter(|&&w| w == survivor_id).count();
			new_survivor += list.2.iter().filter(|&&w| w == survivor_id).count();
		}
		for (word, add) in counts {
			if word == survivor_id {
				if cur_survivor.checked_add(add).is_none() {
					return false;
				}
			} else {
				let Some(&base) = child_refcounts.get(&word) else {
					return false;
				};
				if base.checked_add(add).is_none() {
					return false;
				}
			}
		}
		let net_add = new_survivor.saturating_sub(old_survivor);
		let Ok(net_add) = u32::try_from(net_add) else {
			return false;
		};
		let Some(next) = cur_survivor.checked_add(net_add) else {
			return false;
		};
		cur_survivor = next;
		let Ok(extra) = u32::try_from(plan.extra_slots.len()) else {
			return false;
		};
		let Some(next) = cur_survivor.checked_add(extra) else {
			return false;
		};
		cur_survivor = next;
	}
	let Some(next) = direct_survivor_peak_add(census).and_then(|delta| cur_survivor.checked_add(delta)) else {
		return false;
	};
	cur_survivor = next;
	check_turf_misc_headroom(turf_miscs, &parent_misc_adds, survivor_id, &mut cur_survivor, child_refcounts)
}

fn choose_survivor(class: &[u32], changed: &HashSet<u32>, unmovable: &HashSet<u32>) -> u32 {
	if let Some(&resident) = class.iter().find(|id| !changed.contains(id)) {
		return resident;
	}
	if let Some(&pinned) = class.iter().find(|id| unmovable.contains(id)) {
		return pinned;
	}
	class[0]
}

fn duplicate_warning(id: u32, other_id: u32, census: &OwnershipCensus) -> String {
	match census.blocked {
		Some(CensusBlock::UnaccountedRefs { live_refcount, accounted }) => format!(
			"appearance {} now duplicates appearance {}, keeping both IDs ({accounted} of {live_refcount} references accounted for)",
			census.appearance_id, other_id
		),
		Some(CensusBlock::StepOffsetAppearance) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (uses step offset appearance slots)")
		}
		Some(CensusBlock::PinnedTurfRecord) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (held by a pinned turf record)")
		}
		Some(CensusBlock::TurfRecordMiscRef) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (referenced by a turf overlay list)")
		}
		Some(CensusBlock::SelfReference) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (self-referencing appearance)")
		}
		Some(CensusBlock::UnreadableMiscEntry) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (unreadable overlay or underlay list)")
		}
		Some(CensusBlock::MiscInternUnavailable) => {
			format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs (misc interning is unavailable)")
		}
		Some(CensusBlock::MissingAppearance | CensusBlock::ZeroRefcount) => format!(
			"appearance {id} now duplicates appearance {other_id}, keeping both IDs (live reference count is {})",
			census.live_refcount
		),
		None => format!("appearance {id} now duplicates appearance {other_id}, keeping both IDs with their existing client appearances")
	}
}

pub unsafe fn resend(appearances: &[u32]) -> Result<usize, String> {
	let tables = tables()?;
	if appearances.is_empty() {
		return Ok(0);
	}
	unsafe {
		let count = *(tables.connection_count as *const u16) as u32;
		let connections = *(tables.connections as *const *const *mut u8);
		let mut reached = 0;
		for connection in 0..count {
			if connections.is_null() || (*connections.add(connection as usize)).is_null() {
				continue;
			}
			for &id in appearances {
				send(tables.send, connection, id);
			}
			reached += 1;
		}
		Ok(reached)
	}
}

#[cfg(windows)]
unsafe fn set_appearance(function: usize, tag: u32, object_id: u32, appearance_id: u32) {
	let setter: extern "cdecl" fn(u32, u32, u32) = std::mem::transmute(function);
	setter(tag, object_id, appearance_id);
}

#[cfg(unix)]
unsafe fn set_appearance(function: usize, tag: u32, object_id: u32, appearance_id: u32) {
	std::arch::asm!(
		"mov edi, esp",
		"and esp, -16",
		"call {function}",
		"mov esp, edi",
		function = in(reg) function,
		out("edi") _,
		inout("eax") tag => _,
		inout("edx") object_id => _,
		inout("ecx") appearance_id => _,
		clobber_abi("C"),
	);
}

#[cfg(windows)]
unsafe fn send(function: usize, connection: u32, appearance: u32) {
	let send: extern "cdecl" fn(u32, u32, i32) = std::mem::transmute(function);
	send(connection, appearance, 1);
}

#[cfg(unix)]
unsafe fn send(function: usize, connection: u32, appearance: u32) {
	std::arch::asm!(
		"mov edi, esp",
		"and esp, -16",
		"call {function}",
		"mov esp, edi",
		function = in(reg) function,
		out("edi") _,
		inout("eax") connection => _,
		inout("edx") appearance => _,
		inout("ecx") 1u32 => _,
		clobber_abi("C"),
	);
}

#[cfg(test)]
mod tests {
	use byond_scan::AddressRange;

	use super::*;

	const CODE_START: usize = 0x1000;
	const RDATA_START: usize = 0x2000;
	const DATA_START: usize = 0x3000;
	const SEND_ADDR: usize = CODE_START + 0x10;
	const COMPARE_ADDR: usize = CODE_START + 0x20;
	const UNLINK_ADDR: usize = CODE_START + 0x30;
	const REBALANCE_ADDR: usize = CODE_START + 0x40;
	const BOUNDS_ADDR: usize = CODE_START + 0x50;
	const RETAIN_ADDR: usize = CODE_START + 0x60;
	const RELEASE_ADDR: usize = CODE_START + 0x70;
	const SET_APPEARANCE_ADDR: usize = CODE_START + 0x80;
	const TURF_SET_ADDR: usize = CODE_START + 0x90;
	const TURF_GC_ADDR: usize = CODE_START + 0xA0;
	const MISC_RELEASE_ADDR: usize = CODE_START + 0xB0;
	const MANAGER_GLOBAL_ADDR: usize = DATA_START + 0x10;
	const CONNECTION_COUNT_ADDR: usize = DATA_START + 0x20;
	const CONNECTIONS_ADDR: usize = DATA_START + 0x30;
	const OBJ_COUNT_ADDR: usize = DATA_START + 0x40;
	const OBJ_TABLE_ADDR: usize = DATA_START + 0x44;
	const MOB_COUNT_ADDR: usize = DATA_START + 0x48;
	const MOB_TABLE_ADDR: usize = DATA_START + 0x4C;
	const AREA_COUNT_ADDR: usize = DATA_START + 0x50;
	const AREA_TABLE_ADDR: usize = DATA_START + 0x54;
	const IMAGE_COUNT_ADDR: usize = DATA_START + 0x58;
	const IMAGE_TABLE_ADDR: usize = DATA_START + 0x5C;
	const TURF_COUNT_ADDR: usize = DATA_START + 0x60;
	const TURF_INDICES_ADDR: usize = DATA_START + 0x64;
	const TURF_RECORDS_ADDR: usize = DATA_START + 0x68;
	const TURF_RECORD_COUNT_ADDR: usize = DATA_START + 0x6C;
	const TURF_GC_LAST_ADDR: usize = DATA_START + 0x70;
	const TYPE_COUNT_ADDR: usize = DATA_START + 0x74;
	const TYPE_CACHE_ADDR: usize = DATA_START + 0x78;

	const fn valid_holders() -> HolderGlobals {
		HolderGlobals {
			obj_count: OBJ_COUNT_ADDR,
			obj_table: OBJ_TABLE_ADDR,
			mob_count: MOB_COUNT_ADDR,
			mob_table: MOB_TABLE_ADDR,
			area_count: AREA_COUNT_ADDR,
			area_table: AREA_TABLE_ADDR,
			image_count: IMAGE_COUNT_ADDR,
			image_table: IMAGE_TABLE_ADDR,
			turf_count: TURF_COUNT_ADDR,
			turf_indices: TURF_INDICES_ADDR,
			turf_records: TURF_RECORDS_ADDR,
			turf_record_count: TURF_RECORD_COUNT_ADDR,
			turf_gc_last: TURF_GC_LAST_ADDR,
			type_count: TYPE_COUNT_ADDR,
			type_cache: TYPE_CACHE_ADDR
		}
	}

	#[repr(align(4))]
	struct Aligned<const N: usize>([u8; N]);

	impl<const N: usize> Aligned<N> {
		const fn zeroed() -> Self {
			Self([0; N])
		}

		const fn as_mut_ptr(&mut self) -> *mut u8 {
			self.0.as_mut_ptr()
		}
	}

	fn synthetic_module(image: Vec<u8>) -> Module {
		static EXEC: [AddressRange; 1] = [AddressRange::new(CODE_START, 0x1000)];
		static WRITABLE: [AddressRange; 1] = [AddressRange::new(DATA_START, 0x1000)];
		Module::from_parts_with_ranges(0, CODE_START, Box::leak(image.into_boxed_slice()), &EXEC, &WRITABLE)
	}

	const fn valid_core(layout: AppearanceLayout) -> ResolvedCore {
		ResolvedCore {
			manager_global: MANAGER_GLOBAL_ADDR,
			connection_count: CONNECTION_COUNT_ADDR,
			connections: CONNECTIONS_ADDR,
			send: SEND_ADDR,
			compare: COMPARE_ADDR,
			unlink: UNLINK_ADDR,
			rebalance: REBALANCE_ADDR,
			bounds: BOUNDS_ADDR,
			layout
		}
	}

	const fn valid_dedup(platform: Platform, build: u32) -> ResolvedDedup {
		ResolvedDedup {
			holders: valid_holders(),
			retain: RETAIN_ADDR,
			release: RELEASE_ADDR,
			set_appearance: SET_APPEARANCE_ADDR,
			turf_set: TURF_SET_ADDR,
			turf_gc: TURF_GC_ADDR,
			misc_release: MISC_RELEASE_ADDR,
			holder_layout: HolderLayout::expected(platform, build)
		}
	}

	fn validate_all(module: &Module, core: &ResolvedCore, dedup: &ResolvedDedup, platform: Platform, build: u32) -> Result<(), String> {
		validate_core_symbols(module, core, build)?;
		validate_dedup_symbols(module, core, dedup, platform, build)
	}

	#[cfg(unix)]
	extern "C" fn compare_by_id(a: *const u8, b: *const u8) -> i32 {
		unsafe {
			let a_id = *(a.add(ID) as *const u32) as i32;
			let b_id = *(b.add(ID) as *const u32) as i32;
			a_id - b_id
		}
	}

	#[cfg(windows)]
	extern "thiscall" fn compare_by_id(a: *const u8, b: *const u8) -> i32 {
		unsafe {
			let a_id = *(a.add(ID) as *const u32) as i32;
			let b_id = *(b.add(ID) as *const u32) as i32;
			a_id - b_id
		}
	}

	#[cfg(unix)]
	extern "C" fn dummy_tree_fn(_tree: *mut u8, node: *mut u8) -> *mut u8 {
		node
	}

	#[cfg(windows)]
	extern "thiscall" fn dummy_tree_fn(_tree: *mut u8, node: *mut u8) -> *mut u8 {
		node
	}

	#[cfg(unix)]
	extern "C" fn dummy_bounds(_node: *mut u8) {}

	#[cfg(windows)]
	extern "thiscall" fn dummy_bounds(_node: *mut u8) {}

	#[cfg(unix)]
	extern "C" fn dummy_ref_fn(_id: u32) {}

	#[cfg(windows)]
	extern "cdecl" fn dummy_ref_fn(_id: u32) {}

	#[cfg(unix)]
	extern "C" fn dummy_turf_gc(_force: u8) {}

	#[cfg(windows)]
	extern "cdecl" fn dummy_turf_gc(_force: u8) {}

	fn synthetic_tables(manager_global: *mut *mut u8, layout: AppearanceLayout, holder_layout: HolderLayout) -> Tables {
		Tables {
			manager_global: manager_global as usize,
			connection_count: 1,
			connections: 1,
			send: 1,
			compare: compare_by_id,
			unlink: dummy_tree_fn,
			rebalance: dummy_tree_fn,
			bounds: dummy_bounds,
			layout,
			dedup: Ok(DedupTables {
				holders: valid_holders(),
				retain: dummy_ref_fn,
				release: dummy_ref_fn,
				set_appearance: 1,
				turf_gc: dummy_turf_gc,
				misc_release: dummy_ref_fn,
				holder_layout
			})
		}
	}

	#[test]
	fn valid_layouts_pass_for_515_516_and_newer_builds() {
		let module = synthetic_module(vec![0x90; 0x3000]);
		for platform in [Platform::Linux, Platform::Windows] {
			for build in [
				builds::FIRST_515,
				1647,
				builds::FIRST_516,
				builds::NEWEST_CHECKED,
				builds::NEWEST_CHECKED + 100
			] {
				let core = valid_core(AppearanceLayout::expected(build));
				let dedup = valid_dedup(platform, build);
				assert_eq!(validate_all(&module, &core, &dedup, platform, build), Ok(()));
			}
		}
	}

	#[test]
	fn shifted_node_and_payload_offsets_are_rejected() {
		let platform = Platform::Linux;
		let build = builds::NEWEST_CHECKED;
		let mut shifted_icon = AppearanceLayout::expected(build);
		shifted_icon.icon += 4;
		assert!(shifted_icon.validate(build).unwrap_err().contains("icon"));

		let mut shifted_overlays = AppearanceLayout::expected(build);
		shifted_overlays.overlays += 0x20;
		assert!(shifted_overlays.validate(build).unwrap_err().contains("overlays"));

		let mut shifted_underlays = AppearanceLayout::expected(build);
		shifted_underlays.underlays += 0x20;
		assert!(shifted_underlays.validate(build).unwrap_err().contains("underlays"));

		let mut shifted_id = AppearanceLayout::expected(build);
		shifted_id.id += 0x10;
		assert!(shifted_id.validate(build).unwrap_err().contains("node ID"));

		let mut shifted_color = AppearanceLayout::expected(build);
		shifted_color.color += 4;
		assert!(shifted_color.validate(build).unwrap_err().contains("node color"));

		let core_layout = AppearanceLayout::expected(build);
		let mut shifted_refcount = HolderLayout::expected(platform, build);
		shifted_refcount.refcount += 4;
		assert!(shifted_refcount
			.validate(&core_layout, platform, build)
			.unwrap_err()
			.contains("node refcount"));

		let mut shifted_extra = HolderLayout::expected(platform, build);
		shifted_extra.extra_appearances[1] += 4;
		assert!(shifted_extra
			.validate(&core_layout, platform, build)
			.unwrap_err()
			.contains("extra appearance"));

		let mut wrong_series_pointers = AppearanceLayout::expected(builds::FIRST_515);
		assert!(wrong_series_pointers.validate(build).unwrap_err().contains("mouse pointers"));

		wrong_series_pointers = AppearanceLayout::expected(builds::FIRST_516);
		assert!(wrong_series_pointers.validate(builds::FIRST_515).unwrap_err().contains("mouse pointers"));

		let wrong_platform_refcount = HolderLayout::expected(Platform::Windows, build);
		assert!(wrong_platform_refcount
			.validate(&core_layout, Platform::Linux, build)
			.unwrap_err()
			.contains("node refcount"));
	}

	#[test]
	fn shifted_holder_and_step_offsets_are_rejected() {
		let platform = Platform::Linux;
		let build = builds::NEWEST_CHECKED;
		let module = synthetic_module(vec![0x90; 0x3000]);
		let core = valid_core(AppearanceLayout::expected(build));
		let mutators: [(&str, fn(&mut HolderLayout)); 13] = [
			("obj appearance", |h| h.obj_appearance += 4),
			("obj secondary appearance 0", |h| h.obj_secondary[0] += 4),
			("obj secondary appearance 1", |h| h.obj_secondary[1] += 4),
			("mob appearance", |h| h.mob_appearance += 4),
			("mob secondary appearance 0", |h| h.mob_secondary[0] += 4),
			("mob secondary appearance 1", |h| h.mob_secondary[1] += 4),
			("area appearance", |h| h.area_appearance += 4),
			("image appearance", |h| h.image_appearance += 4),
			("turf record appearance", |h| h.turf_record_appearance += 4),
			("turf record misc", |h| h.turf_record_misc += 4),
			("turf record pinned", |h| h.turf_record_pinned += 1),
			("node step_x", |h| h.node_step_x += 4),
			("node step_y", |h| h.node_step_y += 4)
		];
		for (label, mutate) in mutators {
			let mut dedup = valid_dedup(platform, build);
			mutate(&mut dedup.holder_layout);
			let err = validate_dedup_symbols(&module, &core, &dedup, platform, build).unwrap_err();
			assert!(err.contains(label) || err.contains("overlaps"), "{label}: {err}");
		}
	}

	#[test]
	fn invalid_dedup_keeps_core_resource_reload_available() {
		let platform = Platform::Linux;
		let build = builds::NEWEST_CHECKED + 250;
		let module = synthetic_module(vec![0x90; 0x3000]);
		let core = valid_core(AppearanceLayout::expected(build));
		assert_eq!(validate_core_symbols(&module, &core, build), Ok(()));

		let mut bad_dedup = valid_dedup(platform, build);
		bad_dedup.retain = RDATA_START;
		let dedup_res = validate_dedup_symbols(&module, &core, &bad_dedup, platform, build).map(|()| bad_dedup);
		assert!(dedup_res.as_ref().err().unwrap().contains("not in an executable section"));

		let tables = unsafe { build_tables(core, dedup_res) };
		assert!(tables.dedup.is_err());
		assert_eq!(tables.layout, AppearanceLayout::expected(build));
	}

	#[test]
	fn swapped_links_are_rejected() {
		let build = builds::NEWEST_CHECKED;
		let mut swapped_children = AppearanceLayout::expected(build);
		std::mem::swap(&mut swapped_children.left, &mut swapped_children.right);
		assert!(swapped_children.validate(build).unwrap_err().contains("left link"));

		let mut swapped_threads = AppearanceLayout::expected(build);
		std::mem::swap(&mut swapped_threads.larger, &mut swapped_threads.smaller);
		assert!(swapped_threads.validate(build).unwrap_err().contains("larger link"));
	}

	#[test]
	fn wrong_pointer_stride_and_data_offset_are_rejected() {
		let build = builds::NEWEST_CHECKED;
		let mut bad_stride = AppearanceLayout::expected(build);
		bad_stride.pointers[1] = PointerField { tag: 0x80, data: 0x84 };
		bad_stride.pointers[2] = PointerField { tag: 0x88, data: 0x8C };
		assert!(bad_stride.validate(build).unwrap_err().contains("by 8 bytes"));

		let mut bad_data = AppearanceLayout::expected(build);
		bad_data.pointers[2].data += 4;
		assert!(bad_data.validate(build).unwrap_err().contains("by 4 bytes"));
	}

	#[test]
	fn overlapping_and_unaligned_fields_are_rejected() {
		let build = builds::NEWEST_CHECKED;
		let mut overlapping = AppearanceLayout::expected(build);
		overlapping.overlays = overlapping.icon;
		assert!(overlapping.validate(build).unwrap_err().contains("overlaps"));

		let mut unaligned = AppearanceLayout::expected(build);
		unaligned.icon += 1;
		assert!(unaligned.validate(build).unwrap_err().contains("aligned"));

		let mut overlapping_manager = AppearanceLayout::expected(build);
		overlapping_manager.manager_table = overlapping_manager.manager_tree + 8;
		assert!(overlapping_manager.validate(build).unwrap_err().contains("overlaps"));
	}

	#[test]
	fn mismatched_manager_fields_are_rejected() {
		let build = builds::NEWEST_CHECKED;
		let mut bad_tree = AppearanceLayout::expected(build);
		bad_tree.manager_tree = 0x18;
		assert!(bad_tree.validate(build).unwrap_err().contains("manager tree"));

		let mut bad_table = AppearanceLayout::expected(build);
		bad_table.manager_table = 0x48;
		assert!(bad_table.validate(build).unwrap_err().contains("manager table"));

		let mut bad_capacity = AppearanceLayout::expected(build);
		bad_capacity.manager_capacity = 0x48;
		assert!(bad_capacity.validate(build).unwrap_err().contains("manager capacity"));
	}

	#[test]
	fn duplicate_or_null_unlink_and_rebalance_are_rejected() {
		let platform = Platform::Linux;
		let build = builds::NEWEST_CHECKED;
		let module = synthetic_module(vec![0x90; 0x3000]);
		let mut dup = valid_core(AppearanceLayout::expected(build));
		dup.rebalance = dup.unlink;
		assert!(validate_core_symbols(&module, &dup, build).unwrap_err().contains("distinguish"));

		let core = valid_core(AppearanceLayout::expected(build));
		let mut dup_ref = valid_dedup(platform, build);
		dup_ref.release = dup_ref.retain;
		assert!(validate_dedup_symbols(&module, &core, &dup_ref, platform, build)
			.unwrap_err()
			.contains("distinguish"));

		let mut dup_any = valid_core(AppearanceLayout::expected(build));
		dup_any.bounds = dup_any.send;
		assert!(validate_core_symbols(&module, &dup_any, build).unwrap_err().contains("same address"));

		let mut null_unlink = valid_core(AppearanceLayout::expected(build));
		null_unlink.unlink = 0;
		assert!(validate_core_symbols(&module, &null_unlink, build).unwrap_err().contains("null"));

		let mut null_rebalance = valid_core(AppearanceLayout::expected(build));
		null_rebalance.rebalance = 0;
		assert!(validate_core_symbols(&module, &null_rebalance, build).unwrap_err().contains("null"));
	}

	#[test]
	fn non_executable_callable_symbols_are_rejected() {
		let platform = Platform::Windows;
		let build = builds::NEWEST_CHECKED;
		let mut image = vec![0x90; 0x3000];
		let win_rebalance_bytes = [
			0x55, 0x8B, 0xEC, 0x6A, 0xFF, 0x68, 0x00, 0x00, 0x00, 0x00, 0x64, 0xA1, 0x00, 0x00, 0x00, 0x00, 0x50, 0x51, 0x53, 0x56, 0x57, 0xA1, 0x00,
			0x00, 0x00, 0x00, 0x33, 0xC5, 0x50, 0x8D, 0x45, 0xF4, 0x64, 0xA3, 0x00, 0x00, 0x00, 0x00, 0x8B, 0xD9, 0x8B, 0x43, 0x1C, 0x85, 0xC0, 0x75,
			0x29, 0x68, 0xF0, 0x00, 0x00, 0x00
		];
		let rdata_off = RDATA_START - CODE_START;
		image[rdata_off..rdata_off + win_rebalance_bytes.len()].copy_from_slice(&win_rebalance_bytes);
		let module = synthetic_module(image);
		let matched_in_rdata = registry::resolve(&module, Platform::Windows, (516, build), "appearance_tree_rebalance").unwrap();
		assert_eq!(matched_in_rdata, RDATA_START);

		let mut in_rdata = valid_core(AppearanceLayout::expected(build));
		in_rdata.rebalance = matched_in_rdata;
		assert!(validate_core_symbols(&module, &in_rdata, build)
			.unwrap_err()
			.contains("not in an executable section"));

		for mutate in [
			|r: &mut ResolvedCore| r.send = RDATA_START,
			|r: &mut ResolvedCore| r.compare = RDATA_START,
			|r: &mut ResolvedCore| r.unlink = RDATA_START,
			|r: &mut ResolvedCore| r.bounds = RDATA_START
		] {
			let mut bad = valid_core(AppearanceLayout::expected(build));
			mutate(&mut bad);
			assert!(validate_core_symbols(&module, &bad, build)
				.unwrap_err()
				.contains("not in an executable section"));
		}

		let core = valid_core(AppearanceLayout::expected(build));
		for mutate in [
			|r: &mut ResolvedDedup| r.retain = RDATA_START,
			|r: &mut ResolvedDedup| r.release = RDATA_START,
			|r: &mut ResolvedDedup| r.set_appearance = RDATA_START,
			|r: &mut ResolvedDedup| r.turf_set = RDATA_START,
			|r: &mut ResolvedDedup| r.turf_gc = RDATA_START,
			|r: &mut ResolvedDedup| r.misc_release = RDATA_START
		] {
			let mut bad = valid_dedup(platform, build);
			mutate(&mut bad);
			assert!(validate_dedup_symbols(&module, &core, &bad, platform, build)
				.unwrap_err()
				.contains("not in an executable section"));
		}
	}

	#[test]
	fn non_executable_layout_recipe_is_rejected() {
		let build = builds::NEWEST_CHECKED;
		let win_pointers_bytes = [
			0x0F, 0xBE, 0x47, 0x52, 0x0F, 0xBE, 0x56, 0x52, 0x2B, 0xD0, 0x0F, 0x85, 0x00, 0x00, 0x00, 0x00, 0x0F, 0xBE, 0x47, 0x53, 0x0F, 0xBE, 0x56,
			0x53, 0x2B, 0xD0, 0x0F, 0x85, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x76, 0x7C, 0xFF, 0x76, 0x78
		];

		let win_refcount_bytes = [
			0xA1, 0x00, 0x00, 0x00, 0x00, 0x3B, 0x70, 0x44, 0x73, 0xDF, 0x8B, 0x40, 0x40, 0x8B, 0x34, 0xB0, 0x85, 0xF6, 0x74, 0xD5, 0x8B, 0x8E, 0xEC,
			0x00, 0x00, 0x00, 0x8D, 0x41, 0x01, 0x89, 0x86, 0xEC, 0x00, 0x00, 0x00, 0x85, 0xC9, 0x75, 0xC2
		];

		let mut rdata_image = vec![0x90; 0x3000];
		let rdata_off = RDATA_START - CODE_START;
		rdata_image[rdata_off..rdata_off + win_pointers_bytes.len()].copy_from_slice(&win_pointers_bytes);
		rdata_image[rdata_off + 0x100..rdata_off + 0x100 + win_refcount_bytes.len()].copy_from_slice(&win_refcount_bytes);
		let rdata_module = synthetic_module(rdata_image);
		assert_eq!(
			registry::resolve(&rdata_module, Platform::Windows, (516, build), "appearance_pointer_0_data"),
			Ok(0x7C)
		);
		assert_eq!(
			registry::resolve(&rdata_module, Platform::Windows, (516, build), "appearance_pointer_0_tag"),
			Ok(0x78)
		);
		assert_eq!(
			registry::resolve(&rdata_module, Platform::Windows, (516, build), "appearance_node_refcount"),
			Ok(0xEC)
		);
		assert!(
			resolve_executable(&rdata_module, Platform::Windows, (516, build), "appearance_pointer_0_data")
				.unwrap_err()
				.contains("not in an executable section")
		);
		assert!(
			resolve_executable(&rdata_module, Platform::Windows, (516, build), "appearance_pointer_0_tag")
				.unwrap_err()
				.contains("not in an executable section")
		);
		assert!(
			resolve_executable(&rdata_module, Platform::Windows, (516, build), "appearance_node_refcount")
				.unwrap_err()
				.contains("not in an executable section")
		);

		let mut code_image = vec![0x90; 0x3000];
		code_image[0x200..0x200 + win_pointers_bytes.len()].copy_from_slice(&win_pointers_bytes);
		code_image[0x300..0x300 + win_refcount_bytes.len()].copy_from_slice(&win_refcount_bytes);
		let code_module = synthetic_module(code_image);
		assert_eq!(
			resolve_executable(&code_module, Platform::Windows, (516, build), "appearance_pointer_0_data"),
			Ok(0x7C)
		);
		assert_eq!(
			resolve_executable(&code_module, Platform::Windows, (516, build), "appearance_pointer_0_tag"),
			Ok(0x78)
		);
		assert_eq!(
			resolve_executable(&code_module, Platform::Windows, (516, build), "appearance_node_refcount"),
			Ok(0xEC)
		);
	}

	#[test]
	fn non_writable_misaligned_truncated_or_overlapping_globals_are_rejected() {
		let platform = Platform::Linux;
		let build = builds::NEWEST_CHECKED;
		let module = synthetic_module(vec![0x90; 0x3000]);
		let base_core = valid_core(AppearanceLayout::expected(build));

		let mut in_rdata = valid_core(AppearanceLayout::expected(build));
		in_rdata.manager_global = RDATA_START;
		assert!(validate_core_symbols(&module, &in_rdata, build)
			.unwrap_err()
			.contains("not within a writable section"));

		let mut in_code = valid_core(AppearanceLayout::expected(build));
		in_code.manager_global = CODE_START + 0x100;
		assert!(validate_core_symbols(&module, &in_code, build)
			.unwrap_err()
			.contains("not within a writable section"));

		for mutate in [
			|r: &mut ResolvedCore| r.manager_global = DATA_START + 0x11,
			|r: &mut ResolvedCore| r.connection_count = DATA_START + 0x22,
			|r: &mut ResolvedCore| r.connections = DATA_START + 0x33,
			|r: &mut ResolvedCore| r.manager_global = DATA_START + 0x0FFF
		] {
			let mut misaligned = valid_core(AppearanceLayout::expected(build));
			mutate(&mut misaligned);
			assert!(validate_core_symbols(&module, &misaligned, build).unwrap_err().contains("4-byte aligned"));
		}
		for mutate in [
			|r: &mut ResolvedDedup| r.holders.obj_count = DATA_START + 0x41,
			|r: &mut ResolvedDedup| r.holders.turf_records = DATA_START + 0x6A,
			|r: &mut ResolvedDedup| r.holders.type_cache = DATA_START + 0x7B
		] {
			let mut misaligned = valid_dedup(platform, build);
			mutate(&mut misaligned);
			assert!(validate_dedup_symbols(&module, &base_core, &misaligned, platform, build)
				.unwrap_err()
				.contains("4-byte aligned"));
		}

		static EXEC: [AddressRange; 1] = [AddressRange::new(CODE_START, 0x1000)];
		static SHORT_WRITABLE: [AddressRange; 1] = [AddressRange::new(DATA_START, 0x0082)];
		let short_module = Module::from_parts_with_ranges(0, CODE_START, Box::leak(vec![0x90; 0x3000].into_boxed_slice()), &EXEC, &SHORT_WRITABLE);
		for mutate in [
			|r: &mut ResolvedCore| r.manager_global = DATA_START + 0x0080,
			|r: &mut ResolvedCore| r.connection_count = DATA_START + 0x0080,
			|r: &mut ResolvedCore| r.connections = DATA_START + 0x0080
		] {
			let mut truncated = valid_core(AppearanceLayout::expected(build));
			mutate(&mut truncated);
			assert!(validate_core_symbols(&short_module, &truncated, build)
				.unwrap_err()
				.contains("not within a writable section"));
		}
		for mutate in [
			|r: &mut ResolvedDedup| r.holders.obj_table = DATA_START + 0x0080,
			|r: &mut ResolvedDedup| r.holders.turf_gc_last = DATA_START + 0x0080,
			|r: &mut ResolvedDedup| r.holders.type_cache = DATA_START + 0x0080
		] {
			let mut truncated = valid_dedup(platform, build);
			mutate(&mut truncated);
			assert!(validate_dedup_symbols(&short_module, &base_core, &truncated, platform, build)
				.unwrap_err()
				.contains("not within a writable section"));
		}

		let mut holder_in_rdata = valid_dedup(platform, build);
		holder_in_rdata.holders.obj_table = RDATA_START;
		assert!(validate_dedup_symbols(&module, &base_core, &holder_in_rdata, platform, build)
			.unwrap_err()
			.contains("not within a writable section"));

		let mut holder_collides = valid_dedup(platform, build);
		holder_collides.holders.mob_table = holder_collides.holders.obj_table;
		assert!(validate_dedup_symbols(&module, &base_core, &holder_collides, platform, build)
			.unwrap_err()
			.contains("overlaps"));

		let mut collides_count = valid_core(AppearanceLayout::expected(build));
		collides_count.manager_global = collides_count.connection_count;
		assert!(validate_core_symbols(&module, &collides_count, build).unwrap_err().contains("overlaps"));

		let mut collides_connections = valid_core(AppearanceLayout::expected(build));
		collides_connections.manager_global = collides_connections.connections;
		assert!(validate_core_symbols(&module, &collides_connections, build)
			.unwrap_err()
			.contains("overlaps"));

		let mut same_connections = valid_core(AppearanceLayout::expected(build));
		same_connections.connections = same_connections.connection_count;
		assert!(validate_core_symbols(&module, &same_connections, build).unwrap_err().contains("overlaps"));
	}

	#[test]
	fn fabricated_newer_build_cannot_bypass_validation() {
		let platform = Platform::Linux;
		let future_build = builds::NEWEST_CHECKED + 250;
		let module = synthetic_module(vec![0x90; 0x3000]);
		let mut shifted = valid_core(AppearanceLayout::expected(future_build));
		shifted.layout.pointers[0].tag += 4;
		shifted.layout.pointers[0].data += 4;
		shifted.layout.pointers[1].tag += 4;
		shifted.layout.pointers[1].data += 4;
		shifted.layout.pointers[2].tag += 4;
		shifted.layout.pointers[2].data += 4;
		assert!(validate_core_symbols(&module, &shifted, future_build).is_err());

		let mut dup = valid_core(AppearanceLayout::expected(future_build));
		dup.rebalance = dup.unlink;
		assert!(validate_core_symbols(&module, &dup, future_build).is_err());

		let valid = valid_core(AppearanceLayout::expected(future_build));
		let dedup = valid_dedup(platform, future_build);
		assert!(validate_all(&module, &valid, &dedup, platform, future_build).is_ok());

		let empty = Module::from_parts(0, 0x1000, &[0x90]);
		assert!(check_module(&empty, Platform::Linux, (516, future_build)).is_err());
		assert!(check_module(&empty, Platform::Windows, (516, future_build)).is_err());
	}

	#[test]
	fn uninitialized_table_cyclic_links_and_dangling_largest_thread_are_rejected() {
		let layout = AppearanceLayout::expected(builds::NEWEST_CHECKED);
		let holder_layout = HolderLayout::expected(Platform::RUNNING, builds::NEWEST_CHECKED);
		let mut manager = Aligned::<0x80>::zeroed();
		unsafe {
			*(manager.as_mut_ptr().add(layout.manager_capacity) as *mut u32) = 4;
		}
		let mut manager_ptr = manager.as_mut_ptr();
		let tables = synthetic_tables(&mut manager_ptr, layout, holder_layout);
		unsafe {
			assert!(Appearances::new(&tables).err().unwrap().contains("appearance table"));
		}

		let mut node = Aligned::<0x100>::zeroed();
		let node_ptr = node.as_mut_ptr();
		let mut table_entries = [node_ptr];
		unsafe {
			*(node_ptr.add(layout.id) as *mut u32) = 0;
			set_color_at(node_ptr, layout.color, BLACK);
			set_link(node_ptr, layout.left, node_ptr);
			let tree = manager.as_mut_ptr().add(layout.manager_tree) as *mut *mut u8;
			*tree = node_ptr;
			*tree.add(1) = node_ptr;
			*tree.add(2) = node_ptr;
			*(manager.as_mut_ptr().add(layout.manager_table) as *mut *mut *mut u8) = table_entries.as_mut_ptr();
			*(manager.as_mut_ptr().add(layout.manager_capacity) as *mut u32) = 1;
			let appearances = Appearances::new(&tables).unwrap();
			assert!(appearances.check().unwrap_err().contains("maximum red-black depth"));

			set_link(node_ptr, layout.left, std::ptr::null_mut());
			assert!(appearances.check().is_ok());

			set_link(node_ptr, layout.larger, node_ptr);
			assert!(appearances.check().unwrap_err().contains("threaded list"));
			set_link(node_ptr, layout.larger, std::ptr::null_mut());
			assert!(appearances.check().is_ok());

			let mut blank = Aligned::<0x100>::zeroed();
			let blank_ptr = blank.as_mut_ptr();
			*(blank_ptr.add(layout.id) as *mut u32) = UNUSED_ID as u32;
			set_color_at(blank_ptr, layout.color, RED);
			set_link(blank_ptr, layout.parent, node_ptr);
			set_link(blank_ptr, layout.smaller, node_ptr);
			set_link(node_ptr, layout.right, blank_ptr);
			set_link(node_ptr, layout.larger, blank_ptr);
			*tree.add(2) = blank_ptr;
			assert!(appearances.check().is_ok());

			set_link(blank_ptr, layout.larger, blank_ptr);
			assert!(appearances.check().unwrap_err().contains("threaded list"));
			set_link(blank_ptr, layout.larger, std::ptr::null_mut());

			set_link(blank_ptr, layout.right, blank_ptr);
			set_link(node_ptr, layout.parent, blank_ptr);
			set_link(blank_ptr, layout.parent, node_ptr);
			assert!(appearances.check().is_err());
		}
	}

	unsafe fn init_node(node: *mut u8, layout: AppearanceLayout, holder_layout: HolderLayout, id: u32, refcount: u32) {
		*(node.add(layout.id) as *mut u32) = id;
		set_color_at(node, layout.color, BLACK);
		*(node.add(layout.overlays) as *mut u32) = UNUSED_ID as u32;
		*(node.add(layout.underlays) as *mut u32) = UNUSED_ID as u32;
		for extra in holder_layout.extra_appearances {
			*(node.add(extra) as *mut u32) = UNUSED_ID as u32;
		}
		*(node.add(holder_layout.refcount) as *mut u32) = refcount;
	}

	#[test]
	fn census_accounts_for_all_holders_and_blocks_unaccounted_refs() {
		let layout = AppearanceLayout::expected(builds::NEWEST_CHECKED);
		let holder_layout = HolderLayout::expected(Platform::RUNNING, builds::NEWEST_CHECKED);
		let mut manager = Aligned::<0x80>::zeroed();
		let mut target = Aligned::<0x100>::zeroed();
		let mut parent = Aligned::<0x100>::zeroed();
		let target_ptr = target.as_mut_ptr();
		let parent_ptr = parent.as_mut_ptr();
		let mut table_entries = [std::ptr::null_mut(), target_ptr, parent_ptr];

		let mut obj = Aligned::<0x80>::zeroed();
		let mut mob = Aligned::<0x80>::zeroed();
		let mut area = Aligned::<0x40>::zeroed();
		let mut image = Aligned::<0x40>::zeroed();
		let mut turf_rec = Aligned::<0x20>::zeroed();

		unsafe {
			init_node(target_ptr, layout, holder_layout, 1, 10);
			init_node(parent_ptr, layout, holder_layout, 2, 1);
			*(parent_ptr.add(layout.overlays) as *mut u32) = 10;
			*(parent_ptr.add(layout.underlays) as *mut u32) = 11;
			*(parent_ptr.add(holder_layout.extra_appearances[1]) as *mut u32) = 1;

			*(obj.as_mut_ptr().add(OBJ_APPEARANCE) as *mut u32) = 1;
			for off in OBJ_SECONDARY_APPEARANCES {
				*(obj.as_mut_ptr().add(off) as *mut u32) = UNUSED_ID as u32;
			}
			*(mob.as_mut_ptr().add(MOB_APPEARANCE) as *mut u32) = 1;
			for off in MOB_SECONDARY_APPEARANCES {
				*(mob.as_mut_ptr().add(off) as *mut u32) = UNUSED_ID as u32;
			}
			*(area.as_mut_ptr().add(AREA_APPEARANCE) as *mut u32) = 1;
			*(image.as_mut_ptr().add(IMAGE_APPEARANCE) as *mut u32) = 1;
			*(turf_rec.as_mut_ptr().add(TURF_RECORD_APPEARANCE) as *mut u32) = 1;
			*(turf_rec.as_mut_ptr().add(TURF_RECORD_MISC) as *mut u32) = UNUSED_ID as u32;
			*turf_rec.as_mut_ptr().add(TURF_RECORD_PINNED) = 0;

			*(manager.as_mut_ptr().add(layout.manager_table) as *mut *mut *mut u8) = table_entries.as_mut_ptr();
			*(manager.as_mut_ptr().add(layout.manager_capacity) as *mut u32) = table_entries.len() as u32;
			let mut manager_ptr = manager.as_mut_ptr();
			let tables = synthetic_tables(&mut manager_ptr, layout, holder_layout);
			let appearances = Appearances::new(&tables).unwrap();

			let obj_arr = [obj.as_mut_ptr()];
			let mob_arr = [mob.as_mut_ptr()];
			let area_arr = [area.as_mut_ptr()];
			let image_arr = [image.as_mut_ptr()];
			let turf_rec_arr = [turf_rec.as_mut_ptr()];
			let turf_idx_arr = [0u32, 0u32];
			let mut type_cache_arr = [1u32, UNUSED_ID as u32];

			let obj_count = obj_arr.len() as u32;
			let obj_table = obj_arr.as_ptr();
			let mob_count = mob_arr.len() as u32;
			let mob_table = mob_arr.as_ptr();
			let area_count = area_arr.len() as u32;
			let area_table = area_arr.as_ptr();
			let image_count = image_arr.len() as u32;
			let image_table = image_arr.as_ptr();
			let turf_count = turf_idx_arr.len() as u32;
			let turf_indices = turf_idx_arr.as_ptr();
			let turf_records = turf_rec_arr.as_ptr();
			let turf_record_count = turf_rec_arr.len() as u32;
			let type_count = type_cache_arr.len() as u32;
			let type_cache = type_cache_arr.as_mut_ptr();

			let holders = HolderTables {
				obj_count: &obj_count,
				obj_table: &obj_table,
				mob_count: &mob_count,
				mob_table: &mob_table,
				area_count: &area_count,
				area_table: &area_table,
				image_count: &image_count,
				image_table: &image_table,
				turf_count: &turf_count,
				turf_indices: &turf_indices,
				turf_records: &turf_records,
				turf_record_count: &turf_record_count,
				type_count: &type_count,
				type_cache: &type_cache
			};
			let misc_lookup = |misc_id: u32| match misc_id {
				10 => Some(vec![1, 1]),
				11 => Some(vec![1]),
				_ => None
			};

			let ok = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert!(ok.is_movable(), "{:?}", ok.blocked);
			assert_eq!(ok.accounted_refs(), 10);
			assert_eq!(ok.direct_owners.len(), 5);
			assert_eq!(ok.type_caches, vec![0]);
			assert_eq!(ok.parent_refs.len(), 3);

			*(target_ptr.add(holder_layout.refcount) as *mut u32) = 11;
			let extra_ref = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(
				extra_ref.blocked,
				Some(CensusBlock::UnaccountedRefs {
					live_refcount: 11,
					accounted: 10
				})
			);

			*(target_ptr.add(holder_layout.refcount) as *mut u32) = 11;
			*(obj.as_mut_ptr().add(OBJ_SECONDARY_APPEARANCES[0]) as *mut u32) = 1;
			let cached = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert!(cached.is_movable(), "{:?}", cached.blocked);
			assert_eq!(cached.accounted_refs(), 11);
			*(obj.as_mut_ptr().add(OBJ_SECONDARY_APPEARANCES[0]) as *mut u32) = UNUSED_ID as u32;
			*(target_ptr.add(holder_layout.refcount) as *mut u32) = 10;

			*(target_ptr.add(NODE_STEP_X) as *mut u32) = 4;
			let stepped = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(stepped.blocked, Some(CensusBlock::StepOffsetAppearance));
			*(target_ptr.add(NODE_STEP_X) as *mut u32) = 0;

			*turf_rec.as_mut_ptr().add(TURF_RECORD_PINNED) = 1;
			let pinned = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(pinned.blocked, Some(CensusBlock::PinnedTurfRecord));
			*turf_rec.as_mut_ptr().add(TURF_RECORD_PINNED) = 0;

			*(turf_rec.as_mut_ptr().add(TURF_RECORD_MISC) as *mut u32) = 11;
			let turf_misc = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(turf_misc.blocked, Some(CensusBlock::TurfRecordMiscRef));
			*(turf_rec.as_mut_ptr().add(TURF_RECORD_MISC) as *mut u32) = UNUSED_ID as u32;

			*(target_ptr.add(holder_layout.extra_appearances[0]) as *mut u32) = 1;
			let self_ref = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(self_ref.blocked, Some(CensusBlock::SelfReference));
			*(target_ptr.add(holder_layout.extra_appearances[0]) as *mut u32) = UNUSED_ID as u32;

			*(target_ptr.add(holder_layout.refcount) as *mut u32) = 0;
			let zero = appearances.census(1, holder_layout, &holders, misc_lookup);
			assert_eq!(zero.blocked, Some(CensusBlock::ZeroRefcount));
		}
	}

	#[test]
	fn survivor_selection_prefers_unchanged_resident_and_excludes_unused_id() {
		let changed: HashSet<u32> = [2, 5].into_iter().collect();
		let empty: HashSet<u32> = HashSet::new();
		assert_eq!(choose_survivor(&[2, 5, 7], &changed, &empty), 7);
		assert_eq!(choose_survivor(&[2, 5], &changed, &empty), 2);
		let pinned: HashSet<u32> = [5].into_iter().collect();
		assert_eq!(choose_survivor(&[2, 5], &changed, &pinned), 5);
		assert_eq!(choose_survivor(&[2, 5, 7], &changed, &pinned), 7);
	}

	#[test]
	fn refcount_headroom_overflow_is_refused() {
		let census = OwnershipCensus {
			appearance_id: 2,
			live_refcount: 4,
			direct_owners: vec![
				DirectOwner::Obj(1),
				DirectOwner::ObjCacheSlot {
					id: 1,
					offset: OBJ_SECONDARY_APPEARANCES[0]
				},
				DirectOwner::TurfRecord {
					record_id: 0,
					turfs: vec![1, 2],
					misc_id: UNUSED_ID as u32
				},
			],
			type_caches: vec![7],
			parent_refs: vec![],
			blocked: None
		};
		let empty_children = HashMap::new();
		assert_eq!(direct_survivor_peak_add(&census), Some(4));
		assert!(has_full_merge_headroom(4, u32::MAX - 4, 1, &census, &[], &[], &empty_children));
		assert!(!has_full_merge_headroom(4, u32::MAX - 3, 1, &census, &[], &[], &empty_children));
		assert!(!has_full_merge_headroom(u32::MAX, 1, 1, &census, &[], &[], &empty_children));

		let turf_misc = TurfMiscHeadroom {
			misc_id: 50,
			misc_refcount: u32::MAX - 2,
			turf_count: 2,
			words: vec![9, 9]
		};
		let ok_turf_children: HashMap<u32, u32> = [(9, u32::MAX - 4)].into_iter().collect();
		assert!(has_full_merge_headroom(4, 1, 1, &census, &[], &[turf_misc], &ok_turf_children));

		let tight_misc = TurfMiscHeadroom {
			misc_id: 50,
			misc_refcount: u32::MAX - 1,
			turf_count: 2,
			words: vec![9, 9]
		};
		assert!(!has_full_merge_headroom(4, 1, 1, &census, &[], &[tight_misc], &ok_turf_children));

		let tight_turf_child = TurfMiscHeadroom {
			misc_id: 50,
			misc_refcount: 1,
			turf_count: 2,
			words: vec![9, 9]
		};
		let tight_turf_children: HashMap<u32, u32> = [(9, u32::MAX - 3)].into_iter().collect();
		assert!(!has_full_merge_headroom(4, 1, 1, &census, &[], &[tight_turf_child], &tight_turf_children));

		let plan = ParentRebuildPlan {
			parent_id: 10,
			overlays: Some((5, vec![2, 1, 9, 9], vec![1, 1, 9, 9])),
			underlays: None,
			extra_slots: vec![]
		};
		let parent_census = OwnershipCensus {
			appearance_id: 2,
			live_refcount: 1,
			direct_owners: vec![],
			type_caches: vec![],
			parent_refs: vec![ParentRef::Overlay { parent_id: 10, count: 1 }],
			blocked: None
		};
		let ok_children: HashMap<u32, u32> = [(9, u32::MAX - 2)].into_iter().collect();
		assert!(has_full_merge_headroom(1, u32::MAX - 2, 1, &parent_census, &[plan], &[], &ok_children));

		let tight_plan = ParentRebuildPlan {
			parent_id: 10,
			overlays: Some((5, vec![2, 1, 9, 9], vec![1, 1, 9, 9])),
			underlays: None,
			extra_slots: vec![]
		};
		let tight_children: HashMap<u32, u32> = [(9, u32::MAX - 1)].into_iter().collect();
		assert!(!has_full_merge_headroom(1, 5, 1, &parent_census, &[tight_plan], &[], &tight_children));

		let tight_survivor_plan = ParentRebuildPlan {
			parent_id: 10,
			overlays: Some((5, vec![2, 1, 9, 9], vec![1, 1, 9, 9])),
			underlays: None,
			extra_slots: vec![]
		};
		assert!(!has_full_merge_headroom(
			1,
			u32::MAX - 1,
			1,
			&parent_census,
			&[tight_survivor_plan],
			&[],
			&ok_children
		));

		let shared_census = OwnershipCensus {
			appearance_id: 2,
			live_refcount: 2,
			direct_owners: vec![DirectOwner::TurfRecord {
				record_id: 0,
				turfs: vec![1],
				misc_id: 60
			}],
			type_caches: vec![],
			parent_refs: vec![ParentRef::Overlay { parent_id: 10, count: 1 }],
			blocked: None
		};
		let shared_plan = ParentRebuildPlan {
			parent_id: 10,
			overlays: Some((61, vec![2], vec![1])),
			underlays: None,
			extra_slots: vec![]
		};
		let shared_turf_misc_tight = TurfMiscHeadroom {
			misc_id: 60,
			misc_refcount: u32::MAX - 1,
			turf_count: 1,
			words: vec![1]
		};
		assert!(has_full_merge_headroom(
			2,
			1,
			1,
			&shared_census,
			&[],
			std::slice::from_ref(&shared_turf_misc_tight),
			&empty_children
		));
		assert!(!has_full_merge_headroom(
			2,
			1,
			1,
			&shared_census,
			std::slice::from_ref(&shared_plan),
			&[shared_turf_misc_tight],
			&empty_children
		));
		let shared_turf_misc_ok = TurfMiscHeadroom {
			misc_id: 60,
			misc_refcount: u32::MAX - 2,
			turf_count: 1,
			words: vec![1]
		};
		assert!(has_full_merge_headroom(
			2,
			1,
			1,
			&shared_census,
			std::slice::from_ref(&shared_plan),
			&[shared_turf_misc_ok],
			&empty_children
		));
	}
}

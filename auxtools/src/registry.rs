//! Resolves BYOND's internal functions and globals in the running process by
//! name.
//!
//! Each symbol has platform-specific recipes (byte patterns or exports) scoped
//! to ranges of BYOND builds. Lookups return `Result<usize, String>` with a
//! descriptive error naming the missing symbol rather than a null pointer.

pub mod builds;
mod linux;
mod windows;

use byond_scan::{resolve_recipe_with_trace, Module, Recipe, ResolvedRecipe};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
	Linux,
	Windows
}

impl Platform {
	pub const RUNNING: Platform = if cfg!(windows) { Platform::Windows } else { Platform::Linux };

	pub const fn recipes(self) -> &'static [Recipe] {
		match self {
			Platform::Linux => linux::RECIPES,
			Platform::Windows => windows::RECIPES
		}
	}
}

/// Returns `true` if the registry supports the given BYOND `version` and
/// `build`.
///
/// Accepts BYOND 515 from build 1637 and BYOND 516 from build 1648 with no
/// upper build limit (see `builds::SUPPORTED`). All other major versions return
/// `false`.
pub fn accepts(version: u32, build: u32) -> bool {
	builds::SUPPORTED.iter().any(|&(major, first)| major == version && build >= first)
}

/// Checks that the registry supports the given BYOND `version` and `build`.
///
/// Returns `Ok(())` when [`accepts`] returns `true` for the same arguments.
///
/// # Errors
///
/// Returns an error message naming the unsupported build and the supported
/// BYOND builds when [`accepts`] returns `false`.
pub fn check_supported(version: u32, build: u32) -> Result<(), String> {
	if accepts(version, build) {
		return Ok(());
	}
	let entries: Vec<String> = builds::SUPPORTED
		.iter()
		.map(|&(major, first)| format!("{major} from {major}.{first}"))
		.collect();
	let supported = match entries.split_last() {
		Some((last, [])) => last.clone(),
		Some((last, [only])) => format!("{only} and {last}"),
		Some((last, earlier)) => format!("{}, and {last}", earlier.join(", ")),
		None => String::new()
	};
	Err(format!("unsupported BYOND build {version}.{build}: auxtools supports BYOND {supported}"))
}

/// Returns the recipe for `name` on `platform` matching `build`.
///
/// If no recipe's range contains `build`, falls back to the newest recipe
/// preceding `build`, or the first recipe listed for `name` if all ranges start
/// after `build`. Returns `None` only when `platform` defines no recipes for
/// `name`. Does not verify that `build` is supported.
pub fn recipe_for(platform: Platform, name: &str, build: u32) -> Option<&'static Recipe> {
	let named = || platform.recipes().iter().filter(move |recipe| recipe.name == name);
	named()
		.find(|recipe| recipe.versions.contains(build))
		.or_else(|| {
			named()
				.filter(|recipe| recipe.versions.max < build)
				.max_by_key(|recipe| recipe.versions.max)
		})
		.or_else(|| named().next())
}

pub fn names(platform: Platform) -> Vec<&'static str> {
	let mut names = Vec::new();
	for recipe in platform.recipes() {
		if !names.contains(&recipe.name) {
			names.push(recipe.name);
		}
	}
	names
}

/// Returns `true` if `build` falls between the start of `name`'s earliest
/// recipe and the end of its latest recipe on `platform`.
///
/// Returns `false` if `platform` has no recipe for `name`.
pub fn needed(platform: Platform, name: &str, build: u32) -> bool {
	let named = || platform.recipes().iter().filter(move |recipe| recipe.name == name);
	named().any(|recipe| recipe.versions.min <= build) && named().any(|recipe| build <= recipe.versions.max)
}

pub fn resolve(module: &Module, platform: Platform, (version, build): (u32, u32), name: &str) -> Result<usize, String> {
	resolve_traced(module, platform, (version, build), name).map(|found| found.value)
}

pub(crate) fn resolve_traced(module: &Module, platform: Platform, (version, build): (u32, u32), name: &str) -> Result<ResolvedRecipe, String> {
	let recipe = recipe_for(platform, name, build).ok_or_else(|| format!("could not find {name} (no such pattern)"))?;
	resolve_checked(module, platform, (version, build), recipe)
}

pub fn resolve_with_trace(module: &Module, platform: Platform, (version, build): (u32, u32), recipe: &Recipe) -> Result<ResolvedRecipe, String> {
	if recipe.name == "appearance_tree_unlink_tail" {
		return resolve_appearance_unlink_tail(module, platform, (version, build));
	}
	if let Some(custom) = resolve_appearance_set_member(module, platform, (version, build), recipe.name) {
		return custom;
	}
	if platform == Platform::Linux {
		if let Some(custom) = linux::resolve_custom(module, recipe, |dep| resolve(module, platform, (version, build), dep)) {
			return custom;
		}
	}
	if platform == Platform::Windows {
		if let Some(custom) = windows::resolve_custom(module, recipe, |dep| resolve(module, platform, (version, build), dep)) {
			return custom;
		}
	}
	let earlier = |name: &str| resolve(module, platform, (version, build), name).ok();
	resolve_recipe_with_trace(module, recipe, earlier).map_err(|err| err.to_string())
}

pub(super) fn read_u32(module: &Module, address: usize) -> Option<usize> {
	let bytes: [u8; 4] = module_slice(module, address, 4)?.try_into().ok()?;
	Some(u32::from_le_bytes(bytes) as usize)
}

fn resolve_linux_irc_holder_pairs(module: &Module, irc: usize) -> Result<((usize, usize), (usize, usize), (usize, usize)), String> {
	if !module.is_executable(irc) {
		return Err(format!("inc_ref_count at 0x{irc:X} is not executable"));
	}
	let body = module_slice(module, irc, 0x400).ok_or_else(|| "inc_ref_count is truncated".to_owned())?;

	let p_obj = body
		.windows(3)
		.position(|w| w == [0xF6, 0xC2, 0x12])
		.ok_or_else(|| "inc_ref_count obj tag mask not found".to_owned())?;
	let obj_site = if body.get(p_obj + 3..p_obj + 5) == Some(&[0x0F, 0x85]) {
		branch_target(module, irc + p_obj + 3, 2).ok_or_else(|| "inc_ref_count obj branch target is invalid".to_owned())?
	} else if body.get(p_obj + 3) == Some(&0x74) {
		irc + p_obj + 5
	} else {
		return Err("inc_ref_count obj branch shape does not match".to_owned());
	};
	if !module.is_executable(obj_site) {
		return Err("inc_ref_count obj site is not executable".to_owned());
	}
	let oslice = module_slice(module, obj_site, 0x20).ok_or_else(|| "inc_ref_count obj block is truncated".to_owned())?;
	if oslice.get(0..2) != Some(&[0x3B, 0x05]) || oslice.get(12..14) != Some(&[0x8B, 0x15]) {
		return Err("inc_ref_count obj block does not load count and table where expected".to_owned());
	}
	let obj_pair = (
		read_u32(module, obj_site + 2).ok_or_else(|| "inc_ref_count obj count unreadable".to_owned())?,
		read_u32(module, obj_site + 14).ok_or_else(|| "inc_ref_count obj table unreadable".to_owned())?
	);

	let mob_site = if let Some(pm) = body.windows(3).position(|w| w == [0xF6, 0xC2, 0x24]) {
		if body.get(pm + 3..pm + 5) != Some(&[0x0F, 0x85]) {
			return Err("inc_ref_count mob branch shape does not match".to_owned());
		}
		branch_target(module, irc + pm + 3, 2).ok_or_else(|| "inc_ref_count mob branch target is invalid".to_owned())?
	} else if let Some(pm) = body.windows(3).position(|w| w == [0x83, 0xE2, 0x24]) {
		if body.get(pm + 3..pm + 5) != Some(&[0x0F, 0x84]) {
			return Err("inc_ref_count mob guard shape does not match".to_owned());
		}
		irc + pm + 9
	} else {
		return Err("inc_ref_count mob tag mask not found".to_owned());
	};
	if !module.is_executable(mob_site) {
		return Err("inc_ref_count mob site is not executable".to_owned());
	}
	let mslice = module_slice(module, mob_site, 0x35).ok_or_else(|| "inc_ref_count mob block is truncated".to_owned())?;
	if mslice.get(0..2) != Some(&[0x3B, 0x05]) || mslice.get(8..10) != Some(&[0x8B, 0x15]) || !mslice.windows(2).any(|w| w == [0x6A, 0x03]) {
		return Err("inc_ref_count mob block does not match expected shape".to_owned());
	}
	let mob_pair = (
		read_u32(module, mob_site + 2).ok_or_else(|| "inc_ref_count mob count unreadable".to_owned())?,
		read_u32(module, mob_site + 10).ok_or_else(|| "inc_ref_count mob table unreadable".to_owned())?
	);

	let img_pair = if let Some(p54) = body.windows(4).position(|w| w == [0x80, 0xF9, 0x54, 0x75]) {
		let img_site = irc + p54 + 5;
		if !module.is_executable(img_site) {
			return Err("inc_ref_count image site is not executable".to_owned());
		}
		let islice = module_slice(module, img_site, 0x20).ok_or_else(|| "inc_ref_count image block is truncated".to_owned())?;
		if islice.get(0..2) != Some(&[0x3B, 0x05]) || islice.get(12..14) != Some(&[0x8B, 0x15]) {
			return Err("inc_ref_count image block does not load count and table where expected".to_owned());
		}
		(
			read_u32(module, img_site + 2).ok_or_else(|| "inc_ref_count image count unreadable".to_owned())?,
			read_u32(module, img_site + 14).ok_or_else(|| "inc_ref_count image table unreadable".to_owned())?
		)
	} else {
		let p0ds: Vec<usize> = body
			.windows(2)
			.enumerate()
			.filter_map(|(i, w)| (w == [0x6A, 0x0D]).then_some(i))
			.collect();
		if p0ds.is_empty() {
			return Err("inc_ref_count image tag push not found".to_owned());
		}
		let mut matches = Vec::new();
		for off in 0..body.len().saturating_sub(18) {
			if body[off..off + 2] == [0x3B, 0x05] && body[off + 6..off + 8] == [0x0F, 0x83] && body[off + 12..off + 14] == [0x8B, 0x15] {
				let Some(tgt) = branch_target(module, irc + off + 6, 2) else {
					continue;
				};
				let Some(ts) = module_slice(module, tgt, 0x20) else {
					continue;
				};
				let reaches_image_handler = p0ds.iter().any(|&p0d| {
					let handler = (irc + p0d).wrapping_sub(6);
					tgt == handler
						|| (0..ts.len().saturating_sub(5))
							.any(|j| ts[j] == 0xE9 && matches!(branch_target(module, tgt + j, 1), Some(dest) if dest == handler || dest == irc + p0d))
				}) || ts.windows(2).any(|w| w == [0x6A, 0x0D]);
				if reaches_image_handler {
					let c = read_u32(module, irc + off + 2).ok_or_else(|| "inc_ref_count image count unreadable".to_owned())?;
					let t = read_u32(module, irc + off + 14).ok_or_else(|| "inc_ref_count image table unreadable".to_owned())?;
					matches.push((c, t));
				}
			}
		}
		if matches.len() != 1 {
			return Err(format!("expected 1 image holder pair in inc_ref_count, found {}", matches.len()));
		}
		matches[0]
	};

	Ok((obj_pair, mob_pair, img_pair))
}

fn resolve_linux_late_holder_case(module: &Module, set_fn: usize, irc: usize, tag: usize) -> Result<usize, String> {
	let body = module_slice(module, set_fn, 0x450).ok_or_else(|| "appearance_set is truncated".to_owned())?;
	if tag == 0x01 {
		let turf_off = body
			.windows(10)
			.position(|w| w == [0x83, 0xC4, 0x1C, 0x89, 0xC8, 0x5B, 0x5E, 0x5F, 0x5D, 0xE9])
			.ok_or_else(|| "appearance_set turf thunk not found".to_owned())?;
		return Ok(set_fn + turf_off);
	}
	let (obj_pair, mob_pair, img_pair) = resolve_linux_irc_holder_pairs(module, irc)?;
	let mut found = Vec::new();
	for off in 0..body.len().saturating_sub(18) {
		if matches!(body[off], 0x3B | 0x39)
			&& body[off + 1] == 0x15
			&& body[off + 6] == 0x0F
			&& matches!(body[off + 7], 0x83 | 0x86)
			&& body[off + 12] == 0xA1
		{
			let count = read_u32(module, set_fn + off + 2).ok_or_else(|| "appearance_set count operand unreadable".to_owned())?;
			let table = read_u32(module, set_fn + off + 13).ok_or_else(|| "appearance_set table operand unreadable".to_owned())?;
			found.push((set_fn + off, (count, table)));
		}
	}
	if found.len() != 4 {
		return Err(format!("expected 4 holder cases in appearance_set, found {}", found.len()));
	}
	let mut obj_case = None;
	let mut mob_case = None;
	let mut img_case = None;
	let mut area_case = None;
	for (addr, pair) in found {
		if pair == obj_pair {
			if obj_case.replace(addr).is_some() {
				return Err("duplicate obj case in appearance_set".to_owned());
			}
		} else if pair == mob_pair {
			if mob_case.replace(addr).is_some() {
				return Err("duplicate mob case in appearance_set".to_owned());
			}
		} else if pair == img_pair {
			if img_case.replace(addr).is_some() {
				return Err("duplicate image case in appearance_set".to_owned());
			}
		} else if area_case.replace(addr).is_some() {
			return Err("multiple unmatched holder cases in appearance_set".to_owned());
		}
	}
	match tag {
		0x02 => obj_case.ok_or_else(|| "obj case in appearance_set did not match inc_ref_count".to_owned()),
		0x03 => mob_case.ok_or_else(|| "mob case in appearance_set did not match inc_ref_count".to_owned()),
		0x0D => img_case.ok_or_else(|| "image case in appearance_set did not match inc_ref_count".to_owned()),
		0x04 => {
			if obj_case.is_none() || mob_case.is_none() || img_case.is_none() {
				return Err("appearance_set holder cases did not uniquely match inc_ref_count".to_owned());
			}
			area_case.ok_or_else(|| "area case not found in appearance_set".to_owned())
		}
		_ => Err(format!("unexpected appearance_set tag 0x{tag:X}"))
	}
}

fn resolve_set_appearance_case(module: &Module, platform: Platform, version: (u32, u32), tag: usize) -> Result<usize, String> {
	let set_fn = resolve(module, platform, version, "appearance_set")?;
	let target = match platform {
		Platform::Linux if version.1 < builds::LINUX_FRAMELESS => {
			let body = module_slice(module, set_fn, 0x60).ok_or_else(|| "appearance_set is truncated".to_owned())?;
			let jmp_off = body
				.windows(3)
				.position(|w| w == [0xFF, 0x24, 0x95])
				.ok_or_else(|| "appearance_set switch jump not found".to_owned())?;
			let table = read_u32(module, set_fn + jmp_off + 3).ok_or_else(|| "appearance_set switch table unreadable".to_owned())?;
			read_u32(module, table + tag * 4).ok_or_else(|| "appearance_set switch entry unreadable".to_owned())?
		}
		Platform::Linux => {
			let irc = resolve(module, platform, version, "inc_ref_count")?;
			resolve_linux_late_holder_case(module, set_fn, irc, tag)?
		}
		Platform::Windows => {
			if module_slice(module, set_fn + 27, 3) != Some(&[0x0F, 0xB6, 0x80]) || module_slice(module, set_fn + 34, 3) != Some(&[0xFF, 0x24, 0x85])
			{
				return Err("appearance_set switch dispatch not at expected offset".to_owned());
			}
			let index_table = read_u32(module, set_fn + 30).ok_or_else(|| "appearance_set index table unreadable".to_owned())?;
			let jump_table = read_u32(module, set_fn + 37).ok_or_else(|| "appearance_set jump table unreadable".to_owned())?;
			let index = *module_slice(module, index_table + tag - 1, 1)
				.and_then(|s| s.first())
				.ok_or_else(|| "appearance_set index entry unreadable".to_owned())? as usize;
			read_u32(module, jump_table + index * 4).ok_or_else(|| "appearance_set jump entry unreadable".to_owned())?
		}
	};
	if !module.is_executable(target) {
		return Err(format!("appearance_set case 0x{tag:X} at 0x{target:X} is not executable"));
	}
	Ok(target)
}

fn resolve_holder_case_body(module: &Module, platform: Platform, version: (u32, u32), tag: usize) -> Result<usize, String> {
	let case_addr = resolve_set_appearance_case(module, platform, version, tag)?;
	if platform == Platform::Linux && version.1 < builds::LINUX_FRAMELESS {
		let jb_addr = case_addr.checked_add(6).ok_or_else(|| "holder case branch address overflow".to_owned())?;
		if module_slice(module, jb_addr, 2) != Some(&[0x0F, 0x82]) {
			return Err("holder case does not branch to body where expected".to_owned());
		}
		branch_target(module, jb_addr, 2).ok_or_else(|| "holder case branch target is invalid".to_owned())
	} else {
		Ok(case_addr)
	}
}

fn resolve_holder_global(
	module: &Module,
	platform: Platform,
	version: (u32, u32),
	tag: usize,
	is_table: bool,
	name: &'static str
) -> Result<ResolvedRecipe, String> {
	let (scan_addr, nth) = if platform == Platform::Linux && version.1 < builds::LINUX_FRAMELESS && is_table {
		(resolve_holder_case_body(module, platform, version, tag)?, 0usize)
	} else {
		(resolve_set_appearance_case(module, platform, version, tag)?, usize::from(is_table))
	};
	let value =
		byond_scan::disasm::abs_mem_operand(module, scan_addr, byond_scan::OperandSelect::NthAbsMem(nth), name).map_err(|err| err.to_string())?;
	Ok(ResolvedRecipe {
		value,
		extraction_address: scan_addr
	})
}

fn resolve_primary_store_before_retain(module: &Module, case_body: usize, retain_fn: usize, name: &str) -> Result<ResolvedRecipe, String> {
	let win = module_slice(module, case_body, 0x160).ok_or_else(|| format!("{name} case body is truncated"))?;
	for off in 0..win.len().saturating_sub(5) {
		if win[off] == 0xE8 && branch_target(module, case_body + off, 1) == Some(retain_fn) {
			let start = off.saturating_sub(14);
			for j in (start..off).rev() {
				if win[j] == 0x89 && j + 1 < off {
					let modrm = win[j + 1];
					let mode = (modrm >> 6) & 3;
					let rm = modrm & 7;
					if mode == 0 && rm != 4 && rm != 5 {
						return Ok(ResolvedRecipe {
							value: 0,
							extraction_address: case_body + j
						});
					}
					if mode == 1 && rm != 4 && j + 2 < off {
						let disp = win[j + 2] as i8;
						if disp >= 0 {
							return Ok(ResolvedRecipe {
								value: disp as usize,
								extraction_address: case_body + j
							});
						}
					}
				}
			}
			return Err(format!("{name} primary appearance store before retain not found"));
		}
	}
	Err(format!("{name} retain call not found in case body"))
}

struct AtomCaseOffsets {
	step_x: ResolvedRecipe,
	step_y: ResolvedRecipe,
	primary: ResolvedRecipe,
	secondary_0: ResolvedRecipe,
	secondary_1: ResolvedRecipe
}

fn resolve_atom_case_offsets(module: &Module, platform: Platform, version: (u32, u32), tag: usize) -> Result<AtomCaseOffsets, String> {
	let case_body = resolve_holder_case_body(module, platform, version, tag)?;
	let win = module_slice(module, case_body, 0x140).ok_or_else(|| "atom appearance_set case body is truncated".to_owned())?;
	let offsets = match platform {
		Platform::Windows => {
			let mut found = None;
			for off in 0..win.len().saturating_sub(12) {
				if win[off] == 0x83
					&& (win[off + 1] & 0xF8) == 0x78
					&& win[off + 3] == 0x00
					&& win[off + 4] == 0x75
					&& win[off + 6] == 0x83
					&& win[off + 7] == win[off + 1]
					&& win[off + 9] == 0x00
					&& win[off + 10] == 0x74
				{
					let step_x = ResolvedRecipe {
						value: win[off + 2] as usize,
						extraction_address: case_body + off
					};
					let step_y = ResolvedRecipe {
						value: win[off + 8] as usize,
						extraction_address: case_body + off + 6
					};
					let step_addr = (case_body + off + 6)
						.checked_add_signed((win[off + 5] as i8) as isize)
						.ok_or_else(|| "atom step branch address overflow".to_owned())?;
					if !module.is_executable(step_addr) {
						return Err("atom step branch target is not executable".to_owned());
					}
					let swin = module_slice(module, step_addr, 0x40).ok_or_else(|| "atom step branch is truncated".to_owned())?;
					let mut leas = Vec::new();
					for j in 0..swin.len().saturating_sub(3) {
						if swin[j] == 0x8D && (swin[j + 1] & 0xC0) == 0x40 && (swin[j + 1] & 7) != 4 {
							leas.push(ResolvedRecipe {
								value: swin[j + 2] as usize,
								extraction_address: step_addr + j
							});
						}
					}
					if leas.len() < 3 {
						return Err("atom step branch does not reference all three appearance slots".to_owned());
					}
					found = Some(AtomCaseOffsets {
						step_x,
						step_y,
						primary: leas[1],
						secondary_0: leas[2],
						secondary_1: leas[0]
					});
					break;
				}
			}
			found.ok_or_else(|| "atom step-offset check not found".to_owned())?
		}
		Platform::Linux if version.1 < builds::LINUX_FRAMELESS => {
			let mut found = None;
			for off in 0..win.len().saturating_sub(18) {
				if win[off] == 0x8B
					&& (win[off + 1] & 0xC0) == 0x40
					&& win[off + 3] == 0x85
					&& win[off + 5] == 0x75
					&& win[off + 7] == 0x8B
					&& (win[off + 8] & 0xC0) == 0x40
					&& win[off + 10] == 0x85
					&& win[off + 12..off + 14] == [0x0F, 0x84]
				{
					let step_x = ResolvedRecipe {
						value: win[off + 2] as usize,
						extraction_address: case_body + off
					};
					let step_y = ResolvedRecipe {
						value: win[off + 9] as usize,
						extraction_address: case_body + off + 7
					};
					let step_addr = (case_body + off + 7)
						.checked_add_signed((win[off + 6] as i8) as isize)
						.ok_or_else(|| "atom step branch address overflow".to_owned())?;
					let normal_addr =
						branch_target(module, case_body + off + 12, 2).ok_or_else(|| "atom non-step branch target is invalid".to_owned())?;
					if !module.is_executable(step_addr) {
						return Err("atom step branch target is not executable".to_owned());
					}
					let swin = module_slice(module, step_addr, 0x50).ok_or_else(|| "atom step branch is truncated".to_owned())?;
					let mut adds = Vec::new();
					for j in 0..swin.len().saturating_sub(3) {
						if swin[j] == 0x83 && (0xC0..=0xC7).contains(&swin[j + 1]) && swin[j + 2] >= 0x40 {
							adds.push(ResolvedRecipe {
								value: swin[j + 2] as usize,
								extraction_address: step_addr + j
							});
						}
					}
					let nwin = module_slice(module, normal_addr, 0x20).ok_or_else(|| "atom non-step branch is truncated".to_owned())?;
					let normal_primary = (0..nwin.len().saturating_sub(3))
						.find_map(|j| {
							(nwin[j] == 0x83 && (0xC0..=0xC7).contains(&nwin[j + 1]) && nwin[j + 2] >= 0x40).then_some(nwin[j + 2] as usize)
						})
						.ok_or_else(|| "atom non-step primary slot offset not found".to_owned())?;
					if adds.len() < 3 || adds[1].value != normal_primary {
						return Err("atom step branch slots do not match non-step primary slot".to_owned());
					}
					found = Some(AtomCaseOffsets {
						step_x,
						step_y,
						primary: adds[1],
						secondary_0: adds[2],
						secondary_1: adds[0]
					});
					break;
				}
			}
			found.ok_or_else(|| "early linux atom step-offset check not found".to_owned())?
		}
		Platform::Linux => {
			let mut found = None;
			for off in 0..win.len().saturating_sub(22) {
				if win[off] == 0x8B
					&& (win[off + 1] & 0xC0) == 0x40
					&& win[off + 3] == 0x85
					&& win[off + 5..off + 7] == [0x0F, 0x85]
					&& win[off + 11] == 0x8B
					&& (win[off + 12] & 0xC0) == 0x40
					&& win[off + 14] == 0x85
					&& win[off + 16..off + 18] == [0x0F, 0x85]
				{
					let step_x = ResolvedRecipe {
						value: win[off + 2] as usize,
						extraction_address: case_body + off
					};
					let step_y = ResolvedRecipe {
						value: win[off + 13] as usize,
						extraction_address: case_body + off + 11
					};
					let t1 = branch_target(module, case_body + off + 5, 2).ok_or_else(|| "atom step_x branch target is invalid".to_owned())?;
					let t2 = branch_target(module, case_body + off + 16, 2).ok_or_else(|| "atom step_y branch target is invalid".to_owned())?;
					if t1 != t2 {
						return Err("atom step_x and step_y branches disagree".to_owned());
					}
					let swin = module_slice(module, t1, 0x70).ok_or_else(|| "atom step branch is truncated".to_owned())?;
					let mut stores = Vec::new();
					for j in 0..swin.len().saturating_sub(3) {
						if swin[j] == 0x89 && (swin[j + 1] & 0xC7) == 0x45 {
							let disp = swin[j + 2] as i8;
							if disp >= 0x40 {
								stores.push(ResolvedRecipe {
									value: disp as usize,
									extraction_address: t1 + j
								});
							}
						}
					}
					if stores.len() < 3 {
						return Err("atom step branch does not store all three appearance slots".to_owned());
					}
					found = Some(AtomCaseOffsets {
						step_x,
						step_y,
						primary: stores[1],
						secondary_0: stores[2],
						secondary_1: stores[0]
					});
					break;
				}
			}
			found.ok_or_else(|| "linux atom step-offset check not found".to_owned())?
		}
	};
	if platform == Platform::Windows || version.1 >= builds::LINUX_FRAMELESS {
		let retain_fn = resolve(module, platform, version, "appearance_retain")?;
		let direct = resolve_primary_store_before_retain(module, case_body, retain_fn, "atom")?;
		if direct.value != offsets.primary.value {
			return Err(format!(
				"atom primary appearance offset mismatch between normal (0x{:X}) and step (0x{:X}) paths",
				direct.value, offsets.primary.value
			));
		}
	}
	Ok(offsets)
}

struct TurfRecordOffsets {
	appearance: ResolvedRecipe,
	misc: ResolvedRecipe,
	pinned: ResolvedRecipe
}

fn turf_pinned_check(gwin: &[u8], platform: Platform, build: u32) -> Option<(usize, usize)> {
	let branch_len = match platform {
		Platform::Windows => 6,
		Platform::Linux => 2
	};
	for off in 0..=gwin.len().checked_sub(4 + branch_len)? {
		if gwin[off] != 0x80 || !(0x78..=0x7F).contains(&gwin[off + 1]) || gwin[off + 1] == 0x7C || gwin[off + 3] != 0x00 {
			continue;
		}
		if gwin[off + 1] == 0x7D && gwin[off + 2] == 0x08 {
			continue;
		}
		let branch_matches = match platform {
			Platform::Windows => gwin[off + 4] == 0x0F && gwin[off + 5] == 0x85,
			Platform::Linux if build < builds::LINUX_FRAMELESS => gwin[off + 4] == 0x75,
			Platform::Linux => gwin[off + 4] == 0x74
		};
		if branch_matches {
			return Some((off, gwin[off + 2] as usize));
		}
	}
	None
}

fn resolve_turf_record_offsets(module: &Module, platform: Platform, version: (u32, u32)) -> Result<TurfRecordOffsets, String> {
	let turf_gc = resolve(module, platform, version, "appearance_turf_gc")?;
	let release_fn = resolve(module, platform, version, "appearance_release")?;
	let gwin = module_slice(module, turf_gc, 0x1A0).ok_or_else(|| "appearance_turf_gc is truncated".to_owned())?;

	let (pin_off, pin_disp) =
		turf_pinned_check(gwin, platform, version.1).ok_or_else(|| "turf record pinned flag check not found in appearance_turf_gc".to_owned())?;
	let pinned = ResolvedRecipe {
		value: pin_disp,
		extraction_address: turf_gc + pin_off
	};

	let (appearance, misc) = match platform {
		Platform::Windows => {
			let mut found = None;
			for off in pin_off..gwin.len().saturating_sub(14) {
				if gwin[off] == 0xFF
					&& (0x70..=0x77).contains(&gwin[off + 1])
					&& gwin[off + 3] == 0xE8
					&& branch_target(module, turf_gc + off + 3, 1) == Some(release_fn)
					&& gwin[off + 8] == 0xFF
					&& gwin[off + 9] == gwin[off + 1]
					&& gwin[off + 11] == 0xE8
					&& branch_target(module, turf_gc + off + 11, 1).is_some()
				{
					found = Some((
						ResolvedRecipe {
							value: gwin[off + 2] as usize,
							extraction_address: turf_gc + off
						},
						ResolvedRecipe {
							value: gwin[off + 10] as usize,
							extraction_address: turf_gc + off + 8
						}
					));
					break;
				}
			}
			found.ok_or_else(|| "turf record release fields not found in appearance_turf_gc".to_owned())?
		}
		Platform::Linux if version.1 < builds::LINUX_FRAMELESS => {
			let dealloc = byond_scan::disasm::follow_call(module, turf_gc + pin_off, 0, "appearance_turf_gc")
				.map_err(|_| "turf record deallocator call not found in appearance_turf_gc".to_owned())?;
			if !module.is_executable(dealloc) {
				return Err("turf record deallocator target is not executable".to_owned());
			}
			let dwin = module_slice(module, dealloc, 0x100).ok_or_else(|| "turf record deallocator is truncated".to_owned())?;
			let mut found = None;
			for off in 0..dwin.len().saturating_sub(10) {
				if dwin[off] == 0xE8 && branch_target(module, dealloc + off, 1) == Some(release_fn) {
					let start = off.saturating_sub(12);
					let app = (start..off).rev().find_map(|j| {
						(dwin[j] == 0x8B && (dwin[j + 1] & 0xC0) == 0x40 && (dwin[j + 1] & 7) != 4).then_some(ResolvedRecipe {
							value: dwin[j + 2] as usize,
							extraction_address: dealloc + j
						})
					});
					let misc_rec = (dwin[off + 5] == 0x8B && (dwin[off + 6] & 0xC0) == 0x40).then_some(ResolvedRecipe {
						value: dwin[off + 7] as usize,
						extraction_address: dealloc + off + 5
					});
					if let (Some(app), Some(misc_rec)) = (app, misc_rec) {
						found = Some((app, misc_rec));
						break;
					}
				}
			}
			found.ok_or_else(|| "turf record release fields not found in early deallocator".to_owned())?
		}
		Platform::Linux => {
			let call_block = (turf_gc + pin_off + 6)
				.checked_add_signed((gwin[pin_off + 5] as i8) as isize)
				.ok_or_else(|| "turf_gc deallocator block address overflow".to_owned())?;
			if !module.is_executable(call_block) {
				return Err("turf_gc deallocator block is not executable".to_owned());
			}
			let dealloc = byond_scan::disasm::follow_call(module, call_block, 0, "appearance_turf_gc")
				.map_err(|_| "turf_gc deallocator call not found".to_owned())?;
			if !module.is_executable(dealloc) {
				return Err("turf_gc deallocator target is not executable".to_owned());
			}
			let dwin = module_slice(module, dealloc, 0x100).ok_or_else(|| "turf record deallocator is truncated".to_owned())?;
			let mut found = None;
			for off in 0..dwin.len().saturating_sub(10) {
				if dwin[off] == 0x8B && (dwin[off + 1] & 0xC0) == 0x40 && dwin[off + 3..off + 9] == [0x81, 0xFB, 0xFF, 0xFF, 0x00, 0x00] {
					let app = ResolvedRecipe {
						value: dwin[off + 2] as usize,
						extraction_address: dealloc + off
					};
					let reg = dwin[off + 1] & 7;
					let end = (off + 0x35).min(dwin.len().saturating_sub(4));
					if let Some(misc_rec) = (off + 9..end).find_map(|j| {
						(dwin[j] == 0x8B && (dwin[j + 1] & 0xC7) == (0x40 | reg) && dwin[j + 3] == 0xE8).then_some(ResolvedRecipe {
							value: dwin[j + 2] as usize,
							extraction_address: dealloc + j
						})
					}) {
						found = Some((app, misc_rec));
						break;
					}
				}
			}
			found.ok_or_else(|| "turf record release fields not found in deallocator".to_owned())?
		}
	};

	Ok(TurfRecordOffsets { appearance, misc, pinned })
}

fn resolve_appearance_turf_set(module: &Module, platform: Platform, version: (u32, u32)) -> Result<ResolvedRecipe, String> {
	let case_addr = resolve_set_appearance_case(module, platform, version, 0x01)?;
	match platform {
		Platform::Linux => {
			let body = module_slice(module, case_addr, 0x20).ok_or_else(|| "appearance_turf_set thunk truncated".to_owned())?;
			let mut off = 0usize;
			let jmp_off = loop {
				let Some(&op) = body.get(off) else {
					return Err("appearance_turf_set tail jump not found".to_owned());
				};
				match op {
					0xE9 => break off,
					0x5B | 0x5E | 0x5F | 0x5D => off += 1,
					0x89 => {
						if body.get(off + 1).is_some_and(|&m| m >= 0xC0) {
							off += 2;
						} else {
							return Err("appearance_turf_set thunk has unexpected mov encoding".to_owned());
						}
					}
					0x83 if body.get(off + 1) == Some(&0xC4) => off += 3,
					0x8B if matches!(body.get(off + 1), Some(0x5D | 0x75 | 0x7D)) => off += 3,
					_ => return Err("appearance_turf_set thunk does not match expected epilogue".to_owned())
				}
			};
			let jmp_addr = case_addr + jmp_off;
			let target = branch_target(module, jmp_addr, 1).ok_or_else(|| "appearance_turf_set target is invalid".to_owned())?;
			Ok(ResolvedRecipe {
				value: target,
				extraction_address: jmp_addr
			})
		}
		Platform::Windows => {
			let call_addr = case_addr
				.checked_add(6)
				.ok_or_else(|| "appearance_turf_set call address overflow".to_owned())?;
			if module_slice(module, case_addr, 7) != Some(&[0xFF, 0x75, 0x0C, 0xFF, 0x75, 0x10, 0xE8]) {
				return Err("appearance_turf_set thunk does not match expected call shape".to_owned());
			}
			let target = branch_target(module, call_addr, 1).ok_or_else(|| "appearance_turf_set target is invalid".to_owned())?;
			Ok(ResolvedRecipe {
				value: target,
				extraction_address: call_addr
			})
		}
	}
}

fn resolve_appearance_set_member(
	module: &Module,
	platform: Platform,
	version: (u32, u32),
	name: &'static str
) -> Option<Result<ResolvedRecipe, String>> {
	match name {
		"appearance_turf_set" => Some(resolve_appearance_turf_set(module, platform, version)),
		"appearance_obj_count" => Some(resolve_holder_global(module, platform, version, 0x02, false, name)),
		"appearance_obj_table" => Some(resolve_holder_global(module, platform, version, 0x02, true, name)),
		"appearance_mob_count" => Some(resolve_holder_global(module, platform, version, 0x03, false, name)),
		"appearance_mob_table" => Some(resolve_holder_global(module, platform, version, 0x03, true, name)),
		"appearance_area_count" => Some(resolve_holder_global(module, platform, version, 0x04, false, name)),
		"appearance_area_table" => Some(resolve_holder_global(module, platform, version, 0x04, true, name)),
		"appearance_image_count" => Some(resolve_holder_global(module, platform, version, 0x0D, false, name)),
		"appearance_image_table" => Some(resolve_holder_global(module, platform, version, 0x0D, true, name)),
		"appearance_obj_appearance" => Some(resolve_atom_case_offsets(module, platform, version, 0x02).map(|o| o.primary)),
		"appearance_obj_secondary_0" => Some(resolve_atom_case_offsets(module, platform, version, 0x02).map(|o| o.secondary_0)),
		"appearance_obj_secondary_1" => Some(resolve_atom_case_offsets(module, platform, version, 0x02).map(|o| o.secondary_1)),
		"appearance_mob_appearance" => Some(resolve_atom_case_offsets(module, platform, version, 0x03).map(|o| o.primary)),
		"appearance_mob_secondary_0" => Some(resolve_atom_case_offsets(module, platform, version, 0x03).map(|o| o.secondary_0)),
		"appearance_mob_secondary_1" => Some(resolve_atom_case_offsets(module, platform, version, 0x03).map(|o| o.secondary_1)),
		"appearance_area_appearance" => Some((|| {
			let body = resolve_holder_case_body(module, platform, version, 0x04)?;
			let retain = resolve(module, platform, version, "appearance_retain")?;
			resolve_primary_store_before_retain(module, body, retain, name)
		})()),
		"appearance_image_appearance" => Some((|| {
			let body = resolve_holder_case_body(module, platform, version, 0x0D)?;
			let retain = resolve(module, platform, version, "appearance_retain")?;
			resolve_primary_store_before_retain(module, body, retain, name)
		})()),
		"appearance_node_step_x" => Some((|| {
			let obj = resolve_atom_case_offsets(module, platform, version, 0x02)?;
			let mob = resolve_atom_case_offsets(module, platform, version, 0x03)?;
			if obj.step_x.value != mob.step_x.value {
				return Err("obj and mob step_x offsets disagree".to_owned());
			}
			Ok(obj.step_x)
		})()),
		"appearance_node_step_y" => Some((|| {
			let obj = resolve_atom_case_offsets(module, platform, version, 0x02)?;
			let mob = resolve_atom_case_offsets(module, platform, version, 0x03)?;
			if obj.step_y.value != mob.step_y.value {
				return Err("obj and mob step_y offsets disagree".to_owned());
			}
			Ok(obj.step_y)
		})()),
		"appearance_turf_record_appearance" => Some(resolve_turf_record_offsets(module, platform, version).map(|o| o.appearance)),
		"appearance_turf_record_misc" => Some(resolve_turf_record_offsets(module, platform, version).map(|o| o.misc)),
		"appearance_turf_record_pinned" => Some(resolve_turf_record_offsets(module, platform, version).map(|o| o.pinned)),
		_ => None
	}
}

pub(super) fn module_slice(module: &Module, address: usize, len: usize) -> Option<&[u8]> {
	let offset = address.checked_sub(module.range_start())?;
	let end = offset.checked_add(len)?;
	module.range().get(offset..end)
}

pub(super) fn branch_target(module: &Module, opcode_at: usize, opcode_len: usize) -> Option<usize> {
	let disp_at = opcode_at.checked_add(opcode_len)?;
	let next = disp_at.checked_add(4)?;
	let bytes: [u8; 4] = module_slice(module, disp_at, 4)?.try_into().ok()?;
	let rel = i32::from_le_bytes(bytes);
	let target = next.checked_add_signed(rel as isize)?;
	module.is_executable(target).then_some(target)
}

fn resolve_appearance_unlink_tail(module: &Module, platform: Platform, version: (u32, u32)) -> Result<ResolvedRecipe, String> {
	let unlink = resolve(module, platform, version, "appearance_tree_unlink")?;
	let je_offset = match platform {
		Platform::Windows => 12,
		Platform::Linux if version.1 < builds::LINUX_FRAMELESS => 14,
		Platform::Linux => 17
	};
	let je_addr = unlink
		.checked_add(je_offset)
		.ok_or_else(|| "appearance_tree_unlink_tail branch address overflow".to_owned())?;
	if module_slice(module, je_addr, 2) != Some(&[0x0F, 0x84]) {
		return Err("appearance_tree_unlink does not branch to its threaded-list tail where expected".to_owned());
	}
	let tail = branch_target(module, je_addr, 2).ok_or_else(|| "appearance_tree_unlink_tail target is invalid".to_owned())?;
	let distance = tail
		.checked_sub(unlink)
		.ok_or_else(|| "appearance_tree_unlink_tail precedes appearance_tree_unlink".to_owned())?;
	if distance > 0x400 {
		return Err("appearance_tree_unlink_tail target is outside appearance_tree_unlink".to_owned());
	}
	Ok(ResolvedRecipe {
		value: tail,
		extraction_address: je_addr
	})
}

fn resolve_checked(module: &Module, platform: Platform, (version, build): (u32, u32), recipe: &Recipe) -> Result<ResolvedRecipe, String> {
	let name = recipe.name;

	check_supported(version, build)?;
	if build < recipe.versions.min {
		let first = platform
			.recipes()
			.iter()
			.filter(|other| other.name == name)
			.map(|other| other.versions.min)
			.min();
		return Err(format!(
			"could not find {name} (available from build {}, not on BYOND build {version}.{build})",
			first.unwrap_or(recipe.versions.min)
		));
	}

	resolve_with_trace(module, platform, (version, build), recipe).map_err(|err| format!("could not find {name} ({err})"))
}

fn module_and_build() -> Result<(Module, (u32, u32)), String> {
	let module = Module::current().map_err(|err| format!("could not locate BYOND core ({err})"))?;
	let build = byond_scan::version().map_err(|err| format!("could not read the BYOND version ({err})"))?;
	Ok((module, build))
}

/// Resolves the address of `name` in the running BYOND process using the recipe
/// for the current build.
///
/// Prefer [`find!`](crate::internals::registry::find) when `name` is a string
/// literal to validate it at compile time.
///
/// # Errors
///
/// Returns an error if BYOND's core library or version cannot be read, if
/// `name` has no recipe on this platform, if the running build is unsupported
/// or older than the recipe, or if the pattern cannot be found.
pub fn address(name: &str) -> Result<usize, String> {
	let (module, build) = module_and_build()?;
	resolve(&module, Platform::RUNNING, build, name)
}

pub const fn defines(name: &str) -> bool {
	byond_scan::defines(Platform::RUNNING.recipes(), name)
}

macro_rules! find {
	($name:literal) => {{
		const _: () = assert!($crate::registry::defines($name), concat!("the registry has no recipe called ", $name));
		$crate::registry::address($name)
	}};
}
pub(crate) use find;

/// Resolves a BYOND symbol by string literal name, returning
/// `Result<usize, String>` like `address`.
///
/// Validates at compile time that the target platform defines a recipe for the
/// given name, producing a compile error if it is missing.
#[cfg(feature = "internals")]
#[doc(hidden)]
#[macro_export]
macro_rules! __registry_find {
	($name:literal) => {{
		const _: () = assert!(
			$crate::internals::registry::defines($name),
			concat!("the registry has no recipe called ", $name)
		);
		$crate::internals::registry::address($name)
	}};
}

pub(crate) fn byond_build() -> Result<u32, String> {
	Ok(module_and_build()?.1 .1)
}

pub(crate) fn current_module_and_version() -> Result<(Module, (u32, u32)), String> {
	module_and_build()
}

#[cfg(test)]
mod tests {
	use super::*;

	const PLATFORMS: [Platform; 2] = [Platform::Linux, Platform::Windows];

	#[test]
	fn a_name_has_one_recipe_a_build() {
		for platform in PLATFORMS {
			let recipes = platform.recipes();
			for (index, recipe) in recipes.iter().enumerate() {
				assert!(
					recipe.versions.min <= recipe.versions.max,
					"{platform:?} {} has an empty range",
					recipe.name
				);
				for other in &recipes[index + 1..] {
					let apart = recipe.versions.max < other.versions.min || other.versions.max < recipe.versions.min;
					assert!(
						recipe.name != other.name || apart,
						"{platform:?} has two recipes for {} on some build: {:?} and {:?}",
						recipe.name,
						recipe.versions,
						other.versions
					);
				}
			}
		}
	}

	#[test]
	fn a_names_newest_recipe_has_no_last_build() {
		const ENDED: [(Platform, &str); 1] = [(Platform::Linux, "misc_intern")];
		for platform in PLATFORMS {
			for recipe in platform.recipes() {
				let newest = platform
					.recipes()
					.iter()
					.filter(|other| other.name == recipe.name)
					.map(|other| other.versions.max)
					.max();
				assert!(
					newest == Some(u32::MAX) || ENDED.contains(&(platform, recipe.name)),
					"{platform:?} {} ends at {newest:?}",
					recipe.name
				);
			}
		}
	}

	#[test]
	fn a_name_is_needed_from_its_first_build_to_its_last() {
		let needed = |name, build| needed(Platform::Linux, name, build);
		assert!(!needed("alist_table_count", builds::FIRST_516 - 1) && needed("alist_table_count", 5000));
		assert!(needed("misc_intern", 1643) && !needed("misc_intern", 1644));
		assert!(!needed("register_typepath", 1640) && needed("register_typepath", 1641));
		assert!(needed("appearance_send", 1645));
		assert!(!names(Platform::Windows).contains(&"misc_intern") && names(Platform::Linux).contains(&"misc_intern"));
	}

	#[test]
	fn a_lookup_takes_the_recipe_for_the_build() {
		let range = |name, build| {
			let versions = recipe_for(Platform::Linux, name, build).unwrap().versions;
			(versions.min, versions.max)
		};
		assert_eq!(range("get_variable", 1637), (1637, 1643));
		assert_eq!(range("get_variable", 1644), (1644, 1647));
		assert_eq!(range("get_variable", 1648), (1648, u32::MAX));
		assert_eq!(range("get_variable", 5000), (1648, u32::MAX));
		assert_eq!(
			range("get_variable", 1500),
			(1648, u32::MAX),
			"a build older than every range gets the first recipe, which refuses it"
		);
		assert_eq!(range("appearance_send", 1643), (1637, 1643));
		assert_eq!(range("appearance_send", 1645), (1644, u32::MAX));
		assert_eq!(
			range("misc_intern", 1700),
			(1637, 1643),
			"a build past a name's last range gets that last recipe"
		);
		assert!(recipe_for(Platform::Linux, "no_such_name", 1648).is_none());
	}

	#[test]
	fn an_unsupported_build_is_refused_before_any_lookup() {
		let module = Module::from_parts(0, 0x1000, &[0x90]);
		let unsupported = "unsupported BYOND build 514.1589: auxtools supports BYOND 515 from 515.1637 and 516 from 516.1648";
		assert_eq!(check_supported(514, 1589).unwrap_err(), unsupported);
		for (platform, version) in [
			(Platform::Linux, (514, 1589)),
			(Platform::Windows, (515, 1636)),
			(Platform::Linux, (515, 1636)),
			(Platform::Windows, (516, 1640)),
			(Platform::Linux, (517, 1700))
		] {
			let refused = resolve(&module, platform, version, "current_execution_context").unwrap_err();
			assert_eq!(refused, check_supported(version.0, version.1).unwrap_err());
		}
		assert!(check_supported(515, 1637).is_ok() && check_supported(516, 1648).is_ok());
		assert!(check_supported(516, builds::NEWEST_CHECKED + 100).is_ok());
	}

	#[test]
	fn a_supported_build_reports_the_name_it_could_not_find() {
		let module = Module::from_parts(0, 0x1000, &[0x90]);
		assert_eq!(
			resolve(&module, Platform::Linux, (515, 1637), "register_typepath").unwrap_err(),
			"could not find register_typepath (available from build 1641, not on BYOND build 515.1637)"
		);
		assert_eq!(
			resolve(&module, Platform::Linux, (516, 1689), "get_variable").unwrap_err(),
			"could not find get_variable (no match for: get_variable)"
		);
	}

	#[test]
	fn reordered_linux_holder_cases_match_by_identity_and_reject_mismatches() {
		let base = 0x1000usize;
		let irc = base + 0x40;
		let set_fn = base + 0x500;
		let mut buf = vec![0x90u8; 0x1000];
		let write_u32 = |buf: &mut [u8], addr: usize, val: u32| {
			buf[addr - base..addr - base + 4].copy_from_slice(&val.to_le_bytes());
		};
		let write_bytes = |buf: &mut [u8], addr: usize, bytes: &[u8]| {
			buf[addr - base..addr - base + bytes.len()].copy_from_slice(bytes);
		};

		let (obj_c, obj_t) = (0x7F8174u32, 0x7F8178u32);
		let (mob_c, mob_t) = (0x7F817Cu32, 0x7F8180u32);
		let (img_c, img_t) = (0x7F826Cu32, 0x7F8270u32);
		let (area_c, area_t) = (0x7F816Cu32, 0x7F8170u32);

		let img_handler = irc + 0x10;
		write_bytes(&mut buf, img_handler + 6, &[0x6A, 0x0D]);

		let obj_irc = irc + 0x40;
		write_bytes(&mut buf, obj_irc, &[0xF6, 0xC2, 0x12, 0x74, 0x00]);
		write_bytes(&mut buf, obj_irc + 5, &[0x3B, 0x05]);
		write_u32(&mut buf, obj_irc + 7, obj_c);
		write_bytes(&mut buf, obj_irc + 17, &[0x8B, 0x15]);
		write_u32(&mut buf, obj_irc + 19, obj_t);

		let mob_irc = irc + 0x80;
		write_bytes(&mut buf, mob_irc, &[0x83, 0xE2, 0x24, 0x0F, 0x84, 0, 0, 0, 0]);
		write_bytes(&mut buf, mob_irc + 9, &[0x3B, 0x05]);
		write_u32(&mut buf, mob_irc + 11, mob_c);
		write_bytes(&mut buf, mob_irc + 17, &[0x8B, 0x15]);
		write_u32(&mut buf, mob_irc + 19, mob_t);
		write_bytes(&mut buf, mob_irc + 28, &[0x6A, 0x03]);

		let img_irc = irc + 0xD0;
		write_bytes(&mut buf, img_irc, &[0x3B, 0x05]);
		write_u32(&mut buf, img_irc + 2, img_c);
		write_bytes(&mut buf, img_irc + 6, &[0x0F, 0x83]);
		let rel = (img_handler as isize - (img_irc + 12) as isize) as i32;
		write_u32(&mut buf, img_irc + 8, rel as u32);
		write_bytes(&mut buf, img_irc + 12, &[0x8B, 0x15]);
		write_u32(&mut buf, img_irc + 14, img_t);

		let write_case = |buf: &mut [u8], addr: usize, count: u32, table: u32| {
			write_bytes(buf, addr, &[0x3B, 0x15]);
			write_u32(buf, addr + 2, count);
			write_bytes(buf, addr + 6, &[0x0F, 0x83, 0, 0, 0, 0, 0xA1]);
			write_u32(buf, addr + 13, table);
		};
		let case_area = set_fn + 0x40;
		let case_img = set_fn + 0x80;
		let case_mob = set_fn + 0xC0;
		let case_obj = set_fn + 0x100;
		write_case(&mut buf, case_area, area_c, area_t);
		write_case(&mut buf, case_img, img_c, img_t);
		write_case(&mut buf, case_mob, mob_c, mob_t);
		write_case(&mut buf, case_obj, obj_c, obj_t);

		let module = Module::from_parts(0, base, Box::leak(buf.clone().into_boxed_slice()));
		assert_eq!(resolve_linux_late_holder_case(&module, set_fn, irc, 0x02), Ok(case_obj));
		assert_eq!(resolve_linux_late_holder_case(&module, set_fn, irc, 0x03), Ok(case_mob));
		assert_eq!(resolve_linux_late_holder_case(&module, set_fn, irc, 0x0D), Ok(case_img));
		assert_eq!(resolve_linux_late_holder_case(&module, set_fn, irc, 0x04), Ok(case_area));

		let mut bad = buf;
		write_case(&mut bad, case_obj, 0x7F9994, 0x7F9998);
		let bad_module = Module::from_parts(0, base, Box::leak(bad.into_boxed_slice()));
		assert!(resolve_linux_late_holder_case(&bad_module, set_fn, irc, 0x02).is_err());
		assert!(resolve_linux_late_holder_case(&bad_module, set_fn, irc, 0x04).is_err());
	}

	#[test]
	fn turf_pinned_check_matches_expected_branch_and_skips_relocated_false_matches() {
		let late_linux = [
			0xE8, 0x80, 0x78, 0x9E, 0x00, 0x85, 0xC0, 0x80, 0x7D, 0x08, 0x00, 0x74, 0x05, 0x80, 0x7A, 0x10, 0x00, 0x75, 0x04, 0x80, 0x78, 0x10, 0x00,
			0x74, 0x12
		];
		assert_eq!(turf_pinned_check(&late_linux, Platform::Linux, 1689), Some((19, 0x10)));
		assert_eq!(turf_pinned_check(&late_linux, Platform::Linux, 1644), Some((19, 0x10)));

		let early_linux = [
			0xE8, 0x80, 0x78, 0x9E, 0x00, 0x85, 0xC0, 0x80, 0x7D, 0x08, 0x00, 0x75, 0x05, 0x80, 0x78, 0x10, 0x00, 0x74, 0x04, 0x80, 0x7A, 0x14, 0x00,
			0x75, 0x08
		];
		assert_eq!(turf_pinned_check(&early_linux, Platform::Linux, 1637), Some((19, 0x14)));
		assert_eq!(turf_pinned_check(&early_linux, Platform::Linux, 1643), Some((19, 0x14)));

		let windows = [
			0xE8, 0x80, 0x78, 0x9E, 0x00, 0x85, 0xC0, 0x80, 0x7D, 0x08, 0x00, 0x0F, 0x85, 0x01, 0x00, 0x00, 0x00, 0x80, 0x78, 0x10, 0x00, 0x74, 0x04,
			0x80, 0x7B, 0x10, 0x00, 0x0F, 0x85, 0x20, 0x00, 0x00, 0x00
		];
		assert_eq!(turf_pinned_check(&windows, Platform::Windows, 1689), Some((23, 0x10)));
		assert_eq!(turf_pinned_check(&windows, Platform::Windows, 1637), Some((23, 0x10)));

		assert_eq!(turf_pinned_check(&[0x80, 0x78, 0x10, 0x00, 0x74], Platform::Linux, 1689), None);
		assert_eq!(turf_pinned_check(&[0x80, 0x7A, 0x10, 0x00, 0x75], Platform::Linux, 1637), None);
		assert_eq!(
			turf_pinned_check(&[0x80, 0x7B, 0x10, 0x00, 0x0F, 0x85, 0x20, 0x00, 0x00], Platform::Windows, 1689),
			None
		);
		assert_eq!(
			turf_pinned_check(&[0xE8, 0x80, 0x78, 0x9E, 0x00, 0x90, 0x90], Platform::Linux, 1689),
			None
		);
	}
}

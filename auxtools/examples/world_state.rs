//! Per-world state and lifecycle hooks. `/proc/remember_settings(settings)`
//! stores a settings datum, and `/proc/setting(name)` reads a variable from
//! it. `/proc/tag_id(tag)` assigns each distinct string a sequential number
//! (`1`, `2`, ...), and `/proc/worlds_seen()` counts how many worlds this
//! library has been initialized in.
//!
//! BYOND is 32-bit, so build with a 32-bit target:
//!
//! ```sh
//! cargo build --release --example world_state --target i686-unknown-linux-gnu
//! # or on Windows:
//! cargo build --release --example world_state --target i686-pc-windows-msvc
//! ```
//!
//! This produces `libworld_state.so` on Linux and `world_state.dll` on Windows
//! under `target/<target>/release/examples/`. In a library of your own, set
//! `[lib] crate-type = ["cdylib"]`.
//!
//! On the DM side, use `"world_state.dll"` on Windows instead of
//! `"./libworld_state.so"`, and call `call_ext(lib, "auxtools_shutdown")()` in
//! `/world/Del()` and before `/world/Reboot()`.
//!
//! ```dm
//! /proc/remember_settings(settings)
//! 	CRASH("world_state is not loaded")
//!
//! /proc/setting(name)
//! 	CRASH("world_state is not loaded")
//!
//! /proc/tag_id(tag)
//! 	CRASH("world_state is not loaded")
//!
//! /proc/worlds_seen()
//! 	CRASH("world_state is not loaded")
//!
//! /datum/settings
//! 	var/difficulty = "hard"
//!
//! /world/New()
//! 	. = ..()
//! 	if(call_ext("./libworld_state.so", "auxtools_init")() == "SUCCESS")
//! 		remember_settings(new /datum/settings)
//! 		world.log << setting("difficulty") // "hard"
//! 		world.log << tag_id("red") // 1
//! ```

use std::{
	cell::{Cell, RefCell},
	collections::HashMap
};

use auxtools::*;

// `ByondCell` stores BYOND-thread state in a `static`, even types like `Value`
// that are neither `Send` nor `Sync`. Accessing it requires a `Byond` token,
// which only BYOND's thread can hold.
static SETTINGS: ByondCell<RefCell<Option<Value>>> = ByondCell::new(|| RefCell::new(None));
static TAG_IDS: ByondCell<RefCell<Option<HashMap<String, u32>>>> = ByondCell::new(|| RefCell::new(None));
static WORLDS_SEEN: ByondCell<Cell<u32>> = ByondCell::new(|| Cell::new(0));

// Runs on every `auxtools_init`, once per world.
#[init(world)]
fn start_world(byond: Byond) -> Result<(), String> {
	let seen = WORLDS_SEEN.get(byond).map_err(|e| e.to_string())?;
	seen.set(seen.get() + 1);
	Ok(())
}

// Runs on every `auxtools_shutdown`. A `Value` kept past its world may refer
// to nothing or to another object, so drop stored values and clear per-world
// state here so the next world starts fresh.
#[shutdown(world)]
fn end_world(byond: Byond) {
	if let Ok(settings) = SETTINGS.get(byond) {
		drop(settings.take());
	}
	if let Ok(ids) = TAG_IDS.get(byond) {
		ids.take();
	}
}

#[hook("/proc/remember_settings")]
fn remember_settings(byond: Byond, settings: Value) -> DMResult<()> {
	// Dropping a `Value` can delete its object and run DM `Del` code that calls
	// back into this library, so drop the old settings only after the `RefCell`
	// borrow ends.
	drop(SETTINGS.get(byond)?.replace(Some(settings)));
	Ok(())
}

#[hook("/proc/setting")]
fn setting(byond: Byond, name: String) {
	let settings = SETTINGS.get(byond)?.borrow().clone();
	match settings {
		Some(settings) => settings.get(name.as_str()),
		// `Err(runtime!(...))` makes the DM proc return `null` and passes the
		// message to `/proc/auxtools_stack_trace` if the world defines it.
		None => Err(runtime!("remember_settings() has not been called in this world"))
	}
}

#[hook("/proc/tag_id")]
fn tag_id(byond: Byond, tag: String) -> DMResult<u32> {
	let mut ids = TAG_IDS.get(byond)?.borrow_mut();
	let ids = ids.get_or_insert_with(HashMap::new);
	let next = ids.len() as u32 + 1;
	Ok(*ids.entry(tag).or_insert(next))
}

#[hook("/proc/worlds_seen")]
fn worlds_seen(byond: Byond) -> DMResult<u32> {
	Ok(WORLDS_SEEN.get(byond)?.get())
}

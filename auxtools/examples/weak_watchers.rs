//! Holds weak references to DM datums across calls. `/proc/watch(datum)`
//! registers a datum, and `/proc/notify_watchers(message)` calls
//! `on_notify(message)` on every registered datum that still exists, dropping
//! deleted ones and returning how many were notified.
//!
//! BYOND is 32-bit, so build with a 32-bit target:
//!
//! ```sh
//! cargo build --release --example weak_watchers --target i686-unknown-linux-gnu
//! # or on Windows:
//! cargo build --release --example weak_watchers --target i686-pc-windows-msvc
//! ```
//!
//! This produces `libweak_watchers.so` on Linux and `weak_watchers.dll` on
//! Windows under `target/<target>/release/examples/`. In a library of your own,
//! set `[lib] crate-type = ["cdylib"]`.
//!
//! Watched datum types must declare `var/__auxtools_weakref_id`. Because weak
//! references do not keep a datum alive, the world must hold its own reference
//! to any watcher it wants notified. Deleted or unreferenced datums are
//! dropped on the next `notify_watchers` call.
//!
//! On the DM side, use `"weak_watchers.dll"` on Windows instead of
//! `"./libweak_watchers.so"`, and call `call_ext(lib, "auxtools_shutdown")()`
//! in `/world/Del()` and before `/world/Reboot()`.
//!
//! ```dm
//! /proc/watch(datum)
//! 	CRASH("weak_watchers is not loaded")
//!
//! /proc/notify_watchers(message)
//! 	CRASH("weak_watchers is not loaded")
//!
//! /datum/watcher
//! 	var/__auxtools_weakref_id
//! 	proc/on_notify(message)
//! 		world.log << "[src] heard [message]"
//!
//! var/global/datum/watcher/watcher
//!
//! /world/New()
//! 	. = ..()
//! 	if(call_ext("./libweak_watchers.so", "auxtools_init")() == "SUCCESS")
//! 		watcher = new
//! 		watch(watcher)
//! 		notify_watchers("hello")
//! ```

use std::sync::Mutex;

use auxtools::*;

// A `WeakValue` holds no reference, so it is `Send` and `Sync` and can live in
// a `static` behind a `Mutex`.
static WATCHERS: Mutex<Vec<WeakValue>> = Mutex::new(Vec::new());

// Converting the argument to a `WeakValue` requires `var/__auxtools_weakref_id`
// on the datum's type, where auxtools stores the datum's ID.
#[hook("/proc/watch")]
fn watch(watcher: WeakValue) -> DMResult<()> {
	WATCHERS.lock().unwrap().push(watcher);
	Ok(())
}

#[hook("/proc/notify_watchers")]
fn notify_watchers(byond: Byond, message: Value) -> DMResult<u32> {
	// Drop the lock before calling DM. `on_notify` can call back into this
	// library (for example, `watch()`), which would deadlock if the lock were
	// still held.
	let watchers = std::mem::take(&mut *WATCHERS.lock().unwrap());
	let mut alive = Vec::new();
	for watcher in watchers {
		// `upgrade` returns `None` once the datum is deleted.
		if let Some(datum) = watcher.upgrade(byond) {
			let _ = datum.call("on_notify", (&message,));
			alive.push(watcher);
		}
	}
	let notified = alive.len() as u32;
	WATCHERS.lock().unwrap().extend(alive);
	Ok(notified)
}

// Watchers belong to the world that is ending.
#[shutdown(world)]
fn forget_watchers(_: Byond) {
	WATCHERS.lock().unwrap().clear();
}

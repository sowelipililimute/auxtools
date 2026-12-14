//! List helper hooks for DM. `/proc/sum_numbers(list)` totals the numeric
//! elements in a list and skips the rest. `/proc/filter_by_var(things,
//! var_name, wanted)` returns a new list of items whose `var_name` variable
//! matches `wanted`.
//!
//! BYOND is 32-bit, so build with a 32-bit target:
//!
//! ```sh
//! cargo build --release --example list_queries --target i686-unknown-linux-gnu
//! # or on Windows:
//! cargo build --release --example list_queries --target i686-pc-windows-msvc
//! ```
//!
//! This produces `liblist_queries.so` on Linux and `list_queries.dll` on
//! Windows under `target/<target>/release/examples/`. In a library of your own,
//! set `[lib] crate-type = ["cdylib"]`.
//!
//! On the DM side, use `"list_queries.dll"` on Windows instead of
//! `"./liblist_queries.so"`, and call `call_ext(lib, "auxtools_shutdown")()` in
//! `/world/Del()` and before `/world/Reboot()`.
//!
//! ```dm
//! /proc/sum_numbers(list)
//! 	CRASH("list_queries is not loaded")
//!
//! /proc/filter_by_var(things, var_name, wanted)
//! 	CRASH("list_queries is not loaded")
//!
//! /datum/item
//! 	var/kind
//!
//! /world/New()
//! 	. = ..()
//! 	if(call_ext("./liblist_queries.so", "auxtools_init")() == "SUCCESS")
//! 		world.log << sum_numbers(list(1, 2, "x", 3.5, null)) // 6.5
//! 		var/datum/item/a = new()
//! 		var/datum/item/b = new()
//! 		var/datum/item/c = new()
//! 		a.kind = "tool"
//! 		c.kind = "tool"
//! 		var/list/tools = filter_by_var(list(a, b, 7, c), "kind", "tool") // list(a, c)
//! ```

use auxtools::*;

// Typing the parameter as `List` rejects non-list arguments automatically:
// the proc returns `null` without raising a BYOND runtime error, and
// auxtools passes the conversion error to `/proc/auxtools_stack_trace` if
// defined.
#[hook("/proc/sum_numbers")]
fn sum_numbers(list: List) -> DMResult<f32> {
	Ok(list.iter().filter_map(|item| item.as_number().ok()).sum())
}

// A hook receives the `Byond` token needed by `byond.new_list()` by declaring
// a `Byond` parameter. Prefer `byond_string!("name")` for a variable name
// known at compile time, and pass a `&str` when the name arrives at run time.
#[hook("/proc/filter_by_var")]
fn filter_by_var(byond: Byond, things: List, var_name: String, wanted: Value) -> DMResult<List> {
	let found = byond.new_list()?;
	for thing in things.iter() {
		// `get` returns `Err` if an item has no such variable (for example, a
		// number), so `is_ok_and` skips it. `==` checks identity (the same
		// datum, number, or string), not DM's `==`.
		if thing.get(var_name.as_str()).is_ok_and(|value| value == wanted) {
			found.append(&thing)?;
		}
	}
	Ok(found)
}

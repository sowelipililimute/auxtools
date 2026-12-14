//! Reports bad input from a hook through `/proc/auxtools_stack_trace`, isolates
//! panics from code you do not control, and logs BYOND runtime errors.
//! `/proc/turf_at("x,y,z")` parses three coordinates and returns that turf.
//! `/proc/ratios(pairs)` divides each `list(numerator, denominator)` pair and
//! turns per-pair panics into `null`. A `#[runtime_handler]` observes BYOND
//! runtime errors before BYOND handles them.
//!
//! BYOND is 32-bit, so build with a 32-bit target:
//!
//! ```sh
//! cargo build --release --example error_handling --target i686-unknown-linux-gnu
//! # or on Windows:
//! cargo build --release --example error_handling --target i686-pc-windows-msvc
//! ```
//!
//! This produces `liberror_handling.so` on Linux and `error_handling.dll` on
//! Windows under `target/<target>/release/examples/`. In a library of your own,
//! set `[lib] crate-type = ["cdylib"]`.
//!
//! When a hook returns `Err`, BYOND does not raise or log a runtime error and
//! DM's `try`/`catch` catches nothing. The proc returns `null`, and auxtools
//! passes the error or uncaught-panic message to
//! `/proc/auxtools_stack_trace(msg)` if the world defines it, appending
//! ` HookPath: ` and the hook's path.
//!
//! On the DM side, use `"error_handling.dll"` on Windows instead of
//! `"./liberror_handling.so"`, and call `call_ext(lib, "auxtools_shutdown")()`
//! in `/world/Del()` and before `/world/Reboot()`.
//!
//! ```dm
//! /proc/auxtools_stack_trace(msg)
//! 	world.log << "error: [msg]"
//!
//! /proc/turf_at(coordinates)
//! 	CRASH("error_handling is not loaded")
//!
//! /proc/ratios(pairs)
//! 	CRASH("error_handling is not loaded")
//!
//! /world/New()
//! 	maxx = 5
//! 	maxy = 5
//! 	maxz = 1
//! 	. = ..()
//! 	if(call_ext("./liberror_handling.so", "auxtools_init")() == "SUCCESS")
//! 		world.log << (turf_at("2, 3, 1") == locate(2, 3, 1))
//! 		var/list/out = ratios(list(list(1, 2), list(1, 0), list(3, 3))) // list(0.5, null, 1)
//! ```

use auxtools::*;

#[hook("/proc/turf_at")]
fn turf_at(byond: Byond, coordinates: String) {
	let parts: Vec<&str> = coordinates.split(',').map(str::trim).collect();
	let [x, y, z] = parts.as_slice() else {
		// `runtime!` formats like `format!` with two or more arguments and
		// leaves `{}` literal with one. Returning `Err` neither raises nor logs
		// a BYOND runtime error and is not caught by `try`/`catch`. Instead,
		// the proc returns `null` and auxtools passes the message to
		// `/proc/auxtools_stack_trace(msg)` if defined.
		return Err(runtime!("expected \"x,y,z\", got {:?}", coordinates));
	};
	let parse = |part: &str| part.parse::<u32>().map_err(|error| runtime!("bad coordinate {:?}: {}", part, error));
	// `byond.turf` returns an error for out-of-bounds coordinates, including
	// `0`.
	byond.turf(parse(x)?, parse(y)?, parse(z)?)
}

// Stands in for a library function you do not control that panics on bad input.
fn ratio(numerator: f32, denominator: f32) -> f32 {
	assert!(denominator != 0.0, "division by zero");
	numerator / denominator
}

#[hook("/proc/ratios")]
fn ratios(pairs: List) -> DMResult<Vec<Option<f32>>> {
	let mut results = Vec::new();
	let mut failures = Vec::new();
	for (index, pair) in pairs.iter().enumerate() {
		let mut pair = pair.as_list()?.iter();
		let (Some(numerator), Some(denominator)) = (pair.next(), pair.next()) else {
			return Err(runtime!("pair {} does not have two numbers", index + 1));
		};
		let (numerator, denominator) = (numerator.as_number()?, denominator.as_number()?);
		// Isolate each pair so one panic does not fail the whole call through
		// the hook's panic handler. Rust's panic hook still prints the panic to
		// standard error.
		match catch_panic(|| ratio(numerator, denominator)) {
			Ok(result) => results.push(Some(result)),
			Err(payload) => {
				results.push(None);
				failures.push(format!("pair {}: {}", index + 1, panic_message(&*payload)));
			}
		}
	}
	if !failures.is_empty() {
		eprintln!("ratios: {}", failures.join("; "));
	}
	Ok(results)
}

// Receives every BYOND runtime error message before BYOND handles it. A real
// library can write it to its own log instead of standard error.
#[runtime_handler]
fn log_runtime(_: Byond, message: &str) {
	eprintln!("BYOND runtime: {message}");
}

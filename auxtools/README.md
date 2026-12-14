# auxtools

The `auxtools` crate lets you write native Rust extensions for BYOND. You can hook DM procs, expose
native functions, read and modify BYOND values, lists, and strings, call DM procs, and handle
lifecycle events and runtime errors. The safe API is built around a `Byond` token. Library code
without `unsafe` cannot cause undefined behavior through auxtools or make auxtools panic, and
fallible operations return `Err`.

See the [API documentation](https://docs.rs/auxtools) for the Rust API reference and the
[user guide](https://github.com/auxtools/auxtools/blob/master/docs/rust-library.md) for lifecycle,
error handling, and thread-safety rules.

## Setup

BYOND is 32-bit, so build your crate as a `cdylib` targeting `i686-unknown-linux-gnu` or
`i686-pc-windows-msvc`. The minimum supported Rust version is 1.88.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
auxtools = "4"

[profile.dev.package.byond-scan]
opt-level = 3
```

Keep `[profile.dev.package.byond-scan]` at `opt-level = 3` so the first `auxtools_init` call in dev
builds finishes in a fraction of a second instead of several seconds.

## Example

A `#[hook]` replaces a DM proc's body with a Rust function once DM calls `auxtools_init`:

```rust
use auxtools::*;

#[hook("/proc/add_one")]
fn add_one(x: f32) -> DMResult<f32> {
	Ok(x + 1.0)
}
```

On the DM side, declare the hooked proc and `/proc/auxtools_stack_trace(msg)`, call `auxtools_init`
on startup, and call `auxtools_shutdown` before rebooting or exiting:

```dm
/proc/add_one(x)
	CRASH("mylib is not loaded")

/proc/auxtools_stack_trace(msg)
	CRASH(msg)

/proc/mylib()
	return world.system_type == MS_WINDOWS ? "mylib.dll" : "./libmylib.so"

/world/New()
	var/result = call_ext(mylib(), "auxtools_init")()
	if(result != "SUCCESS")
		world.log << "mylib: [result]"
	. = ..()

/world/Reboot()
	call_ext(mylib(), "auxtools_shutdown")()
	. = ..()

/world/Del()
	call_ext(mylib(), "auxtools_shutdown")()
	. = ..()
```

## Core API

**The `Byond` token and `ByondCell<T>`.** Calls into BYOND start from a `Byond` token, which
auxtools passes to hooks, lifecycle and runtime-handler callbacks, `run_on_byond_thread` closures,
and `byond_ffi_fn!` functions that ask for one. Store BYOND-thread state in a `static`
`ByondCell<T>` without `thread_local!` and access it with `cell.get(byond)`.

**Hooks and FFI functions.** Use `#[hook]` to replace a DM proc when `auxtools_init` runs, or
`Byond::hook`, `Byond::unhook`, and `Byond::clear_hooks` to add and remove hooks dynamically. Hook
parameters convert DM arguments in order, and you can also request a `Byond` token, `#[src]`,
`#[usr]`, or `#[args]` (`&[Value]`). Use `byond_ffi_fn!` to expose a native function directly.

**Values, lists, strings, and procs.** Create `Value`, `List`, `StringRef`, and `Proc` handles
through `Byond`, then call methods on them directly without passing the token again. Read and write
variables by string or `byond_string!`, work with lists by 1-based `ListIndex` or key, look up
turfs, and call DM procs with Rust arguments.

**Lifecycle and runtime errors.** Register callbacks with `#[init(library)]`, `#[init(world)]`,
`#[shutdown(world)]`, `#[shutdown(library)]`, and `#[runtime_handler]`. Fallible operations return
`DMResult<T>`, using `Error` and `ErrorKind` to classify failures and `runtime!` to create custom
errors.

**Background threads.** Call `run_on_byond_thread` from any thread to schedule a closure that runs
on BYOND's thread with a `Byond` token, repeating until it returns `ControlFlow::Break(())`.

## More examples

More complete examples are in
[`auxtools/examples`](https://github.com/auxtools/auxtools/tree/master/auxtools/examples). Build
any example with `cargo build --release --example NAME --target i686-unknown-linux-gnu` and check
the top comment of each file for the matching DM code:

- [`text_distance.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/text_distance.rs):
  exposing a native function with `byond_ffi_fn!` and `#[hook]`
- [`list_queries.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/list_queries.rs):
  reading and building lists
- [`weak_watchers.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/weak_watchers.rs):
  keeping `WeakValue`s across calls
- [`world_state.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/world_state.rs):
  storing per-world state in `ByondCell` with `#[init]` and `#[shutdown]`
- [`error_handling.rs`](https://github.com/auxtools/auxtools/blob/master/auxtools/examples/error_handling.rs):
  working with runtime errors, `catch_panic`, and `#[runtime_handler]`

## License

Licensed under the [MIT License](https://github.com/auxtools/auxtools/blob/master/LICENSE).

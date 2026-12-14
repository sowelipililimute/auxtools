# The `auxtools` Rust library

The `auxtools` crate lets you write native Rust libraries that hook DM procs, read and modify BYOND
values, lists, and strings, call DM procs, and subscribe to runtime errors. Its safe API requires
no `unsafe` code and returns failures as `Err` rather than panicking. For supported BYOND builds,
see [Supported BYOND builds](../README.md#supported-byond-builds), and for an overview of auxtools,
see [README.md](../README.md).

## Setup

Add `auxtools` from crates.io and build your crate as a 32-bit `cdylib` targeting
`i686-unknown-linux-gnu` or `i686-pc-windows-msvc` (minimum supported Rust version: `1.88`):

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
auxtools = "4"

[profile.dev.package.byond-scan]
opt-level = 3
```

Keep `opt-level = 3` under `[profile.dev.package.byond-scan]`. Without it, dev builds compile
`byond-scan` unoptimized and the first `auxtools_init` call takes several seconds instead of a
fraction of a second.

## Writing a hook

A `#[hook]` replaces a DM proc's body with a Rust function once DM calls `auxtools_init`:

```rust
use auxtools::*;

#[hook("/proc/add_one")]
fn add_one(x: f32) -> DMResult<f32> {
	Ok(x + 1.0)
}
```

Hook parameters are explicit. Include a `Byond` parameter when your hook needs to call into BYOND,
mark `src` with `#[src]`, `usr` with `#[usr]`, or the full argument slice with
`#[args] all: &[Value]`, and list any remaining parameters to convert DM arguments in order.
Arguments convert through `FromValue` (`Value`, `&Value`, `f32`, `i32`, `u32`, `bool`, `String`,
`StringRef`, `List`, `WeakValue`, and `Option<T>`). Return `DMResult<T>` for any `T` implementing
`IntoValue`, or omit the return type to default to `DMResult<Value>`.

To install hooks at runtime instead of using `#[hook]`, pass a `ProcHook`
(`fn(Byond, &HookCall) -> DMResult<Value>`) to `Byond::hook`, and remove them with `Byond::unhook`
or `Byond::clear_hooks`. `HookCall` gives access to `src()`, `usr()`, `args()`, and `proc_path()`.
To expose a standalone native function instead of hooking a DM proc, use `byond_ffi_fn!`, which
can also take a `Byond` parameter.

On the DM side, declare each hooked proc, define `/proc/auxtools_stack_trace(msg)` for error
reporting, call `auxtools_init` before invoking hooks, and call `auxtools_shutdown` before
rebooting or exiting:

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

## Working with BYOND values and procs

Every call into BYOND starts from a `Byond` token, a zero-sized `Copy` value that proves your code
is running on BYOND's thread after initialization. Values and handles created from `Byond`
(`Value`, `List`, `StringRef`, and `Proc`) carry `.byond()`, so calling methods on them does not
require passing the token again.

**Values and strings.** `Byond` provides `null()`, `world()`, `global()`, and `number(f32)`
infallibly, and `value(x)` for any type implementing `IntoValue` (`Value`, `&Value`, `()`, `f32`,
`i32`, `u32`, `bool`, `&str`, `&String`, `String`, `List`, `&List`, `StringRef`, `&StringRef`,
`Option<T>`, and `Vec<T>`). Create BYOND strings and string references with `string`,
`string_bytes`, `string_ref`, and `string_ref_bytes`, and look up turfs with `turf` and
`turf_by_id`.

**Variable names.** Methods that take a variable name accept any `IntoVarName`: `&VarName`, `&str`,
`&String`, `StringRef`, or `&StringRef`. For repeated access to the same variable, use
`byond_string!("name")` to produce a `&'static VarName`.

**Lists.** Create lists with `Byond::new_list` and `Byond::new_list_with_len`. Read and write
1-based positional elements with `List::get` and `List::set` using a `ListIndex` (constructed with
`ListIndex::new` or from `NonZeroU32`), and read or write associative entries with `List::get_key`
and `List::set_key` (an `/alist` uses keys only, including numeric keys). Use `append`, `remove`,
`len`, and `iter` to modify and traverse lists.

**Procs.** Look up procs with `Byond::proc`, `Byond::proc_override`, `Byond::proc_overrides`, and
`Byond::proc_by_id`. Proc calls accept arguments implementing `IntoArgs`: `()`, tuples of up to
eight `IntoValue` values, arrays and array references, slices, and `Vec`s. A `Proc` also exposes
`file_name()`, `bytecode()`, and the `unsafe` methods `bytecode_ref()` and `set_bytecode()`.
`ProcId` and `StringId` (with `new()` and `index()`) are available at the crate root.

## Lifecycle, error handling, and threads

**Lifecycle.** `auxtools_init` returns `"SUCCESS"` on success or `"FAILED (...)"` with a reason.
Register lifecycle callbacks with `#[init(library)]`, `#[init(world)]`, `#[shutdown(world)]`, and
`#[shutdown(library)]`, each taking a `Byond` token. Returning `Err` from an `#[init]` function
causes `auxtools_init` to fail.

A `Value` can stay alive across calls on BYOND's thread, but after its world ends it may refer to
nothing or to a different object. Drop stored values in a `#[shutdown(world)]` callback, or store a
`WeakValue` instead.

**Error handling.** Fallible operations return `DMResult<T>` (defaulting to `DMResult<Value>`),
with errors represented by `Error`. Inspect errors with `Error::kind` and `Error::message`, or
construct them with `Error::new(kind, message)` and the `runtime!` macro. Returning `Err` or
panicking inside a hook (other than a raw hook) is caught before unwinding into BYOND: the proc
returns `null`, and the message goes to `/proc/auxtools_stack_trace`. To subscribe to DM runtime
errors, add a `#[runtime_handler]` function taking a `Byond` and the message (`fn(Byond, &str)`).

**Threads and state.** `Byond` is neither `Send` nor `Sync`, and `Value`, `List`, `StringRef`, and
`Proc` are not `Send`. Hooks, lifecycle callbacks, `#[runtime_handler]` callbacks,
`run_on_byond_thread` work, and `byond_ffi_fn!` functions that request one all receive a `Byond`
token. Elsewhere on BYOND's thread, call `Byond::try_new()` to get a token.

To store BYOND-thread state in a `static` without `thread_local!`, wrap it in `ByondCell<T>`.
`ByondCell::new` is a `const fn` that takes an initializer function, which runs on BYOND's thread
the first time `cell.get(byond)` is called. `ByondCell<T>` is `Sync` for any `T`, and
`cell.get(byond)` returns `DMResult<&T>`, failing with `ErrorKind::ReentrantInit` only if the
initializer re-enters the same cell while it is running.

To run work on BYOND's thread from any other thread, call `run_on_byond_thread` with a
`FnMut(Byond) -> ControlFlow<()> + Send + 'static` closure. The closure runs before the next proc
call and repeats before each later proc call until it returns `ControlFlow::Break(())`. Shutdown
clears any pending work.

## Raw proc hooks

A raw hook replaces a DM proc with an `unsafe extern "C"` function that takes BYOND's raw values
directly. Install one with `Proc::hook_raw`, for example from an `#[init(world)]` function:

```rust
use auxtools::{
	init,
	raw_types::values::{Value as RawValue, ValueData, ValueTag},
	Byond, ProcId, Value
};

const PROC_TYPE_ARGLIST: u32 = 0x08;

unsafe extern "C" fn add_one(
	out: *mut RawValue,
	_src: RawValue,
	_usr: RawValue,
	args: *const RawValue,
	arg_count: u32,
	proc_type: u32,
	_override_depth: u32,
	_proc_id: ProcId
) -> u8 {
	if proc_type & PROC_TYPE_ARGLIST != 0 || arg_count < 1 || (*args).tag != ValueTag::Number {
		return 0;
	}
	let number = (*args).data.number;
	for i in 0..arg_count as usize {
		drop(Value::from_raw_owned(*args.add(i)));
	}
	*out = RawValue {
		tag: ValueTag::Number,
		data: ValueData { number: number + 1.0 }
	};
	1
}

#[init(world)]
fn install_raw_hooks(byond: Byond) -> Result<(), String> {
	let proc = byond.proc("/proc/add_one").ok_or("missing /proc/add_one")?;
	unsafe { proc.hook_raw(add_one) }.map_err(|e| e.to_string())
}
```

Return `1` when your hook handled the call, or any other value to let BYOND run the proc's DM code
instead. When returning `1`, write a value into `out` that owns one reference (numbers need none,
while for a string or other reference-counted value you copy `Value::raw` and pass the `Value` to
`std::mem::forget`) and release each of the `arg_count` arguments once, for example with
`drop(Value::from_raw_owned(arg))`. When returning any other value, leave `out` untouched and
release nothing, because BYOND runs the proc with those same arguments. A call with bit `0x08` set
in `proc_type` comes from `arglist()` and passes the list itself rather than expanded arguments, so
return `0` if your hook does not expand it.

Remove a raw hook with `Proc::unhook` or `Byond::unhook`. Shutdown removes all hooks, and raw hooks
are not reinstalled automatically, so install them in `#[init(world)]` for each world. A raw hook
receives no `Byond` token, and a panic inside one aborts the process.

## Examples

Complete example libraries live in [`auxtools/examples`](../auxtools/examples). Build any of them
with `cargo build --release --example NAME --target i686-unknown-linux-gnu`, and check the top
comment of each file for the DM side:

- [`text_distance.rs`](../auxtools/examples/text_distance.rs): a native function exposed with
  `byond_ffi_fn!` and with `#[hook]`
- [`list_queries.rs`](../auxtools/examples/list_queries.rs): reading and building lists
- [`weak_watchers.rs`](../auxtools/examples/weak_watchers.rs): keeping `WeakValue`s across calls
- [`world_state.rs`](../auxtools/examples/world_state.rs): state for one world in `ByondCell`s,
  with `#[init]` and `#[shutdown]`
- [`error_handling.rs`](../auxtools/examples/error_handling.rs): runtime errors, `catch_panic`, and
  `#[runtime_handler]`

[`tests/auxtest`](../tests/auxtest) and its host world in
[`tests/auxtest_host`](../tests/auxtest_host) exercise most of the public API.

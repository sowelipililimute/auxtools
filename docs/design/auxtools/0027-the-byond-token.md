# The `Byond` token and `ByondCell`

A `Byond` token proves two invariants: execution is on BYOND's thread, and auxtools' library
initialization (finding BYOND's functions and installing its detours) has succeeded. It does not
prove that `auxtools_full_shutdown` has not run: `Byond::try_new` refuses after a full shutdown, but
tokens can still exist (`Value::byond` and `Proc::byond` produce one from a `Value` or `Proc` kept
from before, and `#[shutdown(library)]` callbacks receive one after full shutdown). Because `Byond`
is neither `Send` nor `Sync`, it cannot leave BYOND's thread, so holding one guarantees that calling
BYOND cannot race BYOND or dereference a null function pointer. The rest of the API relies on that
guarantee alone for memory safety.

## Initialization, not a live world

A `Byond` token does not guarantee that a world is live. Libraries can retain tokens and `Value`s
across a world's end, and shutdown can run while a hook is still on the stack (a hook can call DM
code that calls `auxtools_shutdown`). Operations that read per-world state therefore check for it
themselves (see [state that ends with a world](0028-state-that-ends-with-a-world.md)).

A token kept past `auxtools_full_shutdown` stays safe for two reasons. BYOND's function pointers
remain valid while the library is loaded, and calls into BYOND that can raise a BYOND runtime error
stop reaching BYOND once the runtime detour is disabled. Those calls rely on the runtime detour to
turn a BYOND runtime error into a failed return, because without it the error would unwind through
Rust frames. Full shutdown disables the detour, so from then on the C++ wrappers (each starting with
`INTERCEPT_RUNTIMES`, which checks `runtime_detour_enabled`) return failure without calling BYOND,
and the Rust operations built on them return `Err`. The `call_proc_by_id` wrapper never intercepts
runtime errors, but once full shutdown disables the detours it still returns failure without calling
BYOND. That check covers direct callers of `raw_types::funcs::call_proc_by_id` under `internals`,
because `Proc::call` cannot reach the wrapper after full shutdown: it first looks up the proc's
entry through an intercepting wrapper and returns `ErrorKind::ProcNotFound` when that fails.
`Proc::call` checks again that the proc exists after converting its arguments because conversion can
run DM code that reboots the world into one where the proc ID names nothing. Since `call_proc_by_id`
does not intercept runtime errors, calling BYOND with that ID would raise a runtime error that
nothing turns into a failed return.

Neither `Byond` nor `Value` carries a lifetime parameter by design. A `Value` kept past its world
may name nothing or another object, which is not a memory-safety problem.

## The thread check

`Byond::try_new` compares the current thread against the one recorded by `byond_thread::record`,
using `GetCurrentThreadId` on Windows and `pthread_self` on Linux. Both read the thread block
through a segment register, avoiding `std::thread::current` (thread-local storage) and `gettid` (a
system call).

`byond_thread::record` stores BYOND's thread once and rejects any different thread later, so the
thread a token represents never changes while tokens exist. Nothing is recorded before the first
initialization, so `Byond::try_new` fails until then.

## `ByondCell`

`ByondCell::new` takes an initializer `fn() -> T` and creates the value on the first `get`, which
requires a `Byond`. Because the value is only ever created and used on BYOND's thread,
`ByondCell<T>` is soundly `Sync` for every `T`. A non-`static` cell can still be constructed on
another thread's stack, lent to BYOND's thread by reference (`&ByondCell<T>` is `Send` because the
cell is `Sync`), initialized there, and dropped on the thread that created it without ever moving.
To keep `!Send` values (such as an `Rc` or a `Value`) from dropping off BYOND's thread, the cell
holds the value in a `ManuallyDrop` and its `Drop` drops it only on BYOND's thread, leaking it on
any other thread.

`get` returns `DMResult<&T>` and sets a flag while the initializer runs so that a reentrant `get` on
the same cell (directly from the initializer or through DM code calling back into the library)
returns `ErrorKind::ReentrantInit` instead of invoking the initializer again. Using standard
`OnceCell` would re-run the initializer on re-entry, either recursing until the stack overflows
(terminating the process where `catch_panic` cannot catch it) or panicking inside auxtools, which
would violate the guarantee that safe code cannot make auxtools panic. Keeping an infallible `get`
with a documented panic was rejected for the same reason.

Two simpler alternatives were rejected for `ByondCell`. Taking `T` directly
(`const fn new(value: T)`) would build the value wherever the cell is constructed, allowing a
`!Send` value such as an `Rc` to be created on another thread that keeps clones and then accessed
from BYOND's thread, causing a data race in safe code. Restricting `Sync` to `T: Send` would rule
out `!Send` state such as the `Rc` snapshot that `instruction_hooking` keeps in a `ByondCell`.

For its own BYOND-thread statics (the hook table, proc lookup, local names, bytecode records,
interned names, and each `byond_string!` name's ID), auxtools uses a crate-private `ByondStatic`
instead of `ByondCell`. Because `ByondStatic` holds a value built at compile time (`const`) and is
used only in `static` items (which are never dropped), it needs neither lazy creation nor a fallible
`get`.

Storing BYOND-thread state in a `ByondCell` or `ByondStatic` `static` avoids `thread_local!`, which
calls `__tls_get_addr` on every access in a Linux `.so`.

## Without a token

Because raw values (`raw_types::values::Value`) can be made on any thread, a raw value's `Display`
and `Debug` print strings as `Value(TAG, DATA)` instead of reading BYOND's string table, while
`Value`'s own `Display` reads the text.

`byond_ffi_fn!` keeps the text it returns in a `static` `Mutex` (`RETURN_STRING`), not in a
`ByondCell` and not in a `thread_local!`. A `call_ext` function can run before auxtools is
initialized, when no `Byond` exists to reach a `ByondCell`, and a `static` `Mutex` avoids
thread-local access. The returned text stays valid until `RETURN_STRING` is replaced on any thread,
so both the generated function and `__macro_support::byond_return` (which stores the text in
`RETURN_STRING` and returns its pointer) are `unsafe`. Making either one safe would let safe Rust
pass invalid argument pointers, reuse a returned pointer across a later call, or overwrite
`RETURN_STRING` from another thread and free the text while BYOND is still reading it. The caller's
contract requires valid argument pointers and reading the returned text before replacing
`RETURN_STRING` again, which BYOND's `call_ext` meets because it reads the text as soon as the
function returns. The library's body runs inside a nested safe function so it is not in an `unsafe`
context, and the macro calls `__macro_support::byond_return` outside that body inside the generated
`unsafe extern "C" fn`. The generated function also copies its arguments out of BYOND into owned
strings before the library's body runs, rather than passing borrows of them. The strings BYOND
passes point into its string table, and the body can run DM code (it may receive a `Byond` or call
`Byond::try_new`), which can free those strings, for example by rebooting the world.

## Unloading the library

On Windows, auxtools pins its DLL in memory unless the library asks otherwise. Unpinning is
`unsafe`: once unpinned, `auxtools_full_shutdown` calls `FreeLibrary`, and the library must
guarantee that none of its code runs after BYOND releases the DLL (no running threads and no frame
of the library on any stack), which the compiler cannot check. `pin_dll!(unsafe false)` is therefore
the only way to unpin. The macro puts the caller's own `unsafe` token on the `unsafe` block it
generates, so a crate with `#![forbid(unsafe_code)]` cannot unpin. It registers a marker through
`inventory` instead of setting a flag, and whether full shutdown frees the DLL is recorded at
initialization when the DLL is pinned or left unpinned. A public flag set from a constructor was
rejected because it lets safe code unpin.

The `ctor` crate is exposed only under `internals` (for the debug server), not re-exported to
libraries. Its `#[ctor]` and `#[dtor]` attributes let safe code define loader callbacks through
which a panic would unwind into the dynamic loader.

## Applies to

- `auxtools/src/byond.rs`: `Byond`, `Byond::try_new`, `Byond::new_unchecked`, `ByondUnavailable`,
  `ByondCell`, `ByondStatic`
- `auxtools/src/byond_thread.rs`: `record`, `recorded`, `on_it`
- `auxtools/src/hooks.rs`: `init`, `shutdown`
- `auxtools/src/hooks.h`: `INTERCEPT_RUNTIMES`
- `auxtools/src/raw_types/funcs.cpp`: `INTERCEPT_RUNTIMES`, `call_proc_by_id`
- `auxtools/src/proc.rs`: `Proc::call`
- `auxtools/src/raw_types/values.rs`: `Value`
- `auxtools/src/byond_ffi.rs`: `RETURN_STRING`, `byond_return`, `parse_args`
- `auxtools-impl/src/lib.rs`: `byond_ffi_fn`, `pin_dll`
- `auxtools/src/lib.rs`: `pin_dll`, `unpin_dll`, `FREE_AT_FULL_SHUTDOWN`, `__macro_support`
- `auxtools/src/internals.rs`: `ctor`

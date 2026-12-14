# The `#[hook]` macro calls the written function from a wrapper

`#[hook]` generates a `ProcHook` wrapper of the same name that takes the written function's
visibility (so `#[hook] pub fn` is reachable from other modules) and attributes (`#[cfg]`, lint
attributes, and doc comments), and converts arguments through `FromValue` and the result through
`IntoValue`. For a hook registered with a path, `#[cfg]` and `#[cfg_attr]` are also placed on the
registration so a configured-out hook is not registered. The written function itself stays untouched
and private inside the wrapper, which preserves normal `return` and `?` semantics and avoids putting
any extra names in its scope.

Parameters are bound by type (`Byond`) and marker attributes (`#[src]`, `#[usr]`, and `#[args]` for
the call's `src`, `usr`, and argument slice), with every remaining parameter taking the next DM
argument. The macro does not match parameters named `src` or `usr` implicitly because DreamMaker
516.1689 accepts both as proc argument names. Conversion errors include the hook's path, the
argument's position, and its name so the DM side can tell which argument was wrong.

## Applies to

- `auxtools-impl/src/lib.rs`: `hook`, `hook_impl`, `take_marker`, `Binding`
- `auxtools/src/convert.rs`: `FromValue`, `IntoValue`

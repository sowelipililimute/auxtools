# Named arguments and list keys from source shape

DreamMaker decides from the exact source shape whether an `=` argument is named and how its key is
interpreted.

- In a proc call, an argument is named only when it is an `=` assignment not wrapped in parentheses
  and its left-hand side is a plain name. Any other left-hand side (such as `f(a + 1 = 2)`) gives
  an entry with a computed key, and wrapping the left-hand side in parentheses (`(a) = 1`) does not
  make the call associative.
- An `=` whose left-hand side contains a safe access (`?.`, `?:`, or `?[`) does not make a proc
  call or `list()` associative.
- In `list()`, a key matching a built-in constant's name stands for the constant's value
  (`list(MALE = 1)` uses `"male"`). In a proc call, the name is used as written.

## Applies to

- `dmasm/compiler/src/compiler/args.rs`: `has_assoc_argument`, `do_assoc`, `argument_lhs_uses_safe_access`

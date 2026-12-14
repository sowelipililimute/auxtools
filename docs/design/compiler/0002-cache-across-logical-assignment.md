# Saving the cache across `||=` and `&&=` values

`place ||= value` and `place &&= value` read and test the place, evaluate the value, and then write
the place. When the place is a field or a list element, the test leaves its object in the cache,
which evaluating the value can overwrite before the write runs. DreamMaker decides from the source,
before constant folding, whether to save the cache across the value, so a subexpression removed by
folding still counts.

## Plain chains

dmasm saves the cache (`PushCache` and `PopCache`) in the same cases DreamMaker does, and for a
list element also saves the key (`PushCacheKey` and `PopCacheKey`) when the value changes it. The
cache is saved when the value contains a global call, a list index, or a field access or receiver
call through the cache. A `::` static read counts, whereas static and const reads through `.` and
`global.x` do not. The cache is also saved in these cases when the place is a `::` static changed
in place whose expression before `::` DreamMaker evaluates into the cache (under "Changing statics"
in [reading static and const variables from global slots](0004-statics-and-consts-are-read-from-global-slots.md)).

The place is emitted again for the write unless it was already in the cache before the test, and
the value does not reuse field chains the test loaded. The test and the write read the place the
same way (including the separate cache rule for `src.x` and bare `x` in
[tracking the cache register as DreamMaker does](0001-track-the-cache-as-dreammaker-does.md)).

## Safe chains

On a safe chain such as `a?.b.c ||= v`, DreamMaker saves the cache across the value in the same
cases as on plain chains, then rewrites the place through the whole chain from the saved cache
(which holds the object the test read), so `a?.b.c ||= x.c` writes `a.b.b.c` or fails on `null`.

dmasm diverges on purpose: it saves the cache (and the key if the value changes it), writes only
the last variable from the saved cache (the one the test read), and warns `ByondSafeLogicalWrite`.
Code that relies on DreamMaker's `a.b.b.c` write behaves differently under dmasm.

## Applies to

- `dmasm/compiler/src/compiler/statements.rs`: `keep_cache_across_value`, `keep_tested_place`,
  `emit_safe_chain_write`, `emit_safe_logical_assign`, and the `||=` and `&&=` arm of
  `emit_expr_statement_inner`
- `dmasm/compiler/src/compiler.rs`: `global_field` flag on `Compiler`
- `dmasm/compiler/src/compiler/known_bugs.rs`: `safe_logical_write`

# Weak value IDs are namespaced text

BYOND gives a newly created datum the ID of a datum deleted immediately before it, so a weak
reference cannot trust the datum ID alone. `WeakValue` instead marks each datum with an ID in
`__auxtools_weakref_id` and checks that ID on upgrade.

Every library linked with auxtools has its own issuer and writes to `__auxtools_weakref_id`, so each
issuer uses a random namespace and a library adopts any ID another library has already written. IDs
are stored as text rather than DM numbers because DM numbers are `f32` values and collide past 2^24.

`WeakValue::upgrade` reads `__auxtools_weakref_id` before taking a reference to the datum. Taking a
reference to a deleted datum whose ID has not been reused makes BYOND print
`BUG: Bad ref (21:ID) in IncRefCount` and `BUG: Bad ref (21:ID) in DecRefCount` (observed on build
516.1689 when a datum was deleted or garbage-collected). Reading the variable first does not touch
the reference count, and the reference is taken only once the ID matches.

The ID-reuse test case depends on `create_datum_for_weak` creating a datum right after the deleted
one and receiving its ID, so if BYOND stopped reusing the ID or another datum were created in
between, that case would pass while checking nothing. The deleted-without-replacement case covers
the reference-count fix, checked through `test_runner` failing on any `BUG:` line.

## Applies to

- `auxtools/src/weak_value.rs`: `Issuer`, `id_text`, `parse_id`, `id_of`, `WeakValue`
- `tests/auxtest/src/weak.rs`: `test_weak_remember`, `test_weak_upgrades`
- `tests/auxtest_host/auxtest_host.dm`: `create_datum_for_weak`
- `tests/test_runner/src/main.rs`

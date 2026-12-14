# Evaluation cache entries hold references to the strings they name

A compiled evaluation in the evaluation cache holds a reference to every string its code names until
the cache is emptied (see
[who holds references to strings](../debug-server/0034-who-holds-references-to-strings.md)).

A test comparing a string's reference count (`#string-refs NAME`) before and after a reload must
take both counts before any evaluation names that string, or the cache's reference makes them
differ. `hot_reload_test`'s parent-change check measures `hr_own` and `step_x` first and compares
`step_x` with its count from before the evaluation that reads `(new /obj/hr_ot).step_x`. Moving such
an evaluation earlier breaks the comparison with a confusing count mismatch.

## Applies to

- `tests/hot_reload_test/src/main.rs`: reparenting checks in `declarations`

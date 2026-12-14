# Locating test lines in `dap_test` with `// @name` markers

`dap_test` locates its target lines with `// @name` comments at the end of host-world lines instead
of hard-coded line numbers, so editing the host does not break the tests.

- These comments are test anchors, not documentation. Removing comments from the host world must
  keep every `// @name` marker or replace the lookup.
- `Marks::place` returns the first matching line and does not reject duplicates. Each marker name
  must be unique across every `.dm` file under the host directory, because reusing one makes the
  tests target whichever line is found first.

## Applies to

- `tests/dap_test/src/world.rs`: `Marks`
- `tests/dap_test_host/`: `// @name` comments

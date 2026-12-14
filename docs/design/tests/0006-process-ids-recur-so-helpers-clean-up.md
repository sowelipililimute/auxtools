# Cleaning up PID-named resources and `TempDir` drop order

Windows and Wine reuse process IDs quickly, so a test or world process can receive the PID of an
earlier run. Test helpers that name resources after a PID clean up before use and on drop so a test
never picks up another process's leftovers or stale responses.

- `TempDir::new` names its directory after the test process's PID and removes any directory of that
  name before creating it. `Drop` for `TempDir` skips deletion while `std::thread::panicking()`, so
  a failed test keeps its directory and the next process with that PID clears it.
- `attach_host_copy_with` (called by `attach_host_copy` in `launcher_test`) also removes any world
  control files left in its directory one by one and fails if any cannot be removed. `TempDir::new`
  ignores errors from `remove_dir_all`, and control files carry instructions to the world, so a
  stale file changes what the new world does (a stale `refuse_del` makes it refuse to stop).
- `launcher_test`'s `StandIn` listener, which answers as a world's debugger on a PID-named socket,
  closes on drop so it cannot answer a later world that gets the same PID.
- `KilledOnDrop` terminates and reaps its child on drop, including after a failed assertion. That is
  safe even if the child was already waited for and its PID reused, because
  `std::process::Child::kill` does nothing to a reaped child.

Any new helper that names a resource after a PID must clean up before use or on drop.

Because `TempDir` deletes its directory on drop, anything using it (above all a running world) must
drop first, or its files are removed under it. Rust drops struct fields in declaration order and
locals in reverse order, so declare a field using a `TempDir` before the field holding it, and a
local after it (names in one `let` pattern drop right to left, so `let (world, dir) = ...` drops
`dir` first). For example, `hot_reload_test`'s `Built` declares `world` before `source` (whose
`Source` owns the `TempDir`), and swapping them deletes files under a running world.

## Applies to

- `tests/support/src/temp.rs`: `TempDir`, `TempDir::new`
- `tests/launcher_test/src/main.rs`: `attach_host_copy_with`, `StandIn`, `KilledOnDrop`
- `tests/hot_reload_test/src/main.rs`: `Built`

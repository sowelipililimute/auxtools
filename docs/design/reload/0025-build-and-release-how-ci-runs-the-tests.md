# How CI builds and runs the tests

The CI build jobs compile the test binaries once and hand them to other machines to run against each
tested BYOND build. Pull requests and pushes to `master` test a subset chosen as the oldest and
newest working build of each major BYOND version plus builds where auxtools or dmasm behavior
changes, while a release tests every build in `ci/supported-builds.txt` (where failures on builds in
`ci/known-broken-builds.txt` do not fail the release).

## Test environments and runner scripts

- The test service (`auxtools-cloud`, containers on Cloudflare) runs the Linux and Wine suites per
  BYOND build, checks the registry's patterns against each build's files, and compares dmasm's code
  with DreamMaker's. The comparison runs as its own job so a dmasm failure does not stop the test
  suites.
- The service authenticates jobs by their GitHub OIDC token, which fork pull requests do not
  receive, so `test-linux-wine` does not run on fork pull requests. Their Linux and Wine world tests
  run after merge or when the author starts CI manually in a repository the service allows.
- Outside a release, `test-windows` runs the Windows integration suites and unit tests natively on
  the latest BYOND build, while Wine stands in for native Windows across the older builds in
  `BUILDS` (releases run `test-windows` on the representative builds). `test-windows` enables full
  page heap for `dd.exe` through Image File Execution Options (in both registry views) so reads or
  writes of freed or out-of-bounds heap memory fault immediately, catching heap bugs that pass under
  Wine and only fault intermittently under the normal Windows heap.
- A DreamMaker comparison case in `dmasm/compiler/tests/dreammaker` can restrict itself to a build
  range with a `Builds: A-B` comment and is skipped elsewhere. The PR matrix must include a build
  inside every range used, or those cases never run there.
- Each integration test compiles and edits its world in place under `tests/*_host`, so
  `ci/run-tests.sh` gives each test its own directory with a copy of the test worlds. It also
  enforces its own per-test timeout, because a test's output is buffered until it ends and a CI job
  timeout would lose all of it.
- Cargo runs a package's unit tests with that package's directory as the working directory, and tests
  look for the launcher in their own directory. `ci/unit-tests.sh` groups the binaries by package
  directory and names a binary crate's unit test `NAME-bin` so it cannot collide with the launcher's
  filename, and `ci/run-tests.sh` runs each from its package directory.

## Debug library variants and build caching

- Released debug libraries must not include the test console commands of
  `debug_server/test-commands`, which only the integration tests use. The test-commands variant is
  built in `target/test-commands` because the debug library's filename has no hash, so sharing one
  target directory would overwrite the release library and force Cargo to rebuild the library and
  test programs on every switch, preventing either build from staying cached.
- `.github/workflows/ci.yml` distinguishes the two libraries by the text `asked for with #panic`
  (the `#panic` test command's panic message), verifying that it is absent from released libraries
  and present in the test one. Changing that text in the debug server requires updating `ci.yml`
  with it.
- Cargo rebuilds a workspace crate whenever any of its files is newer than its output (and a build
  script watching a directory with `cargo:rerun-if-changed=DIRECTORY`, as in `auxtools`, reruns when
  anything inside it is newer). Because a fresh checkout gives every file a new timestamp and
  `-Zchecksum-freshness` is unstable, `ci/source-times.sh` gives each file whose contents match the
  cached run (by Git blob and tree IDs) the timestamp it had there. Each file keeps the timestamp of
  the run in which its contents were first seen rather than one fixed old time, or a crate not built
  in a run would look already built from files that changed in that run.
- Cargo's output binaries are hard links into `deps`, so the steps that strip and pack binaries work
  on copies outside `target` to avoid stripping the cached file too. Release builds use no cache
  (see [when CI runs](0020-build-and-release-when-ci-runs-and-release-commits.md)).

## Applies to

- `ci/run-tests.sh`
- `ci/unit-tests.sh`
- `ci/cloud.sh`
- `ci/source-times.sh`
- `ci/supported-builds.txt`
- `ci/known-broken-builds.txt`
- `.github/workflows/ci.yml`: build jobs, `test-linux-wine`, `test-windows`, and `package`
- `dmasm/compiler/examples/compare_dreammaker`
- `debug_server/src/server/eval.rs`: `handle_eval`

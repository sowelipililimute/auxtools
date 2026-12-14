# Dedicated source worker thread for hot reload parsing

SpacemanDMM parse contexts are bound to the thread that creates them, so all hot reload parsing
runs on one dedicated source worker thread that other threads reach by message.

- The worker waits for the world to connect and report its BYOND build before parsing, because
  `DM_VERSION` and conditional compilation depend on it.
- A launch with a different BYOND path, `.dme`, `.dmb`, defines, build flags, or hot reload setting
  drops the parse.
- The `.dmb` modification time is read before parsing, so a rebuild during a parse is seen as a
  change on the next connection.
- `MOST_ALONE` is a hand-tuned, unmeasured threshold between parsing saved files one by one and
  running a full parse.
- On Linux with glibc, the worker calls `malloc_trim(0)` after a parse because glibc keeps large
  freed heaps instead of returning them to the OS.

## Delivering macros with reloads

A reload carries its macros so the adapter sends them with `Defines` (see
[one-way requests and in-order server responses](0006-requests-without-a-response.md)) after the
world applies the reload and before journaling or printing the result. Otherwise, a client waiting
on `auxtools wait reload` could evaluate a new or changed macro before the world has it and get the
old value or "undefined variable". A reload the world does not apply does not change the macros.

A save that changes only macros is reported as a reload that changed nothing, and its macros travel
the same way. Single-file parses carry no macros because a changed `#define` forces a full parse.
`Event::Macros` remains only where no reload carries them: the build's macros when watching starts,
a rebuilt `.dmb` at reboot, and an interrupted parse with no macro history, whose macros come from a
separate preprocessor pass.

## Reading project macros, local scopes, and newer files without hot reload

When hot reload is off, no source worker runs, yet the adapter still sends project `#define` macros
for expression evaluation and emits `auxtoolsOutdated` for source files newer than the `.dmb`.
Without the outdated check, breakpoints in files edited before launch would bind to the built line
numbers with no warning. For non-debug launches, a one-off thread runs just the preprocessor over
the `.dme` (`preprocess_project`, collecting code files, the last skin, `.dms` scripts, and
finalized macros) instead of a full parse. For passive debugging sessions (`debugging` enabled with
hot reload off), that one-off pass runs a single `Snapshot::parse` to also deliver `SourceGlobals`
(including duplicate local scope metadata) before `Macros`, caches `passive_globals` to resend on
reconnect, releases the temporary heap with `give_back_memory()`, and falls back to
`preprocess_project` if the full parse fails. Both paths run after the world reports its BYOND
build, which the preprocessor needs for `DM_VERSION`, and run again if a reconnect sees a rebuilt
`.dmb` or a different BYOND version. Detached-launch readiness and DAP `configurationDone` wait for
the initial source pass when debugging (whether hot reload is on or off), and the source worker
waits until rebuilt `SourceGlobals` and `Macros` have been sent before emitting `Ready`, so early
breakpoints after launch or rebuild see both scopes and macros deterministically. While another
client owns hot reload for the world, the debug server ignores `Defines` and `SourceGlobals` from
other clients so a passive attach cannot overwrite the reload owner's tables.

## Applies to

- `auxtools-cli/src/code.rs`: `Code::run`, `MOST_ALONE`, `give_back_memory`, `Code::changed_macros`,
  `Code::give_macros`, `look_for_later_edits`, `preprocess_project`
- `auxtools-cli/src/adapter/lifecycle.rs`: `same_code` check in `start`, `connected`, `say_ready`
- `auxtools-cli/src/adapter.rs`: `Adapter::take_macros`, `PassiveProject`, `passive_globals`,
  `start_passive_macros`, `refresh_passive_macros`, `give_passive_globals`, `finish_macros_pending`
- `debug_server/src/server.rs`: `Request::Defines`, `Request::SourceGlobals`

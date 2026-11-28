# The REPL's session, event ordering and pause ownership

`auxtools repl` keeps one connection to a world for a whole session, while the user types and the
world changes state underneath. It therefore runs as a single actor on the main thread: every input
(typed lines, world events, connection changes, Ctrl-C, completion requests, TUI keys) arrives on
one channel, and the main thread alone owns the connection and the session's state.

## One inbox, one owner

- **World events:** The connection is a `Client` with a listener (`Forward`) that sends each event
  to the inbox tagged with the connection's generation and event number. Answers to requests still
  come back through `Client::hear`, so a command can ask the world synchronously while events wait in
  the inbox. Events from an earlier connection (before a reboot, or after a detach) carry an old
  generation and are dropped.
- **Typed lines:** In plain mode a reader thread owns the line editor and reads one line only when
  the main thread asks for one. While that read is outstanding, output goes through the editor's
  external printer, which prints above the line being edited and repaints the prompt from shared
  text; the prompt therefore shows a state change (running → paused) without losing what was typed.
  At any other time the main thread prints directly.
- **Counting reads:** The main thread counts the lines it has asked the reader for (`asked`) and
  decrements the count wherever an answer is received (`received`), so it always knows whether the
  editor is on screen. It asks for a new line only when none is outstanding. A question asked while
  the prompt is up (`ask_line`, such as a confirmation from a `commands` block) breaks the read in
  progress with the editor's break signal and asks again with the question as the prompt; a line the
  user finished just before the break is kept as a command.
- **Waiting commands:** `continue`, the steps, `call --spawn`, `trace`, `log follow` and `reload wait`
  run a sub-loop over the same inbox through `next_event`, which never returns a typed line: lines
  that arrive meanwhile are deferred for the main loop, and lines already deferred stay there. (A
  sub-loop that took its own deferred lines back would re-defer the same line forever and never see
  the world stop.) World events are handled as they come, and Ctrl-C (a signal in plain mode, a key
  in the TUI, both setting `INTERRUPTED`) pauses the world or ends the wait.
- **Background tracepoints:** A `continue` run by a `commands` block while the prompt is up resumes
  in the background, as `continue &` would. Otherwise a breakpoint whose commands end in `continue`
  would chain one blocking wait into the next, and nothing typed at the prompt would ever run.
- **Catching up:** Before each queued command and after each evaluation, `catch_up` drains events
  already in the inbox, so notes the world sent with an answer (such as runtime errors in called
  procs) print before the next result.

## Which stops are this session's

Every connected client receives every `BreakpointHit`, and `Response::Resumed` goes to every client
except the one that resumed. The REPL classifies each stop before printing it:

- A breakpoint stop is ours if `Stop::paused_by` names one of our claims, and another debugger's
  otherwise (see [pause lifetime with multiple clients](0007-pauses-with-several-clients.md)).
- A data stop is ours if a change's ID is one of our watches; a runtime stop is ours if one of our
  catchpoints' filters takes the message.
- Step and pause stops carry no owner, so the REPL records what it expects (`Expect`) when it resumes
  or pauses the world, and treats a step or pause stop it did not ask for as another debugger's.

Only a stop of our own sends `HoldPause` (after `HoldMax` was sent at attach), and only a pause of
our own is resumed by `quit` and `detach`. A killed session therefore leaves its pause to the server's
hold timer, and never releases a pause another debugger is inspecting.

## Ordering stops after resumes and recovering the state

When the REPL resumes the world, it records the answer's `after` count (the number of events read
before the answer) as `resumed_after`, and ignores any `BreakpointHit` numbered at or before it.
Those stops happened before the resume and were already handled, as in
[reporting stops after the response that resumed](0022-report-stops-after-the-response-that-resumed.md).
Event numbers start again on every connection, so a reconnect after a reboot resets
`resumed_after`; otherwise the new world's first stops would be taken for stale ones.

Before `interrupt`, before a `continue` that would wait on a world it believes is running, on Ctrl-C
during a wait, and every 2 seconds while a requested pause has not arrived, the REPL asks the world
for its `Status` (`resync`) and adopts it, so a missed stop or resume cannot leave a command waiting
for a stop that has already happened.

## Following the journal

The REPL follows the journal for reloads, world loads and spawned results (plus runtime errors and
output when `set print runtimes` or `set print output` is on). Because a `Journal` request without
`follow` stops a client's follow (see [the journal](0012-the-journal.md)), `log` re-sends the follow
request after its one-shot read. `call --spawn` takes its result from the followed `Spawned` entry.

## Reboots, reloads and value history

A closed connection while the process is alive and no `ShuttingDown` was seen means a reboot: a
thread retries `local::connect` and posts `Input::Connected`, the session greets the new load, and
re-places every enabled breakpoint, watch and catchpoint, keeping definitions that no longer
resolve as pending. After `CodeChanged`, the REPL compares its claims with `Request::Breakpoints` to
report moved or unlinked breakpoints and retries pending ones.

History values that are objects or lists are held by `ref` text, never by a server-side reference,
so history cannot keep them alive. Substituting `$N` writes `(locate("\[REF]"))`, after one `Render`
of every referenced `locate()` confirms the object still exists with the same type, since BYOND reuses
the reference of a deleted object. Each held value records the world load it came from, and reads as
`<gone after reboot>` in a later one. To get a list's reference, `print` evaluates the expression
inside a body that returns the value with `"\ref[value]"`.

## Applies to

- `auxtools-cli/src/cli/repl.rs`: `Repl`, `main_loop`, `next_input`, `next_event`, `next_input_where`, `received`, `ask_line`, `catch_up`, `say`, `event`
- `auxtools-cli/src/cli/repl/input.rs`: `Input`, `Reader`, `PromptText`, `Printed`, `watch_interrupts`
- `auxtools-cli/src/cli/repl/session.rs`: `Forward`, `greet`, `follow_journal`, `leave_world`, `connection_closed`, `reconnected`, `world_event`
- `auxtools-cli/src/cli/repl/run.rs`: `Expect`, `classify`, `stopped`, `resume`, `resync`, `wait_stop`, `cmd_continue`
- `auxtools-cli/src/cli/repl/breaks.rs`: `place`, `reapply_all`, `code_changed`
- `auxtools-cli/src/cli/repl/data.rs`: `substitute`, `evaluate`, `wrapped`, `locate`
- `auxtools-cli/src/cli/repl/world.rs`: `cmd_log`
- `auxtools-cli/src/cli.rs`: `World::with_client`, `World::answered_after`, `said_to`

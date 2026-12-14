# Keeping a numbered journal across world reboots

Runtime errors, reload results, world loads, output, and spawn results happen whether or not a
client is waiting. Because a CLI wait can start after the event or be cut off by a reboot, the world
keeps a numbered journal in the process that survives reboots.

The journal keeps only the latest entries and drops older ones. `log --since` uses the response's
first entry number to warn when entries it asked for are gone.

`journal::world_time` and `journal::add` (which calls it) read `world.time` through BYOND's value
functions, which are safe only on the world's thread. Call them only on the world's thread, never
from the debug server's own threads (listener, connection, writer, or waker).

## Protocol rules

- A later `Request::Journal` replaces a client's follow subscription, and one without `follow` stops
  `Journaled` events.
- `Request::JournalAdd` gets no response (see
  [requests without a response](0006-requests-without-a-response.md)), and the added entry is not
  sent back to the client that added it.
- `Request::Spawn` answers with `Response::Spawned` and a spawn number once the expression compiles.
  The result is not a response, but a journaled `Spawned` event carrying that number. A `Runtime`
  event on the spawn's call stack carries that number in `spawn` so a waiting client can tell its
  errors from those of other concurrent spawns. `spawn` is `None` outside spawned code and in any DM
  `spawn()` block started by spawned code: such a block runs as a new `/auxtools_spawn_stub` context
  with no caller, so it is not reached from the spawn's `/proc/auxtools_spawned` call, and tracking
  which spawn started it would cost more than it is worth.

## Avoiding missed events in the CLI

- Spawn-and-wait reads the journal's last entry number before sending `Spawn`, or a result journaled
  between the two requests is missed.
- A wait without `--since` starts after the last entry. If the world reboots before answering, it
  queries from the start and begins just before the last `Loaded` entry, because a rebooting world
  journals its load before accepting the reconnection.
- If a reboot cuts the connection while registering as a watcher, the wait reconnects and continues
  from the same entry number.
- While the outgoing world shuts down, the listener still accepts connections and that server tells
  them to disconnect, so `reconnect` keeps retrying until the next world answers, the process exits,
  or the deadline passes.

## Applies to

- `auxtools-protocol/src/messages.rs`: `Request::Journal`, `Request::JournalAdd`, `Request::Spawn`,
  `Response::Spawned`, `JournalEntry`, `JournalEvent`, `JournalKind`
- `debug_server/src/server/journaling.rs`: `handle_journal`, `journal`
- `debug_server/src/server/spawn.rs`: `Spawns::spawn_running`
- `debug_server/src/journal.rs`
- `auxtools-cli/src/cli.rs`: `spawn`
- `auxtools-cli/src/cli/log.rs`: `journal_end`, `watch_through_reboots`, `reconnect`

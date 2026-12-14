# Keeping a sleeping world awake with an idle TCP connection

A world with `world.sleep_offline` runs no instructions while it has no clients. Because the debug
server answers requests only between instructions, requests to an idle world would go unanswered.
An idle TCP connection to `127.0.0.1` on `world.port` keeps BYOND awake.

The waker connects only when requests are waiting or clients are connected and the world has shown
no activity for `PATIENCE`. Activity is the instruction counter plus BYOND's proc call count. A DM
loop with no proc calls advances the instruction counter only when the hook hears every
instruction, so the waker turns full hearing on before judging the world idle.

BYOND hangs up a connection that never sends anything. Each round, the waker drains its connection
with nonblocking reads instead of peeking (a peek would keep returning the same unread data and
never report a close), and reconnects only when it finds the connection was closed.

The waker's connection appears in the world as a client with no key, and `winset()` on it raises a
runtime error. Code that counts or messages real clients therefore skips keyless clients: the skin
reload counts only clients with a key, and reconnect sends `.reconnect` only to them.

## Applies to

- `debug_server/src/waker.rs`: `watch`, `open`, `activity`, `PATIENCE`, `CHECK_EVERY`
- `debug_server/src/skin.rs`: `clients`, `reconnect`

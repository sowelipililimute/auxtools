# Launched worlds wait for a debugger and answer before global initialization

Tests start nearly every world with `AUXTOOLS_DEBUG=wait`, set through `Game::start` with the wait
flag (used by `test_support`'s `World::start` and the launcher), leaving it unset only for launches
without debugging (`noDebug`) and the `no_debugger` check. Such a world runs no DM code until its
debugger sends `Request::Configured`, yet it answers other requests while waiting at the first proc
call, before global initialization runs.

- An evaluation right after connecting can read a global variable as `null`, including an object
  created by a global initializer (such as `var/mob/helper/helper = new` in the debug host). A test
  that reads a global variable without waiting for the world to run (via a first breakpoint stop or
  a value the world sets itself) fails intermittently.
- `hot_reload_test` builds and starts the next section's world while the current section runs, which
  is safe only because a waiting world executes nothing until its section connects. If a world ever
  ran DM code before its debugger configured it, pre-started worlds would run ahead and breakpoints
  in load-time code (global initializers and `world/New`) would be missed.

## Applies to

- `debug_server/src/launched.rs`: `start`
- `debug_server/src/server.rs`: `Server::process_until_configured`
- `tests/hot_reload_test/src/main.rs`: section loop in `main`
- `auxtools-cli/src/game.rs`: `Game::start`

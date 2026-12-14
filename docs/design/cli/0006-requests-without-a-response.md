# One-way requests and in-order server responses

The debug server handles each client's requests in arrival order: a per-client reader thread feeds a
single queue that the world's thread handles in order, and answers come back in that order. A client
may therefore `Client::tell` a request whose answer it does not need and go on.

`Defines`, `SourceGlobals`, `JournalAdd`, and `CatchRuntimes` get no response, so a client must
never wait for one or it blocks until its deadline:

- `Defines` sets macros that apply to all clients until the world process exits, persist across
  reboots, and mark the code as changed. A later `Defines` from any client replaces them, while
  macros built into the world are kept alongside them.
- `JournalAdd` appends a journal entry (see [the journal](0012-the-journal.md)).

`wait pause` relies on in-order handling as a barrier: after sending `CatchRuntimes` with
`Client::tell`, it sends `Status` and waits for that answer before printing
`catching runtime errors`, so a caller can wait for that line before triggering the error.

## Applies to

- `auxtools-protocol/src/messages.rs`: `Request::Defines`, `Request::SourceGlobals`,
  `Request::JournalAdd`, `Request::CatchRuntimes`
- `debug_server/src/server.rs`: `Server::handle_request`
- `debug_server/src/server/journaling.rs`: `journal`
- `auxtools-cli/src/client.rs`: `Client::tell`
- `auxtools-cli/src/cli.rs`: `World::wait`, `World::answered_until_now`

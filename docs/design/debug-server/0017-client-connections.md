# Debug server client connections and writer threads

Clients connect over a local socket (a named pipe on Windows) named by process ID. Because the
world's thread can be busy for a long time or mid-reboot, each connection's thread sends the
protocol hello before any server knows the client. During a reboot there is briefly no server, so
the acceptor outlives the server and queues clients that connect with no server running for the
next world's server.

On Windows, flushing a named pipe blocks until the client reads, so each client's messages go to a
dedicated writer thread through a bounded queue (`OUTBOX`) and a slow client never blocks the
world's thread. Posting uses `try_send`, so a client whose queue is full is not waited for: the
post fails and the client is removed.

Under Wine, a named pipe listener in nonblocking mode never accepts a connection, so the listener
blocks in `accept` on its own thread. A thread that starts or ends while the process exits can also
crash the process under Wine (see
[joining threads under Wine](../cli/0020-avoid-threads-ending-as-the-process-exits-under-wine.md)).
`drop_hangs_up_on_clients_and_the_next_server_takes_new_ones` therefore joins its writer threads
and keeps its client connections open with `mem::forget`, because closing them would end their
reader threads and start the `interprocess` pipe-closing thread during exit.

## Applies to

- `debug_server/src/connection.rs`: `Listener`, `listen`
- `debug_server/src/server/sessions.rs`: `Acceptor`, `ACCEPTOR`, `OUTBOX`, `serve`, `post`, `writer`
- `debug_server/src/server.rs`: `drop_hangs_up_on_clients_and_the_next_server_takes_new_ones`

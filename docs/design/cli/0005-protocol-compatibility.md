# Protocol versioning and wire compatibility

Launchers and debug libraries from different releases meet routinely and must recognize each other
to refuse incompatible sessions cleanly. Because postcard encodes enum variants by index, inserting
a variant renumbers every later one. In addition, dmasm's reload plan types and instructions travel
inside `Request::HotReload`, so changing them changes the wire protocol even if no
`auxtools-protocol` type changes.

- **Fixed `Hello` prefix:** `Hello` is the server's first message on every connection, and clients
  of every version read it. Its payload is encoded directly, independent of ordinary message
  serialization, as a little-endian `u32` `protocol`, a little-endian `u64` byte length followed by
  UTF-8 `auxtools` bytes, and a little-endian `u32` `pid`. Those fields never change or move, and
  later versions may only append bytes after them, so an incompatible launcher can still read
  `Hello` and report which protocol the world speaks. `Hello` does not derive `Serialize` or
  `Deserialize`, preventing accidental encoding with the ordinary codec.
- **Append-only `Request` variants:** An older world cannot decode a variant appended later and its
  reader closes the connection on the first request it cannot decode. A request appended after a
  release without raising `PROTOCOL_VERSION` must not be sent until the client checks the world's
  auxtools version in `Hello`.
- **Raise `PROTOCOL_VERSION` on breaking changes:** Bump `PROTOCOL_VERSION` for any incompatible
  wire change, including dmasm's plan types or instructions. A compile-time assertion keeps it above
  `LAST_NAMED_PROTOCOL` so a current world can never be mistaken for an auxtools 3 world. Reordering
  `Request` variants or changing a plan type without a bump can break older peers with no decode
  error. `a_plan_of_another_shape_is_another_protocol_version` guards the plan side using the
  protocol's actual payload encoder, while `Request` order relies on review alone.
- **Plan-format hash:** `a_plan_of_another_shape_is_another_protocol_version` hashes with FNV-1a
  rather than `std`'s hasher because FNV-1a gives the same result on every machine and toolchain.
  When the hash changes, raise `PROTOCOL_VERSION` and record the new pair in `RECORDED` (the test's
  failure message prints it).
- **auxtools 3 worlds:** Worlds running auxtools 3 send no `Hello`, encoding their protocol version
  only in the socket name `auxtools-debug-v{protocol}-{pid}` up to `LAST_NAMED_PROTOCOL`. Later
  worlds use `auxtools-debug-{pid}` and send `Hello`. When connecting to the current name fails, the
  launcher probes the legacy names to report an incompatible world instead of "not listening".

## Applies to

- `auxtools-protocol/src/hello.rs`: `Hello`, `frame_hello`, `write_hello`, `read_hello`,
  `world_socket_name`, `LAST_NAMED_PROTOCOL`, `old_socket_name`
- `auxtools-protocol/src/lib.rs`: `PROTOCOL_VERSION`
- `auxtools-protocol/src/messages.rs`: `Request`
- `auxtools-protocol/src/plan_format.rs`: `RECORDED`, `hash`, `shape`,
  `a_plan_of_another_shape_is_another_protocol_version`
- `auxtools-cli/src/local.rs`: `open`, `auxtools3_protocol`
- `debug_server/src/server/sessions.rs`: `ServerThread::run`

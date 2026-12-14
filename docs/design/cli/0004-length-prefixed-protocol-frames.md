# Length-prefixed protocol frames

Ordinary messages carry serde types encoded with postcard, while `Hello` uses its own fixed
little-endian layout so older launchers can always read it. Because neither encoding delimits
messages on a stream, each message is framed as its byte length (little-endian `u32`) followed by
the payload, and lengths over `MAX_MESSAGE_LEN` are refused on both sending and reading.

Ordinary payload decoding refuses trailing bytes inside a frame, whereas `Hello` ignores trailing
bytes so newer peers can append fields. The read buffer grows as bytes arrive instead of allocating
the announced length up front, so a corrupt or hostile length header with no data behind it
allocates nothing. After any framing or decoding error, the next message boundary is unknown, so the
connection must be closed. Never skip a bad message and continue.

## Applies to

- `auxtools-protocol/src/framing.rs`: `frame`, `write`, `read`, `encode_payload`, `decode_payload`,
  `frame_payload`, `write_payload`, `read_payload`, `MAX_MESSAGE_LEN`
- `auxtools-protocol/src/hello.rs`: `frame_hello`, `write_hello`, `read_hello`

# DreamSeeker clients cannot follow a new process

A DreamSeeker client joined to a world cannot reconnect to a new OS process, though it survives a
reboot within the same process. When a world process exits, the debug adapter therefore drops the
DreamSeeker clients it joined instead of keeping them for a restart, terminating those joined with
`closeWithWorld`, and the user joins again after a restart.

A world hosted by DreamSeeker itself cannot have its host reconnected (see
[a skin reload reaches only later logins](../debug-server/0045-skin-reload-reaches-only-later-logins.md)).

## Applies to

- `auxtools-cli/src/adapter/join.rs`: `Joined::world_ended`
- `auxtools-cli/src/adapter/lifecycle.rs`: `relaunched`, `ended` (callers of `Joined::world_ended`)

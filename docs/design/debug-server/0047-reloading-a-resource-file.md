# Reloading a resource file

BYOND's resource cache gives files with identical content the same entry, and values that use a
resource hold its ID. A resource reload adds the new file, repoints appearances from the file's old
IDs to the new one, and resends them to clients.

- Values stored elsewhere (variables, lists, `/icon` and `/sound` datums, and mutable appearances)
  keep the old resource, because updating them would mean walking every object in the world.
- The debug server records each file's original IDs and those later reloads gave it, so the next
  reload repoints the right ones.
- An ID shared with another file is never repointed, because that would change the other file too.
  When a reloaded file's new ID is shared (identical bytes), the server stops tracking that file's
  IDs and warns that later edits to it will not change appearances using the shared ID.

## Applies to

- `debug_server/src/resource_reload.rs`: `prepare`, `apply`
- `debug_server/src/server/reload.rs`: `record_named_files`, `record_resource_ids`,
  `apply_hot_reload`

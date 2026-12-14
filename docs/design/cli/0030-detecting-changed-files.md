# Detecting changed source files by modification time

The source worker polls project files using modification times, accounting for coarse kernel
timestamps, concurrent saves during parsing, and how Windows reports directory entries.

- **Lag margin and re-reads:** On Linux, file modification times come from a coarse kernel clock
  and can lag by a tick, and a file can also be saved while a parse is reading it. On every
  platform, any modification time within `STAMP_LAG` of the parse start, or after it, is dropped so
  the next poll reads the file again. `STAMP_LAG` is a safety margin, not a measured tick length.
- **Directory listings on Windows:** Modification times are read from directory listings rather
  than by opening each file, matching file names case-insensitively.
- **Individual symlink lookups:** A Windows directory listing reports a symlink's own modification
  time rather than its target's, so symlinks are left out of the listed times and looked up one by
  one.

## Applies to

- `auxtools-cli/src/code.rs`: `STAMP_LAG`, `Watched`, `unless_saved_since`, `listed_times`,
  `listed`

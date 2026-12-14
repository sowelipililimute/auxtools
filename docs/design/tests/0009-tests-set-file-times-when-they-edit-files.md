# Updating file modification times when tests edit or replace files

The launcher and source worker detect edits by modification time (see
[detecting changed files](../cli/0030-detecting-changed-files.md)), so tests that copy or edit a
file set its modification time explicitly.

- On Windows, copying a file preserves the source's modification time, so copying over an existing
  file does not register as a change. Tests that copy a file into place set its modification time to
  now, matching an editor save.
- File modification times can be coarser than the gap between a build and an edit, giving an edit
  right after a build the same timestamp as the `.dmb`. A test that edits a source file to trigger a
  rebuild sets the edited file's modification time later than the `.dmb`'s.

## Applies to

- `tests/dap_test/src/groups/reloading.rs`: `resource_saved`
- `tests/launcher_test/src/main.rs`: `edited_after_build`

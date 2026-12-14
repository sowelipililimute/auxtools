# DreamMaker names included files relative to the including `.dme`

DreamMaker names an included file by the include path in the `.dme` that includes it. In the DAP
host, `lib/tool.dm` (included by `lib/lib.dme`) is named `tool.dm`, while `sub/tool.dm` (included by
the world's `.dme`) is named `sub/tool.dm`, which ends in the other's name. See
[mapping debug file names](../cli/0031-mapping-debug-file-names.md) for DreamMaker's file naming and
how source names are matched.

The markers `// @lib_tool` in `tests/dap_test_host/lib/tool.dm` and `// @sub_tool` in
`tests/dap_test_host/sub/tool.dm` must stay on the same line number. Only then would a breakpoint
wrongly matched by line and the end of the name stop in the wrong file, letting the test catch a
matching bug. `files_another_environment_names` asserts that the two lines are equal, and that
assertion must stay.

## Applies to

- `tests/dap_test/src/groups/basics.rs`: `files_another_environment_names`
- `tests/dap_test_host/lib/lib.dme`
- `tests/dap_test_host/lib/tool.dm`
- `tests/dap_test_host/sub/tool.dm`

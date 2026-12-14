# Line and branch coverage

auxtools records source line and branch coverage for a whole world run through `auxtools launch`,
counting how many times execution reaches each executable source line and each conditional branch
outcome with no changes to your DM source. Compile your world with `#define DEBUG` in the `.dme` so
DreamMaker writes line numbers into the `.dmb`. See [README.md](../README.md) for installation.

## Recording a whole run

```sh
auxtools launch tgstation.dmb --lcov coverage.info
auxtools launch tgstation.dmb --no-hot-reload --lcov coverage.info --cobertura coverage.xml
```

Pass `--lcov FILE`, `--cobertura FILE`, or both to `auxtools launch` to record coverage from the
world's first line (including global variable initializers) until it exits. Recording branch
outcomes hooks conditional instructions and their successor opcodes, so CPU-heavy DM loops run
slower while coverage is active. In CI, you can add `--no-hot-reload` when source files are not
edited.

Across a `world.Reboot()`, the launcher combines each world load into one report by summing hit
counts for each line and branch. When the world shuts down and exits, the launcher writes the
requested files and prints a summary line such as:

```text
Coverage: 412 of 9131 lines covered (4.5%), 184 of 3920 branches covered (4.7%) in 37 of 652 files
```

With `--detach`, the background launcher writes the report files when the world exits (for example,
after `auxtools stop`).

If the world process crashes or is terminated instead of shutting down, no report file is written.
The launcher keeps its normal exit codes (`0` when the world exited with code `0`, `4` when it
exited with another code or was terminated), except that when the world exits with code `0` without
reporting coverage, the launcher exits with code `1`.

## Report formats

Both formats list every executable line and every conditional or multiway decision in every file of
the world with its hit counts, including unexecuted lines and branches. File paths are relative to
the `.dme` directory (such as `code/game/atoms.dm`) with forward slashes.

- **LCOV (`--lcov FILE`):** Writes one record per file containing `SF:`, a `DA:line,hits` entry for
  each executable line, a `BRDA:line,block,branch,taken` entry for each branch outcome (`-` when
  the decision was never evaluated, `0` when another outcome of that decision ran, or the hit
  count), `BRF:`, `BRH:`, `LF:`, and `LH:`. Supported by `genhtml`, Codecov, Coveralls, and editor
  extensions that show coverage in the gutter.
- **Cobertura XML (`--cobertura FILE`):** Writes one `<package>` per directory, one `<class>` per
  file, and one `<line>` (`number` and `hits`) per executable line, with `<source>` set to `.`.
  Lines with branches include `branch="true"` and `condition-coverage`, `<coverage>` reports branch
  totals (`branches-covered`, `branches-valid`) and `branch-rate`, and `<package>` and `<class>`
  report `branch-rate`. Supported by GitLab, Jenkins, Azure Pipelines, and Codecov.

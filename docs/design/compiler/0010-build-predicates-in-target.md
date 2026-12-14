# BYOND build predicates in `target.rs`

DreamMaker's output changes across BYOND builds, and dmasm compiles for a chosen `ByondVersion`.
Every build threshold is a named predicate on `ByondVersion` in `target.rs`, with no build
comparison or threshold written anywhere else so one file lists everything that varies by build.
Supporting a new BYOND build means adding or moving predicates there.

Predicates compare only the build number and never the major version, because BYOND numbers builds
upward across major versions (515.1647 is followed by 516.1648). This invariant holds only while
BYOND continues doing so.

## `isnan()` and `isinf()` on constants

BYOND 515 builds do not fold `isnan()` or `isinf()` of a constant. Builds 516.1670 and 516.1672
onward (`folds_nan_tests_cleanly`) fold them directly to the constant. Other BYOND 516 builds
compile them to `PushInt result; GetFlag`, where `GetFlag` returns the flag from the previous test
rather than the result, and dmasm reproduces that sequence while warning with `ByondFoldedTestFlag`.
Build 516.1671 (`folds_within_nan_tests`) folds them only inside another expression and emits
`PushInt result; GetFlag` when they stand alone.

## Build-dependent parser options

Build-dependent behavior in the SpacemanDMM fork follows the same rule. The fork holds no BYOND
build numbers of its own, and its `Context` options name the older behavior and default to off so
the fork tracks current BYOND. `ByondVersion::read_as` translates `target.rs` predicates into those
options:

- **Legacy movable `/image` built-ins (`legacy_movable_image_builtins`, before 515.1638):** On
  515.1637, `/image` (and `/mutable_appearance` through it) declares the legacy `/atom/movable`
  variables (`bounds`, `bound_x`, `bound_y`, `bound_width`, `bound_height`, `const locs`,
  `step_size`, `step_x`, `step_y`) and the 19 `/atom` interaction procs (`Click`, `Cross`,
  `Enter`, `MouseDown`, `Stat`, and the rest). From 515.1638 onward, those members are absent.
- **Image-derived `/mutable_appearance` (`image_derived_mutable_appearance`, before 515.1643):**
  Before 515.1643, `/mutable_appearance` is a plain `stddef.dm` subtype of `/image` that inherits
  `contents`, `loc`, `x`, `y`, and `z` and lacks `vis_flags` and `vis_locs`. From 515.1643 onward,
  it keeps `parent_type = /image` and inherits user-defined members from `/image` and `/datum`,
  but hides `/image`'s built-in `contents`, `loc`, `x`, `y`, and `z` while adding `vis_flags` and
  `vis_locs` (plus writable `pixloc` in BYOND 516).
- **`/mutable_appearance` without built-in procs (`mutable_appearance_without_builtin_procs`,
  515.1643 only):** On 515.1643, `/mutable_appearance` hides all inherited built-in procs (`New`,
  `Del`, `Read`, `Topic`, `Write`, `Bump`, `Move`) while still inheriting user-defined procs from
  `/image` and `/datum`. Build 515.1644 restored those built-in procs.
- **Ternary `:` inside parentheses (`ternary_waits_in_parentheses`, before 515.1646):** Before
  515.1646, a ternary still waiting for its `:` keeps waiting inside parentheses: a parenthesized
  expression and the arguments of a call, `list()`, `new`, `locate()`, `input()`, `call()()`, or a
  field or safe call. While it waits, a `:` directly after a literal, a call, or a list index ends
  the ternary's first branch, so those builds refuse `a ? max("x":len, 1) : 2` and
  `a ? ("x":len) : 2` ("missing comma ',' or right-paren ')'"). From 515.1646 onward, they build. A
  `:` after a name or `null` is a field access on every build. `ByondVersion::read_as` enables this
  behavior through `Context::set_pre_1646_ternary_waits`.
- **Pre-516 built-ins (`declares_516_builtins`, 516.1648 onward):** Before 516.1648, DreamMaker
  does not declare the BYOND 516 types (`/alist`, `/callee`, `/pixloc`, `/vector`), the new
  built-in variables (`icon_w`, `icon_z`, `pixloc`, `/callee/invisibility`, and `/sound`'s `atom`
  and `transform`), or the BYOND 516 global procs such as `lerp()`, so code can define them freely
  and those four types inherit from `/datum`.

The four built-in predicates define five effective built-in tree configurations
(`BUILTIN_CONFIG_COUNT`, indexed by `builtin_config_index`), shared by the compiler, hot reload,
and debug server through `compiler::builtin_object_tree`.
- **Empty parentheses (`omits_empty_parens`, before 516.1682):** Before 516.1682, DreamMaker reads
  `()` as an omitted expression wherever it is the entirety of an argument (to a proc call, `new`,
  `call()()`, `.()`, `..()`, `CRASH()`, `list()`, `istype()`, or `input()`), a list index
  (`l[()]`), a string embed (`"[()]"`), either branch of `?:`, or a `return` value. In those
  positions, it compiles identically to an omitted expression (`PushVal null`, while `return ()` is
  a bare `return` that returns `.`). Everywhere else, and everywhere from 516.1682 onward,
  DreamMaker refuses `()` ("missing expression").
- **Parent-first type defaults (`compiles_parent_defaults_first`, 516.1685 onward):** Starting in
  516.1685, DreamMaker compiles a parent type's variable defaults before a subtype's, turning a
  default that reads a subtype's variable into a cross-reference loop that earlier builds accept.

## Applies to

- `dmasm/compiler/src/target.rs`: `ByondVersion` and its predicates (including
  `folds_nan_tests_cleanly`, `folds_within_nan_tests`, `legacy_movable_image_builtins`,
  `image_derived_mutable_appearance`, `mutable_appearance_without_builtin_procs`,
  `ternary_waits_in_parentheses`, `declares_516_builtins`, `omits_empty_parens`, and
  `compiles_parent_defaults_first`), `ByondVersion::read_as`, `BUILTIN_CONFIG_COUNT`,
  `builtin_config_index`
- `dmasm/compiler/src/compiler.rs`: `builtin_object_tree`, `builtins_tree`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `emit_tests` (for the `isnan()` and `isinf()`
  cases)
- `dmasm/compiler/src/compiler/fold.rs`: `constant` (for the `isnan()` and `isinf()` cases)

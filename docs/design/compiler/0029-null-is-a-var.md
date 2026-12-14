# Compiling `null` literals as variable reads

DreamMaker compiles a `null` literal as a read of the `null` variable (`GetVar null`) wherever a
variable is allowed, and emits `PushVal null` elsewhere. The two forms behave the same. To match
DreamMaker, dmasm represents `null` as `Variable::Null`.

By contrast, DreamMaker compiles an omitted argument (`f(a, , b)`, including in `list()` and `new`)
and the missing else arm of a conditional (`a ? b :`) as `PushVal null`, never as a read of `null`.
A trailing comma adds no argument: `f(1, )` passes one argument, and `f(, )` passes one omitted
argument. The parser represents both forms as `Term::Omitted`, distinct from a written `null`
(`Term::Null`), and dmasm compiles `Term::Omitted` to `PushVal null`.

When pointing to the first difference, the comparison tool's `first_difference` skips places where
dmasm has `PushVal null` and DreamMaker has `GetVar null`, though they still count as differences
when judging a match.

## Applies to

- `dmasm/compiler/src/compiler/term.rs`: the `Null` term, the `Omitted` term
- `dmasm/compiler/examples/compare_dreammaker/compare.rs`: `first_difference`

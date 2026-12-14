# Inverse trigonometry folding and glibc rounding differences

DreamMaker converts radians to degrees in `f64`, but the intermediate radians' precision depends on
the platform, BYOND build, and glibc version where DreamMaker ran. Because the compiler cannot know
which glibc built a running world, dmasm always folds `arcsin()`, `arccos()`, and `arctan()` with
`f64` radians (`degrees`), matching Windows and Linux with glibc before 2.41.

Windows DreamMaker, and DreamMaker 515.1643 and earlier, compute the radians in `f64`. Linux
DreamMaker from 515.1644 onward calls the `f32` inverse trigonometric functions. glibc before 2.41
returns their x87 result unrounded (the same value as `f64`), whereas glibc 2.41 and later round it
to `f32` before converting to degrees, folding `arctan(2)` to `63.43495` instead of `63.434948`.

From 515.1644 onward (`has_single_inverse_trig`), the compiler also evaluates the result from
`f32`-rounded radians (`degrees_of_single_radians`) and emits a `FoldedAngle` warning with both
values when they differ, without using the rounded value. A proc reloaded into a world built on
Linux with glibc 2.41 or later can therefore hold an angle one `f32` step from what that DreamMaker
folded, and the warning shows where.

The comparison tool probes the installed DreamMaker once (`rounds_radians`, checking whether
`arctan(2)` folds to `63.43495`). When it rounds, the tool accepts cases listed as rounded-angle
differences after substituting DreamMaker's rounded angles.

## Applies to

- `dmasm/compiler/src/compiler/versions.rs`: `degrees`, `degrees_of_single_radians`
- `dmasm/compiler/src/compiler/fold.rs`: `warn_angle`
- `dmasm/compiler/src/target.rs`: `has_single_inverse_trig`
- `dmasm/compiler/examples/compare_dreammaker/main.rs`: `rounds_radians` and its use in `main`
- `dmasm/compiler/examples/compare_dreammaker/compare.rs`: `take_rounded_angles`

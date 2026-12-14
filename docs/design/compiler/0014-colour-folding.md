# Color folding in `rgb()` and `rgb2num()`

DreamMaker folds constant `rgb()` and `rgb2num()` calls into text or lists at compile time. The
resulting bytes depend on where DreamMaker rounds to `f32`, and its HCY color space uses custom
weights. Doing all arithmetic in `f64` or all in `f32` produces different bytes near
half-integers, and for color spaces other than RGB, `rgb2num()` folding precision varies across
builds and platforms.

## `rgb()`

- The compiler converts a color percentage to a fraction of `1` in `f32` on every build, and runs
  the remaining color calculation in `f64` to approximate Linux DreamMaker's 80-bit x87 registers.
  An input whose intermediate lands within one `f64` rounding step of a channel tie, such as
  `rgb(24, 100, 0.49019605, space = COLORSPACE_HSV)`, can still differ by one from Linux DreamMaker
  and emits `FoldedRgb`.
- Linux DreamMaker changed its intermediate rounding in 515.1644 (`rounds_colours_through_single`),
  when BYOND switched from GCC 4.4.7 to GCC 11.4.1:
  - From 515.1644 onward, hue and color intermediates stay in x87 without spilling to `f32`, and
    each scaled channel plus `0.5` is stored to `f32` before signed 32-bit truncation
    (`cvttss2si`). For example, `0.4999999701976776 + 0.5` (`1.0 - 2^-25`) rounds to `1.0` in `f32`
    and produces `1`. Hue reduction uses `rem_euclid(360.0) / 60.0` so large hues up to `1e18` do
    not lose precision in `f64` subtraction, and hues with magnitude at least `1e6` (inclusive, or
    `NaN`) emit `FoldedRgb` because Windows `f32` loses fractional turns starting at `1e6` (and at
    `1e19` and above, Linux x87 does too).
  - Before 515.1644 (515.1637 through 515.1643), hue conversion spills `h / 60`, `h / 360`, the
    wrapped hue, its offset differences, and the three basis components to `f32` across `floorf`
    and `fabsf` calls. HSL also spills `l * 255` and `l * 255 - 127.5` to `f32` across `fabsf`.
    All three spaces truncate each scaled channel plus `0.5` directly from x87 (`fistpl`) without
    storing to `f32`.
- HSV, HSL, and HCY convert each final channel to a signed 32-bit integer before clamping to
  `0..=255`, so values outside `i32` (including `NaN` and infinities) become `i32::MIN` and clamp
  to `0`. Direct RGB channels clamp before conversion.
- In HCY, chroma is scaled to the hue's maximum at the given luminance. BYOND's weights are `f32`
  values red `0.299`, green `0.557`, and blue `0.114` (the green weight is not the usual `0.587`),
  and both scaling denominators add `1e-20` (`f32`). Chroma and luminance are not clamped.

## `rgb2num()`

- The color space argument is truncated to a whole number. Any value other than `1`, `2`, and `3`
  means RGB, including `null` and text.
- The compiler folds only RGB results and leaves HSV, HSL, and HCY results to run time, because
  their folded precision differs across builds and platforms and would match DreamMaker on only some
  builds.

## Applies to

- `dmasm/compiler/src/target.rs`: `rounds_colours_through_single`, `clamps_hsv_colours`
- `dmasm/compiler/src/compiler/fold.rs`: `share`, `channel`, `hue_rgb`, `hsv_text`, `hsl_text`,
  `hcy_text`, `rgb_text`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `rgb2num_space`, `rgb2num_const`

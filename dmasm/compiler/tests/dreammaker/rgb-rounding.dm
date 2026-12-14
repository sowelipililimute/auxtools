// Guards: rgb() constant folding matches Linux DreamMaker across the 515.1644 rounding threshold and 516.1657 HSV clamping threshold
/proc/hsv_boundary()
	return rgb(0, 0, 70, space = COLORSPACE_HSV)

/proc/hsv_alpha_boundary()
	return rgb(158, 53, 70, 64, COLORSPACE_HSV)

/proc/hsl_null_alpha_boundary()
	return rgb(10, 20, 50, null, COLORSPACE_HSL)

/proc/hsl_grey_70()
	return rgb(0, 0, 70, space = COLORSPACE_HSL)

/proc/hcy_grey_70()
	return rgb(0, 0, 70, space = COLORSPACE_HCY)

/proc/hcy_boundary()
	return rgb(330, 60, 75, space = COLORSPACE_HCY)

/proc/hsv_post_half_single()
	return rgb(0, 0, 0.19607842, space = COLORSPACE_HSV)

/proc/hsl_post_half_single()
	return rgb(0, 0, 0.19607842, space = COLORSPACE_HSL)

/proc/hcy_post_half_single()
	return rgb(0, 0, 0.19607842, space = COLORSPACE_HCY)

/proc/hsv_half_50()
	return rgb(0, 0, 50.3921547, space = COLORSPACE_HSV)

/proc/hsl_half_50()
	return rgb(0, 0, 50.3921547, space = COLORSPACE_HSL)

/proc/hcy_half_50()
	return rgb(0, 0, 50.3921547, space = COLORSPACE_HCY)

/proc/hsv_hue_sectors()
	return list(
		rgb(-720, 73, 70, space = COLORSPACE_HSV),
		rgb(-60, 73, 70, space = COLORSPACE_HSV),
		rgb(59.9999, 73, 70, space = COLORSPACE_HSV),
		rgb(60, 73, 70, space = COLORSPACE_HSV),
		rgb(200, 100, 75, space = COLORSPACE_HSV),
		rgb(359.9999, 73, 70, space = COLORSPACE_HSV),
		rgb(360, 73, 70, space = COLORSPACE_HSV),
	)

/proc/hsl_hue_sectors()
	return list(
		rgb(-359.9, 73, 50, space = COLORSPACE_HSL),
		rgb(30, 73, 50, space = COLORSPACE_HSL),
		rgb(120, 73, 50, space = COLORSPACE_HSL),
		rgb(240, 73, 50, space = COLORSPACE_HSL),
		rgb(330, 53, 90, space = COLORSPACE_HSL),
	)

/proc/hcy_edges()
	return list(
		rgb(0, 100, 0, space = COLORSPACE_HCY),
		rgb(0, 100, 100, space = COLORSPACE_HCY),
		rgb(0, 100, 29.9, space = COLORSPACE_HCY),
		rgb(120, 100, 55.7, space = COLORSPACE_HCY),
		rgb(240, 100, 11.4, space = COLORSPACE_HCY),
		rgb(0, -50, -50, space = COLORSPACE_HCY),
		rgb(50, 300, 92, space = COLORSPACE_HCY),
	)

/proc/hsv_unclamped()
	return list(
		rgb(h = 90, s = 100.4, v = 64),
		rgb(h = -30, s = 150, v = 64),
		rgb(0, -50, -50, space = COLORSPACE_HSV),
	)

/proc/extreme_channels()
	return list(
		rgb(1e20, -1e20, 300),
		rgb(0, 1e10, 1e10, space = COLORSPACE_HSV),
		rgb(0, 100, 1e6, space = COLORSPACE_HSV),
		rgb(0, 100, 1e9, space = COLORSPACE_HSV),
		rgb(0, 1e10, 1e10, space = COLORSPACE_HSL),
		rgb(0, 1e10, 1e10, space = COLORSPACE_HCY),
		rgb(120, 100, 1e10, space = COLORSPACE_HCY),
		rgb(0, 100, 1e6, space = COLORSPACE_HCY),
		rgb(0, 100, 1e9, space = COLORSPACE_HCY),
		rgb(0, 100, 1.#INF, space = COLORSPACE_HSV),
		rgb(0, 100, 1.#INF, space = COLORSPACE_HCY),
	)

/proc/large_hues()
	return list(
		rgb(1e6, 100, 100, space = COLORSPACE_HSV),
		rgb(-1e6, 100, 100, space = COLORSPACE_HSV),
		rgb(1e9, 100, 100, space = COLORSPACE_HSV),
		rgb(-1e9, 100, 100, space = COLORSPACE_HSV),
		rgb(1e12, 100, 100, space = COLORSPACE_HSV),
		rgb(-1e12, 100, 100, space = COLORSPACE_HSV),
		rgb(1e18, 100, 100, space = COLORSPACE_HSV),
		rgb(-1e18, 100, 100, space = COLORSPACE_HSV),
		rgb(1e18, 100, 50, space = COLORSPACE_HSL),
		rgb(-1e18, 100, 50, space = COLORSPACE_HSL),
		rgb(1e18, 100, 50, space = COLORSPACE_HCY),
		rgb(-1e18, 100, 50, space = COLORSPACE_HCY),
	)

/proc/dynamic_alpha_and_space(a)
	return list(
		rgb(a, 20, 50, null, COLORSPACE_HSL),
		rgb(a, 20, 50, "x", COLORSPACE_HSL),
		rgb(10, 20, 50, null, a),
		rgb(10, 20, 50, "x", a),
	)

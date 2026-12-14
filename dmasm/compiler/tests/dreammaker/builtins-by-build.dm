// Guards: `x:bounds` and `x:vis_flags` on an /atom search its subtypes, because /atom declares neither (`bounds` is a /atom/movable var, `vis_flags` a /turf and /atom/movable one)
/turf/zt/var/static/bounds = 1
/area/zt/var/static/vis_flags = 2
/proc/t01(atom/x)
	return x:bounds
/proc/t02(atom/x)
	return x:vis_flags
/proc/t03(atom/movable/x)
	return x:bounds + x:vis_flags
/proc/t04(turf/x)
	return x:vis_flags
// Guards: before BYOND 516 there is no built-in `pixloc`, so a declared one is written through an /atom like any var
// Builds: -515.1647
/atom/movable/var/pixloc
/obj/var/icon_w = 1
/proc/t05(atom/a)
	a:pixloc = null
	return a:icon_w
// Guards: before BYOND 516, /alist, /callee, /pixloc, and /vector are ordinary root types under /datum, and a global `lerp()` is a proc of the code
// Builds: -515.1647
/alist/var/static/v0 = 0
/zz/var/v0 = 1
/vector/var/v1 = 1
/zz/var/static/v1 = 2
/proc/lerp(a, b, t)
	return a + (b - a) * t
/proc/t06(x)
	return x:v0 + x:v1
/proc/t07()
	return lerp(1, 2, 0.5)
/proc/t08()
	return list(/alist, /vector)
// Guards: before BYOND 516, `/sound` has no `atom` var, so `x:atom` finds the one code declares
// Builds: -515.1647
/datum/q/var/static/atom = 1
/proc/t09(x)
	return x:atom
// Guards: `/image` never declares `vis_flags`, has `contents`, `Bump()`, and `Move()`, `/client` has `pixel_step_size`, `/world` has `channel`, and `/dm_filter` lacks `blend_mode`, `density`, `factor`, `threshold`, and `transform`
/image/sub_vf/var/static/vis_flags = 1
/dm_filter/var/static/blend_mode = 2
/dm_filter/var/static/density = 3
/dm_filter/var/static/factor = 4
/dm_filter/var/static/threshold = 5
/dm_filter/var/static/transform = 6
/proc/t10(image/i, client/c, dm_filter/f)
	i.Bump(null)
	i.Move(null)
	return list(i.contents, i:vis_flags, c.pixel_step_size, world.channel, f.blend_mode, f.density, f.factor, f.threshold, f.transform)
// Guards: on BYOND 515.1637, `/image` and `/mutable_appearance` include legacy movable variables and atom procs
// Builds: -515.1637
/proc/t11(image/i, mutable_appearance/m)
	i.Click()
	m.Enter(null)
	return list(i.bounds, i.bound_width, i.locs, i.step_size, m.bounds, m.step_x)
// Guards: from BYOND 515.1638, `/image` drops legacy movable variables so a subtype's static `bounds` is found via `:`
// Builds: 515.1638-
/image/sub_b/var/static/bounds = 7
/proc/t12(image/i)
	return i:bounds
// Guards: before BYOND 515.1643, `/mutable_appearance` inherits `loc`, `x`, `y`, `z`, and `contents` from `/image` and inherits a user static `vis_flags` on `/image`
// Builds: -515.1642
/image/var/static/vis_flags = 8
/proc/t13(mutable_appearance/m)
	return list(m.loc, m.x, m.y, m.z, m.contents, m.vis_flags, m:vis_flags)
// Guards: from BYOND 515.1643, `/mutable_appearance` drops built-in `loc`/`x`/`y`/`z`/`contents`, adds `vis_flags` and `vis_locs` shadowing `/image`, and still inherits user members from `/image`
// Builds: 515.1643-
/image/var/static/vis_flags = 9
/image/var/user_img_var = 10
/mutable_appearance/sub_loc/var/static/loc = 11
/proc/t14(image/i, mutable_appearance/m)
	return list(i:vis_flags, m.vis_flags, m:vis_flags, m.vis_locs, m:loc, m.user_img_var)
// Guards: on BYOND 515.1643 alone, `/mutable_appearance` has no built-in procs so it may declare `proc/New`
// Builds: 515.1643-515.1643
/mutable_appearance/proc/New()
	return 12
/proc/t15(mutable_appearance/m)
	return m.New()
// Guards: from BYOND 515.1644, `/mutable_appearance` exposes built-in procs `New`, `Del`, `Read`, `Topic`, `Write`, `Bump`, and `Move`
// Builds: 515.1644-
/proc/t16(mutable_appearance/m)
	m.Bump(null)
	m.Move(null)
	m.Read(null)
	m.Write(null)
// Guards: from BYOND 516.1648, `/mutable_appearance` has writable `pixloc`, `/alist` has `RemoveAll()`, `/pixloc` has `Copy()`, `Interpolate()`, and `Normalize()`, `/vector` has `Copy()`, and `/callee` has const `invisibility`
// Builds: 516.1648-
/proc/t17(mutable_appearance/m, alist/a, pixloc/p, vector/v)
	m.pixloc = p
	a.RemoveAll(1)
	p.Copy()
	p.Interpolate(p, 0.5)
	p.Normalize()
	v.Copy()
	return list(m.pixloc, callee.invisibility)

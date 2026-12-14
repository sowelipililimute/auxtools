// Guards: `for ... in` loops assigning each item to a field, `::` static, element, or other place
/datum/w
	var/y
	var/datum/w/n
	var/list/l
	var/static/s
	var/static/datum/w/sd
	proc/g()
		return src
	proc/m()
		for (src.y in list(1))
			world << 1
		for (y in list(1))
			world << 1
/proc/f()
	return new /datum/w
var/gp
var/datum/w/gw
/proc/t01(datum/w/a, list/l)
	for (a.y in list(5))
		world << a.y
/proc/t02(datum/w/a, list/l)
	for (a::s in list(5))
		world << 1
/proc/t03(datum/w/a, list/l)
	for (l[1] in list(5))
		world << 1
/proc/t04(datum/w/a, list/l)
	for (a.y)
		world << 1
/proc/t05(datum/w/a, list/l)
	for (a.n.y in list(5))
		world << 1
/proc/t06(datum/w/a, list/l)
	for (a::sd.y in list(5))
		world << 1
/proc/t07(datum/w/a, list/l)
	for (a.l[1] in list(5))
		world << 1
/proc/t08(datum/w/a, list/l)
	for (f().y in list(5))
		world << 1
/proc/t09(datum/w/a, list/l)
	for (global.gp in list(5))
		world << 1
/proc/t10(datum/w/a, list/l)
	for (/datum/w::s in list(5))
		world << 1
/proc/t11(datum/w/a, list/l)
	for (a:y in list(5))
		world << 1
/proc/t12(datum/w/a, list/l)
	for (a.y as anything in list(5))
		world << 1
/proc/t13(datum/w/a, list/l)
	for (a.g().y in list(5))
		world << 1
/proc/t14(datum/w/a, list/l)
	for (a.y as obj)
		world << 1
/proc/t15(datum/w/a, list/l)
	for ((a.y) in list(5))
		world << 1
/proc/t16(datum/w/a, list/l)
	for (a.n in list(5))
		world << 1
/proc/t17(datum/w/a, list/l)
	for (a.n)
		world << 1
/proc/t18(datum/w/a, list/l)
	for (gw in list(5))
		world << 1
/proc/t19(datum/w/a, list/l)
	for (a.n:y in list(5))
		world << 1
/proc/t20(datum/w/a, list/l)
	for (*a in list(5))
		world << 1
/proc/t21(datum/w/a, list/l)
	for (a.y in list(5))
		for (a.n.y in list(6))
			world << a.y
/proc/t22(datum/w/a, list/l)
	for (a.y in list(5))
		if (a.y)
			continue
		break
/proc/t23(datum/w/a, list/l)
	for ((a) in list(5))
		world << 1
/proc/t24(datum/w/a, list/l)
	for (usr.y in list(5))
		world << 1
/proc/t25(datum/w/a, list/l)
	for (a.y in l)
		world << a.y
	return a.y
/proc/t26(datum/w/a, list/l)
	for (a::sd.n.y in list(5))
		world << 1
/proc/t27(datum/w/a, list/l)
	for (l[a.y] in list(5))
		world << 1
/proc/t28(datum/w/a, list/l)
	for (a.n as mob in list(5))
		world << 1
/proc/t29(datum/w/a, list/l)
	for (a.n.n in world)
		world << 1
// Guards: `for ... in` places whose loop body reads or writes through the same holder, and places in datum procs
/datum/w
	var/y
	var/datum/w/n
	var/mob/m
	var/list/l
	var/static/mob/sm
	proc/ma()
		for (src.n in world)
			world << 1
	proc/mb()
		for (n.y in list(1))
			world << n.y
	proc/mc()
		for (l[1] in list(1))
			world << 1
	proc/md()
		for (src.m in world)
			world << m
	proc/me()
		for (sm in world)
			world << 1
	proc/mf()
		for (.)
			world << 1
	proc/mg()
		for (. in l)
			world << 1
	proc/mh()
		for (n.y in list(1))
			world << 1
	proc/mi()
		for (src.n.y in list(1))
			world << n.y
	proc/mj()
		for (n.y in list(1))
			world << y
/proc/f()
	return new /datum/w
var/gp
var/mob/gm
var/list/gl
/proc/s01(datum/w/a, list/l, b)
	for (l[1])
		world << 1
/proc/s02(datum/w/a, list/l, b)
	for (a.n.y in a.n.l)
		a.n.y = 2
/proc/s03(datum/w/a, list/l, b)
	for (a.n.y in a.n.l)
		world << a.n.l
/proc/s04(datum/w/a, list/l, b)
	for (a.n.y in l)
		a.n.y = 2
/proc/s05(datum/w/a, list/l, b)
	for (gm in world)
		world << 1
/proc/s06(datum/w/a, list/l, b)
	for (global.gm in world)
		world << 1
/proc/s07(datum/w/a, list/l, b)
	for (gl[1] in world)
		world << 1
/proc/s08(mob/a, list/l, b)
	for (a.loc in world)
		world << 1
/proc/s09(mob/a, list/l, b)
	for (a.client in l)
		world << 1
/proc/s11(mob/a, list/l, b)
	for (a.key in l)
		world << 1
/proc/s12(datum/w/a, list/l, b)
	for (a.y in l)
		a.y = 2
/proc/s13(datum/w/a, list/l, b)
	for (a.n.y in l)
		world << a.n.y
/proc/s14(datum/w/a, list/l, b)
	for (a.n.y in l)
		world << a.n.l
/proc/s15(datum/w/a, list/l, b)
	for (a.n.y in l)
		world << a.y
/proc/s16(datum/w/a, list/l, b)
	for (a.n.m in l)
		world << a.n.l
/proc/s17(datum/w/a, list/l, b)
	for (a.n.m in l)
		world << a.y
/proc/s18(datum/w/a, list/l, b)
	for (a.n.n.y in l)
		world << a.n.y
/proc/s19(datum/w/a, list/l, b)
	for (a.y in l)
		world << a.n
/proc/s20(datum/w/a, list/l, b)
	for (a.l[1] in l)
		world << a.y
/proc/s21(mob/a, list/l, b)
	for (a.loc)
		world << 1
/proc/s22(mob/a, list/l, b)
	for (b)
		world << 1
/proc/s23(mob/a, list/l, b)
	for (l)
		world << 1
/proc/s25(mob/a, list/l, b)
	var/list/q = l
	for (q[1])
		world << 1
/proc/s26(mob/a, list/mob/l, b)
	for (l[1])
		world << 1
/proc/s27(mob/a, list/l, b)
	for (l[1] as anything)
		world << 1
/proc/s28(mob/a, list/l, b)
	for (global.gp)
		world << 1
/proc/s29(mob/a, list/l, b)
	for (a.key)
		world << 1
/proc/s30(mob/a, list/l, b)
	for (global.gm)
		world << 1
/proc/s31(mob/a, list/l, b)
	for (a.loc in l)
		world << 1
/proc/s32(mob/a, list/l, b)
	for (a.loc as anything in world)
		world << 1
// Guards: `for (PLACE)` without `in`, `global.x` loop variables, and element places
/datum/w
	var/y
	var/datum/w/n
	var/mob/m
	var/list/l
	var/static/mob/sm
	var/static/s
/proc/f()
	return new /datum/w
var/gp
var/mob/gm
var/datum/w/gw
var/list/gl
/proc/u01(datum/w/a, list/l, b)
	for (a.l[1])
		world << 1
/proc/u02(datum/w/a, list/l, b)
	for (l[1][2])
		world << 1
/proc/u03(datum/w/a, list/l, b)
	for (*b)
		world << 1
/proc/u04(datum/w/a, list/l, b)
	for (a::s)
		world << 1
/proc/u05(datum/w/a, list/l, b)
	for ((a.y))
		world << 1
/proc/u06(datum/w/a, list/l, b)
	for (a::sm)
		world << 1
/proc/u07(datum/w/a, list/l, b)
	for (global.gw.m in world)
		world << 1
/proc/u08(datum/w/a, list/l, b)
	for (global.gw.n in world)
		world << 1
/proc/u09(datum/w/a, list/l, b)
	for (global.gl in l)
		world << 1
/proc/u11(mob/a, list/l, b)
	for (a.overlays in l)
		world << 1
/proc/u13(mob/a, list/l, b)
	for (a.verbs in l)
		world << 1
/proc/u14(mob/a, list/l, b)
	for (a.vis_contents in l)
		world << 1
/proc/u16(mob/a, list/l, b)
	for (a.filters in l)
		world << 1
/proc/u17(mob/a, list/l, b)
	for (a.underlays in l)
		world << 1
/proc/u18(mob/a, list/l, b)
	for (a.vis_locs in l)
		world << 1
/proc/u20(datum/w/a, list/l, b)
	for (a.n.y in l)
		world << 1
	world << a.n.y
/proc/u21(datum/w/a, list/l, b)
	for (a.n.y in l)
		b = 1
		world << a.n.y
/proc/u22(datum/w/a, list/l, b)
	for (a.n.m in world)
		world << a.n.y
/proc/u23(datum/w/a, list/l, b)
	for (a.n.y as anything in l)
		world << a.n.y
/proc/u24(datum/w/a, list/l, b)
	for (a.n.l[1] in l)
		world << a.n.y
/proc/u25(datum/w/a, list/l, b)
	for (a.n.l[1] in l)
		world << a.n.l[1]
/proc/u26(datum/w/a, list/l, b)
	for (a.l[1] in l)
		world << a.l
/proc/u27(datum/w/a, list/l, b)
	for (a.n.n.y in l)
		world << a.n.n.y
/proc/u28(datum/w/a, list/l, b)
	for (a.n.y in l)
		a.n.g()
/datum/w/proc/g()
/proc/u29(datum/w/a, list/l, b)
	for (a.n.y in l)
		if (a.n.y)
			world << 1
/proc/u30(datum/w/a, list/l, b)
	for (a.n:y in l)
		world << a.n.y
/proc/u31(datum/w/a, list/l, b)
	for (a.n.y in l)
		break
	world << a.n.y
/proc/u34(client/a, list/l, b)
	for (a.screen in l)
		world << 1
	for (a.images in l)
		world << 1
	for (a.mob in world)
		world << 1
	for (a.eye in world)
		world << 1
/proc/u35(mob/a, list/l, b)
	for (a.client in world)
		world << 1
	for (a.client)
		world << 1
/proc/u36(datum/w/a, list/l, b)
	for (global.gp in world)
		world << 1
	for (global.gl[1] in world)
		world << 1
/proc/u37(list/mob/a, list/l, b)
	for (a[1] in world)
		world << 1
/proc/u38(datum/w/a, list/l, b)
	for (a.n.y in l)
		world << a.n.y
		world << a.n.y
// Guards: the cache after storing to a place two fields deep
/datum/w
	var/y
	var/datum/w/n
	var/list/l
/proc/w01(datum/w/a, list/l, b)
	for (l[a?.y] in l)
		b = 1
/proc/w02(datum/w/a, list/l, b)
	for (a.n.y in l)
		b = a.n?.y
/proc/w03(datum/w/a, list/l, b)
	for (a.y in l)
		b = a.y
/proc/w04(datum/w/a, list/l, b)
	for (a.y in l)
		a.y++
/proc/w05(datum/w/a, list/l, b)
	for (a.n.y in l)
		a.n.y++
/proc/w06(datum/w/a, list/l, b)
	for (a.n.y in l)
		b = 1
		a.n.y++
// Guards: `for (PLACE)` with and without `as`: DreamMaker drops the loop unless the place is a variable or a chain of fields
/datum/w
	var/y
	var/datum/w/n
	var/list/l
	var/static/s
	var/static/mob/sm
	var/static/datum/w/sd
/datum/w/proc/g()
	return src
/proc/f()
	return new /datum/w
var/gp
/proc/x00(datum/w/a, list/l, b)
	for (l[1])
		world << 1
	return 7
/proc/x01(datum/w/a, list/l, b)
	for (a.l[1])
		world << 1
	return 7
/proc/x02(datum/w/a, list/l, b)
	for ((l[1]))
		world << 1
	return 7
/proc/x03(datum/w/a, list/l, b)
	for (*b)
		world << 1
	return 7
/proc/x04(datum/w/a, list/l, b)
	for (*a.y)
		world << 1
	return 7
/proc/x05(datum/w/a, list/l, b)
	for (a::s)
		world << 1
	return 7
/proc/x06(datum/w/a, list/l, b)
	for (a::sm)
		world << 1
	return 7
/proc/x07(datum/w/a, list/l, b)
	for (/datum/w::s)
		world << 1
	return 7
/proc/x08(datum/w/a, list/l, b)
	for (a::sd.y)
		world << 1
	return 7
/proc/x09(datum/w/a, list/l, b)
	for (a.y)
		world << 1
	return 7
/proc/x10(datum/w/a, list/l, b)
	for ((a.y))
		world << 1
	return 7
/proc/x11(datum/w/a, list/l, b)
	for (global.gp)
		world << 1
	return 7
/proc/x12(datum/w/a, list/l, b)
	for (::gp)
		world << 1
	return 7
/proc/x13(datum/w/a, list/l, b)
	for (a:y)
		world << 1
	return 7
/proc/x14(datum/w/a, list/l, b)
	for (a.n.y)
		world << 1
	return 7
/proc/x15(datum/w/a, list/l, b)
	for (a.n:y)
		world << 1
	return 7
/proc/x16(datum/w/a, list/l, b)
	for (f().y)
		world << 1
	return 7
/proc/x17(datum/w/a, list/l, b)
	for (a.g().y)
		world << 1
	return 7
/proc/x19(datum/w/a, list/l, b)
	for (a?.y)
		world << 1
	return 7
/proc/x20(datum/w/a, list/l, b)
	for (b)
		world << 1
	return 7
/proc/x21(datum/w/a, list/l, b)
	for ((b))
		world << 1
	return 7
/proc/x22(datum/w/a, list/l, b)
	for (f())
		world << 1
	return 7
/proc/x23(datum/w/a, list/l, b)
	for (a.g())
		world << 1
	return 7
/proc/x24(datum/w/a, list/l, b)
	for (l[1] as anything)
		world << 1
	return 7
/proc/x25(datum/w/a, list/l, b)
	for (l[1] as mob)
		world << 1
	return 7
/proc/x26(datum/w/a, list/l, b)
	for (a::s as anything)
		world << 1
	return 7
/proc/x27(datum/w/a, list/l, b)
	for (*b as mob)
		world << 1
	return 7
/proc/x28(datum/w/a, list/l, b)
	for (a.y as mob)
		world << 1
	return 7
/proc/x29(datum/w/a, list/l, b)
	for (src)
		world << 1
	return 7
/proc/x31(datum/w/a, list/l, b)
	for (usr.name)
		world << 1
	return 7
/proc/x32(datum/w/a, list/l, b)
	for (a::sd)
		world << 1
	return 7
/proc/x33(datum/w/a, list/l, b)
	for (world.name)
		world << 1
	return 7
/proc/x34(datum/w/a, list/l, b)
	for (gp)
		world << 1
	return 7
// Guards: `for (PLACE)` and `for (PLACE in L)` in datum procs, globals, and dereferenced places
/datum/w
	var/y
	var/p
	var/datum/w/n
	var/mob/m
	var/list/l
	var/static/s
	var/static/datum/w/sd
	var/static/mob/sm
	proc/g()
		return src
	proc/k1()
		for (.)
			world << 1
	proc/k3()
		for (n)
			world << 1
	proc/k4()
		for (src.n.m)
			world << 1
	proc/k5()
		for (sm)
			world << 1
	proc/k6()
		for (::gm)
			world << 1
	proc/k7()
		for (::gm in world)
			world << 1
	proc/k8(list/q)
		for (s in q)
			world << s
		for (sd.y in q)
			world << sd.y
	proc/k9(list/q)
		for (n.l[1] in q)
			world << n.y
/proc/f()
	return new /datum/w
var/gp
var/mob/gm
var/datum/w/gw
var/list/gl
/proc/z03(datum/w/a, list/l, b)
	for (world.name)
		world << 1
/proc/z04(datum/w/a, list/l, b)
	for (usr.loc)
		world << 1
/proc/z05(datum/w/a, list/l, b)
	for (a.n:m)
		world << 1
/proc/z06(datum/w/a, list/l, b)
	for ((a.n).m)
		world << 1
/proc/z07(datum/w/a, list/l, b)
	for (((a.m)))
		world << 1
/proc/z08(datum/w/a, list/l, b)
	for (a.g().m)
		world << 1
/proc/z09(datum/w/a, list/l, b)
	for (*a.p in l)
		world << *a.p
/proc/z10(datum/w/a, list/l, b)
	for (*b in l)
		world << 1
	for (*b as anything)
		world << 1
/proc/z11(datum/w/a, list/l, b)
	for (a::s in l)
		world << a::s
/proc/z12(datum/w/a, list/l, b)
	for (a::sd.n.y in l)
		world << a::sd.n.y
/proc/z13(datum/w/a, list/l, b)
	for (a.n.l[1] in l)
		world << a.n.l[1]
		world << a.n.y
/proc/z14(datum/w/a, list/l, b)
	for (a.n.l[b] in l)
		a.n.y = 1
/proc/z15(datum/w/a, list/l, b)
	for (a.l[1][2] in l)
		world << a.l
/proc/z16(datum/w/a, list/l, b)
	for (a.n.m in world)
		a.n.m.name = "x"
/proc/z17(datum/w/a, list/l, b)
	for (a.n.m in world)
		for (a.n.y in l)
			world << a.n.m
		world << a.n.y
/proc/z18(datum/w/a, list/l, b)
	for (global.gw.m in world)
		world << gw.m
/proc/z19(datum/w/a, list/l, b)
	for (global.gw in world)
		world << gw.y
/proc/z20(datum/w/a, list/l, b)
	var/mob/gm
	for (global.gm in world)
		world << gm
	for (::gm in world)
		world << gm
/proc/z21(datum/w/a, list/l, b, mob/gp)
	for (global.gp in world)
		world << 1
	for (::gp)
		world << 1
/proc/z22(datum/w/a, list/l, b)
	for (global.gl[1] in world)
		world << 1
	for (::gl[1] in world)
		world << 1
/proc/z23(datum/w/a, list/l, b)
	for (a.n.y in l)
		continue
	for (a.n.y in l)
		break
	return a.n.y
/proc/z24(datum/w/a, list/l, b)
	while (b)
		for (a.n.y in l)
			b = a.n.y
		b = a.n.y
/proc/z25(datum/w/a, list/l, b)
	for (a.n.y in l)
		if (b)
			world << a.n.y
		else
			world << a.n.l
/proc/z26(datum/w/a, list/l, b)
	for (a.n.y in a.n.l)
		world << a.n.y
/proc/z27(datum/w/a, list/l, b)
	for (a.n.m as mob|obj in a.n.l)
		world << a.n.y
/proc/z28(datum/w/a, list/l, b)
	for (a.n.m as mob|obj)
		world << a.n.y
/proc/z29(datum/w/a, list/l, b)
	for (a.n.m)
		world << a.n.y
/proc/z30(datum/w/a, list/l, b)
	for (l[1])
		world << 1
	for (l[1] in l)
		world << 1
	world << 2
/proc/z31(datum/w/a, list/l, b)
	if (b)
		for (a::s)
			world << 1
	else
		for (*b)
			world << 1
	return 5
/proc/z32(datum/w/a, list/l, b)
	lab:
		for (l[1])
			continue lab
	return 5
/proc/z33(datum/w/a, list/l, b)
	for (l[1])
		var/q = 1
		world << q
	var/q = 2
	return q
/proc/z34(datum/w/a, list/l, b)
	for (l[1])
		goto done
	done:
	return 5
/proc/z35(datum/w/a, list/l, b)
	if (b) for (l[1]) world << 1
	return 5
/proc/z36(datum/w/a, list/l, b)
	for (var/x in l)
		for (l[1])
			world << x
		world << x
/proc/z37(datum/w/a, list/l, b)
	for (l[1])
		return 1
// Guards: the cache after storing to a dereferenced field and reading it again in the loop
/datum/w
	var/y
	var/p
	var/datum/w/n
	var/mob/m
	var/list/l
	var/static/s
	var/static/sp
	var/static/datum/w/sd
/proc/d01(datum/w/a, list/l, b)
	for (*a.p in l)
		world << *a.p
/proc/d02(datum/w/a, list/l, b)
	for (*a.p in l)
		world << a.y
/proc/d03(datum/w/a, list/l, b)
	for (*a.n.p in l)
		world << a.n.y
/proc/d04(datum/w/a, list/l, b)
	for (*a.n.p in l)
		world << *a.n.p
/proc/d05(datum/w/a, list/l, b)
	for (*a.p in l)
		a.y = 1
/proc/d06(datum/w/a, list/l, b)
	for (*a.p in l)
		b = 1
		world << a.y
/proc/d11(datum/w/a, list/l, b)
	for (a::sd.y in l)
		world << a::sd.y
/proc/d12(datum/w/a, list/l, b)
	for (a::sd.n.y in l)
		world << a::sd.n.l
/proc/d13(datum/w/a, list/l, b)
	for (a.n::sd.y in l)
		world << a.n.y
/proc/d14(datum/w/a, list/l, b)
	for (a.n::s in l)
		world << a.n.y
/proc/d15(datum/w/a, list/l, b)
	for (*b in l)
		world << *b
/proc/d16(datum/w/a, list/l, b)
	for (*a.p as anything in l)
		world << *a.p
/proc/d17(datum/w/a, list/l, b)
	for (*a.n.p in l)
		world << a.n.p
/proc/d18(datum/w/a, list/l, b)
	for (*a.p in l)
		world << a.p
/proc/d19(datum/w/a, list/l, b)
	*a.p = 1
	world << *a.p
/proc/d20(datum/w/a, list/l, b)
	for (*a.p in l)
		*a.p = 2
/proc/d21(datum/w/a, list/l, b)
	for (*a.p in l)
		if (*a.p)
			break
/proc/d22(datum/w/a, list/l, b)
	a.n.y = 1
	world << a.n.y
/proc/d23(datum/w/a, list/l, b)
	for (*a.p as mob in l)
		world << *a.p
// Guards: dereferenced `::` statics as loop variables
// Builds: 516.1673-
/datum/w
	var/static/sp
/proc/t03(datum/w/a, list/l, b)
	for (*a::sp in l)
		world << 1

// Guards: the iterator filter and `istype()` check of `for` loops over built-in variables (`contents`, `group`, `usr`, `args`, `src`, and others whose declared type differs from DreamMaker's), and over variables and fields that share a name with one
/datum/d
	var/args
	var/usr
	var/src
/obj/sub
/mob/proc/m01(list/l)
	for (contents in l)
		world << 1
/mob/proc/m02(list/l)
	for (src.contents in l)
		world << 1
/mob/proc/m03(list/l)
	for (group in l)
		world << 1
/mob/proc/m04(list/l)
	for (contents)
		world << 1
/mob/proc/m05(list/l)
	for (src)
		world << 1
/mob/proc/m06(list/l)
	for (group)
		world << 1
/mob/proc/m07(list/l)
	for (loc in l)
		world << 1
/mob/proc/m08(list/l)
	for (client in l)
		world << 1
/mob/proc/m09(list/l)
	for (vis_contents in l)
		world << 1
/datum/d/proc/o01(list/l)
	for (src)
		world << 1
/datum/d/proc/o02(list/l)
	for (src in l)
		world << 1
/obj/proc/o03(list/l)
	for (contents in l)
		world << 1
/obj/proc/o04(list/l)
	for (src)
		world << 1
/turf/proc/o05(list/l)
	for (contents in l)
		world << 1
/area/proc/o06(list/l)
	for (contents in l)
		world << 1
/client/proc/o07(list/l)
	for (mob in l)
		world << 1
/atom/proc/o08(list/l)
	for (src)
		world << 1
/proc/t01(mob/a, list/l)
	for (a.contents in l)
		world << 1
/proc/t02(mob/a, list/l)
	for (usr.contents in l)
		world << 1
/proc/t03(mob/a, list/l)
	for (a.loc.contents in l)
		world << 1
/proc/t04(mob/a, list/l)
	for (a.group in l)
		world << 1
/proc/t05(mob/a, list/l)
	for (usr)
		world << 1
/proc/t06(mob/a, list/l)
	for (args)
		world << 1
/proc/t07(mob/a, list/l)
	for (usr in l)
		world << 1
/proc/t08(mob/a, list/l)
	for (args in l)
		world << 1
/proc/t09(mob/a, list/l)
	for (src)
		world << 1
/proc/t10(mob/a, list/l)
	for (a.contents)
		world << 1
/proc/t11(obj/a, list/l)
	for (a.contents in l)
		world << 1
/proc/t12(atom/a, list/l)
	for (a.appearance in l)
		world << 1
/proc/t13(atom/a, list/l)
	for (a.appearance)
		world << 1
/proc/t14(atom/a, list/l)
	for (a.icon in l)
		world << 1
/proc/t15(atom/a, list/l)
	for (a.icon)
		world << 1
/proc/t16(atom/a, list/l)
	for (a.transform in l)
		world << 1
/proc/t17(atom/a, list/l)
	for (a.transform)
		world << 1
/proc/t18(atom/movable/a, list/l)
	for (a.particles in l)
		world << 1
/proc/t19(atom/movable/a, list/l)
	for (a.particles)
		world << 1
/proc/t20(world/a, list/l)
	for (a.mob in l)
		world << 1
/proc/t21(world/a, list/l)
	for (a.mob)
		world << 1
/proc/t22(world/a, list/l)
	for (a.params in l)
		world << 1
/proc/t23(world/a, list/l)
	for (a.params)
		world << 1
/proc/t24(image/a, list/l)
	for (a.appearance in l)
		world << 1
/proc/t25(image/a, list/l)
	for (a.appearance)
		world << 1
/proc/t26(image/a, list/l)
	for (a.icon in l)
		world << 1
/proc/t27(image/a, list/l)
	for (a.transform)
		world << 1
/proc/t28(image/a, list/l)
	for (a.verbs in l)
		world << 1
/proc/t29(image/a, list/l)
	for (a.verbs)
		world << 1
/proc/x01(x, list/l)
	for (x:args in l)
		world << 1
/proc/x02(datum/d/a, list/l)
	for (a.args in l)
		world << 1
/proc/x03(x, list/l)
	for (x:args)
		world << 1
/proc/x04(list/l)
	for (l[1]:args in l)
		world << 1
/proc/x05(x, list/l)
	for (x:usr in l)
		world << 1
/datum/d/proc/x06(x, list/l)
	for (x:src in l)
		world << 1
/mob/proc/x07(list/l)
	var/static/list/obj/contents
	for (contents in l)
		world << 1
/mob/proc/x08(list/l)
	var/static/obj/icon
	for (icon in l)
		world << 1
/mob/proc/x09(list/l)
	var/static/datum/d/transform
	for (transform)
		world << 1
/mob/proc/x10(list/l)
	var/static/group
	for (group in l)
		world << 1
/mob/proc/x11(list/l)
	var/static/usr
	for (usr in l)
		world << 1
/mob/proc/x12(list/l)
	var/static/args
	for (args in l)
		world << 1
/mob/proc/x13(list/l)
	var/static/args
	for (args)
		world << 1
/mob/proc/x14(list/l)
	var/static/obj/usr
	for (usr in l)
		world << 1
/mob/proc/x15(list/l)
	var/static/src
	for (src in l)
		world << 1
// Guards: the filter and check of `for` loops over built-in variables of types added in BYOND 516
// Builds: 516.1659-
/proc/t01(callee/a, list/l)
	for (a.args in l)
		world << 1
/proc/t02(callee/a, list/l)
	for (a.args)
		world << 1
/proc/t03(callee/a, list/l)
	for (a.usr in l)
		world << 1
/proc/t04(pixloc/a, list/l)
	for (a.loc in l)
		world << 1
/proc/t05(sound/a, list/l)
	for (a.atom in l)
		world << 1

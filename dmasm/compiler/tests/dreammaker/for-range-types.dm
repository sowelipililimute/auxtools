// Guards: range loops whose variable has a declared type that needs an `istype()` check, which DreamMaker tests after storing each counter
/datum/d
	var/y
	var/datum/d/n
	var/list/l
	var/obj/o
	var/mob/m
	var/static/datum/d/sd
	proc/g()
		return src
var/datum/d/gd
/proc/t01(datum/d/a)
	for (a.n = 1 to 3)
		world << 1
	world << a.y
/proc/t02(datum/d/a)
	for (a.n in 1 to 3)
		world << a.n.y
/proc/t03(datum/d/a)
	for (a.l = 1 to 3)
		world << 1
/proc/t04(datum/d/a)
	for (gd = 1 to 3)
		world << 1
/proc/t05(datum/d/a)
	for (global.gd in 1 to 3)
		world << 1
/proc/t06(datum/d/a)
	for (a::sd = 1 to 3)
		world << 1
/proc/t07(datum/d/a, list/l)
	for (l = 1 to 3)
		world << 1
/proc/t08(datum/d/a)
	for (a.o in 1 to 3)
		world << 1
/proc/t09(datum/d/a)
	for (a.m in 1 to 3)
		world << 1
/proc/t10(datum/d/a)
	for (a.n.n = 1 to 3)
		world << a.n.y
/proc/t11(datum/d/a)
	for (a.n as num in 1 to 3)
		world << 1
/proc/t12()
	for (var/datum/d/q as num in 1 to 3)
		world << 1
/proc/t13(datum/d/a)
	for (a.n as anything in 1 to 3)
		world << 1
/proc/t14(datum/d/a)
	for (a.o as mob in 1 to 3)
		world << 1
/proc/t15()
	var/obj/q
	for (q in 1 to 3)
		world << 1
/proc/t16()
	var/mob/q
	for (q = 1 to 3)
		world << 1
/proc/t17()
	for (var/obj/q = 1 to 3)
		world << q
/proc/t18()
	for (var/datum/d/q in 1 to 3 step 2)
		world << q
/proc/t19(mob/M)
	for (M.loc = 1 to 3)
		world << 1
/proc/t20(mob/M)
	for (M.client = 1 to 3)
		world << 1
/proc/t21(mob/M)
	for (M.contents = 1 to 3)
		world << 1
/proc/t22(mob/M)
	for (M.transform = 1 to 3)
		world << 1
/proc/t23(mob/M)
	for (M.appearance in 1 to 3)
		world << 1
/proc/t24(mob/M)
	for (M.group in 1 to 3)
		world << 1
/proc/t25()
	for (world.params in 1 to 3)
		world << 1
/proc/t26(mob/M)
	for (M.verbs in 1 to 3)
		world << 1
/proc/t27(mob/M)
	for (M.icon in 1 to 3)
		world << 1
/proc/t28()
	for (usr = 1 to 3)
		world << 1
/proc/t29(datum/d/a)
	for (a.n = 1 to 3)
		for (a.n.n = 1 to 3)
			world << a.n.y
/datum/d/proc/t32()
	for (n = 1 to 3)
		world << y
/datum/d/proc/t33()
	for (src.n = 1 to 3)
		world << y
/datum/d/proc/t34()
	for (src = 1 to 3)
		world << y
/datum/d/proc/t35()
	for (o in 1 to 3)
		world << y
/proc/t39(a)
	for (a:o = 1 to 3)
		world << 1
/proc/t40(a)
	for (a:loc = 1 to 3)
		world << 1
/proc/t41(a)
	for (a:contents = 1 to 3)
		world << 1
/proc/t42(a)
	for (a:dir in 1 to 3)
		world << 1
/proc/t46(datum/d/a)
	for (a:loc = 1 to 3)
		world << 1
/proc/t47(datum/d/a)
	for (a:dir in 1 to 3)
		world << 1
// Guards: key-value loops whose key is a field reached through a proc call or parentheses, or a `:` field of an untyped value or of a type without that field
// Builds: 516.1648-
/datum/d
	var/datum/d/n
	var/obj/o
	proc/g()
		return src
/proc/t01(datum/d/a, list/l)
	var/b
	for (a.n.g().n.o, b in l)
		world << 1
/proc/t02(a, list/l)
	var/b
	for (a:o, b in l)
		world << 1
/proc/t03(a, list/l)
	var/b
	for (a:loc, b in l)
		world << 1
/proc/t04(datum/d/a, list/l)
	var/b
	for ((a).o, b in l)
		world << 1
/proc/t05(datum/d/a, list/l)
	var/b
	for (a:loc, b in l)
		world << 1

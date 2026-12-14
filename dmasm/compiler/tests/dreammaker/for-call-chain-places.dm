// Guards: `for ... in` loops whose variable is a field reached through a proc call, a list element, parentheses, or a `::` static, which DreamMaker treats as untyped (no filter, no `istype()` check, and the call is not made again)
/datum/d
	var/datum/d/n
	var/obj/o
	var/list/datum/d/ld
	var/static/datum/d/sd
	proc/g()
		return src
	proc/h()
		return src
	proc/t01(list/l)
		for (g().n.o in l)
			world << 1
	proc/t02(list/l)
		for (n.g().n.o in l)
			world << 1
/proc/f(a)
	return a
/proc/t03(datum/d/a, list/l)
	for (a.g().n.o in l)
		world << 1
/proc/t04(datum/d/a, list/l)
	for (a.n.g().n.o in l)
		world << 1
/proc/t05(datum/d/a, list/l)
	for (a.g().h().n.o in l)
		world << 1
/proc/t06(datum/d/a, list/l)
	for (a.g().n.ld in l)
		world << 1
/proc/t07(datum/d/a, list/l)
	for (f(a).n.o in l)
		world << 1
/proc/t08(datum/d/a, list/l)
	for (a.g().o in l)
		world << 1
/proc/t09(datum/d/a)
	for (a.g().n.o)
		world << 1
/proc/t10(datum/d/a)
	for (a.g().n.o as anything)
		world << 1
/proc/t11(datum/d/a, list/l)
	for ((a).o in l)
		world << 1
/proc/t12(datum/d/a, list/l)
	for ((a.n).o in l)
		world << 1
/proc/t13(datum/d/a, list/l)
	for (a::sd.o in l)
		world << 1
/proc/t14(datum/d/a, list/l)
	for (a.ld[1].n.o in l)
		world << 1

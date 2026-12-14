// Guards: `for ... in` loops assigning each item through safe access (`?.`, `?:`, `?[`), which skip the store when a receiver is null
/datum/w
	var/y
	var/datum/w/n
	var/list/l
	var/obj/o
	var/static/s
	var/static/datum/w/sd
	proc/f()
		return src
/proc/f()
	return new /datum/w
/proc/t01(datum/w/a, list/l)
	for (a?.y in l)
		world << 1
/proc/t02(datum/w/a, list/l)
	for (a?.n.y in l)
		world << 1
/proc/t03(datum/w/a, list/l)
	for (a.n?.y in l)
		world << 1
/proc/t04(datum/w/a, list/l)
	for (l?[1] in l)
		world << 1
/proc/t05(datum/w/a, list/l)
	for (a?.y in l)
		world << a.y
	world << a.y
/proc/t06(datum/w/a, list/l)
	for (a?:y in l)
		world << 1
/proc/t07(datum/w/a, list/l)
	for (a?.n as obj in l)
		world << 1
/proc/t08(datum/w/a, list/l)
	for (a?.n in l)
		world << 1
/proc/t09(datum/w/a, list/l)
	for (a.l?[1] in l)
		world << 1
/proc/t10(datum/w/a, list/l)
	for (a?.l[1] in l)
		world << 1
/proc/t11(datum/w/a, list/l)
	for (f()?.y in l)
		world << 1
/proc/t12(datum/w/a, list/l)
	for (a?.y)
		world << 1
/proc/t13(datum/w/a, list/l)
	for (a?.y as anything)
		world << 1
/proc/t14(datum/w/a, list/l)
	for (a?.n::s in l)
		world << 1
/proc/t15(datum/w/a, list/l)
	for (a?.y in l)
		world << 1
		for (a?.y in l)
			world << 2
/proc/t16(datum/w/a, list/l)
	for (a?.n?.y in l)
		world << 1
/proc/t17(datum/w/a, list/l)
	for (a?.n.l?[1] in l)
		world << 1
/proc/t18(datum/w/a, list/l)
	for (a?.n?.l?[1] in l)
		world << 1
/proc/t19(datum/w/a, list/l)
	for (a?.l[1].y in l)
		world << 1
/proc/t20(datum/w/a, list/l)
	for (*a?.y in l)
		world << 1
/proc/t21(datum/w/a, list/l)
	for (a?.f().y in l)
		world << 1
/proc/t22(datum/w/a, list/l)
	for (a?.n.f().y in l)
		world << 1
/proc/t23(datum/w/a, list/l)
	for (a?.o in l)
		world << 1
/proc/t24(datum/w/a, list/l)
	for (a::sd?.y in l)
		world << 1
/proc/t25(datum/w/a, list/l)
	for ((a?.y) in l)
		world << 1
/datum/w/proc/t26(list/l)
	for (src?.y in l)
		world << y

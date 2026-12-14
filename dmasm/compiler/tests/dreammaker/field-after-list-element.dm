// Guards: `.` on an untyped field after a list element or untyped call resolves fields and statics like DreamMaker
/datum/w
	var/datum/w/n
	var/list/l
	var/p
	var/static/sw = 1
	proc/g()
		return src
/datum/other
	var/v
	var/static/so = 2

/proc/p01(datum/w/a)
	world << a.l[1].n.p.p

/proc/p02(list/l)
	world << l[1].n.p.p

/proc/p03(list/l)
	world << l[1].p.p

/proc/p04(list/l)
	world << l[1].n.p.so

/proc/p05(list/l)
	world << l[1].p.so

/proc/p06(datum/w/a)
	world << a.l?[1].n.p.p

/proc/p07(list/l)
	world << l[1]?.n.p.p

/proc/p08(datum/w/a)
	world << a.g().n.p.p

/proc/p09(datum/w/a)
	world << a.g().n.p.so

/proc/p10(datum/w/a)
	a?.l[1].n.p.p = 1

/proc/p11(datum/w/a, list/l)
	for (a.n.l[1].n.p.p in l)
		world << 1

/proc/p12(datum/w/a, datum/w/b)
	world << (a || b).p.so

/proc/p13(datum/w/a, datum/w/b)
	world << (a || b).n.p.so

/proc/p14()
	world << new /datum/w().n.p.so

/proc/p15()
	world << (.).so

// Guards: dereferenced `for ... in` place with `.` on an untyped field after a list element
// Builds: 516.1673-
/datum/w
	var/datum/w/n
	var/list/l
	var/p

/proc/p16(datum/w/a, list/l)
	for (*a.n.l[1].n.p.p in l)
		world << 1

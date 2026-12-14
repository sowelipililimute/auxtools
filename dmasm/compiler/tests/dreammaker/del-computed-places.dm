// Guards: `del` on fields reached through calls or list elements and through pointers, with and without `?.`
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	del a.g().d
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	del a.o.g().d
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	del a.g().o.d
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	del a.g():d
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	del a.l[1].d
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	del l[1].d
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	del a.l[f()].d
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	del a::s.g().d
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	del a::s.l[1].d
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	del a.o.d
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	del *a.v
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	del *p
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	del *a.o.v
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	del *a?.v
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	del *a?.o?.v
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	del *a?.o.v
// Guards: `del` through a pointer on a `::` static, a safe list element, or a call result's field before 516.1668
// Builds: -516.1667
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	del *a::sv
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	del *a?.l[1]
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	del *a.g().d
// Guards: `del` through a pointer on a `::` static, a safe list element, or a call result's field from 516.1673
// Builds: 516.1673-
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	del *a::sv
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	del *a?.l[1]
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	del *a.g().d

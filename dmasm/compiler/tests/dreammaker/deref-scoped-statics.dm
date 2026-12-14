// Guards: `*` reading `::` statics, non-static `::` variables, and fields reached through a call, list element, or `::` static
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
	return *a::sv
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o::sv
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	return */datum/w::sv
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	return *mk()::sv
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	return *a.g().v
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return *mk().v
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return *a::s.v
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o::s.v
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	return *a.l[1].v
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return -*a.g().v
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	return *a::v
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o::v
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	return *mk()::v
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::v
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	return */datum/w::v
// Guards: `*` assigning `::` statics, non-static `::` variables, and fields of call results before 516.1668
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
	*a::sv = 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a.g().v = 3
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*mk().v = 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	*a::v = 1
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*a.o::v = 1
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v = 1
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::v = 2
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().g()?.o::v = 1
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	*/datum/w::v = 1
// Guards: `*` updating `::` statics, non-static `::` variables, and fields of call results with `+=` and `++` from 516.1668
// Builds: 516.1668-
// Known -516.1672: /proc/t09  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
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
	*a::sv += 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	(*a::sv)++
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a.g().v += 3
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	(*a.g().v)++
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*a::v += 1
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	(*a::v)++
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v += 1
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.o::v)++
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v ||= 1
// Guards: `*` assigning `::` statics, non-static `::` variables, and fields reached through a call, list element, or `::` static from 516.1673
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
	*a::sv = 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a.g().v = 3
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*mk().v = 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	*a::s.v = 1
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*a.l[1].v = 3
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	*a::s.o.v = 1
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	*a::v = 1
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	*a.o::v = 1
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v = 1
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::v = 2
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().g()?.o::v = 1
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	*/datum/w::v = 1

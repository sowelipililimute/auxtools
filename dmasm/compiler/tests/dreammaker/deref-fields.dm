// Guards: `*` on fields: reads, writes, and cache reuse or chain reloads after a dereferenced read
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
	return *a.v
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o.v
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a.v = 2
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	*a.o.v = 2
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.v + *a.o.v
	return r
/datum/w/proc/m06()
	return *src.v
/datum/w/proc/m07()
	return *v
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.v
	*a.v = 2
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.o.v
	*a.o.v = 2
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.o.v
	a.o.v = 2
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	var/r = a.o.v
	*a.o.v = 2
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.o.o.v
	*a.v = 2
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.o.o.v
	*a.o.v = 2
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	if(*a.v)
		*a.v = 2
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	var/r = *a.v
	if(r)
		*a.v = 2
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	*p ||= b.x
/proc/t17(datum/w/a, datum/w/b, list/l, p, i)
	*p ||= a.g()
/proc/t18(datum/w/a, datum/w/b, list/l, p, i)
	*gp ||= a.x
// Guards: `*a.v` updated in place (`+=`, `-=`, `++`, `||=`, and `&&=` in statement and value forms)
// Known -516.1667: /proc/t01  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t02  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t03  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t04  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t05  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t06  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t07  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
// Known -516.1667: /proc/t08  before 516.1668, DreamMaker omits loading `a` into the cache for in-place updates of `*a.v`, whereas dmasm loads `a` first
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
	*a.v += 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	(*a.v)++
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	return ++*a.v
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	*a.o.o.v -= 1
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*a.v ||= 1
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	*a.v &&= 1
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a.v ||= 1)
	return r
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a.v += 2)
	return r
// Guards: Saving the cache around cache-reading right-hand sides in `||=` and `&&=` on dereferenced fields
// Builds: 516.1668-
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
	*a.v ||= b.x
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a.o.v ||= b.o.x
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a.v ||= b.g()
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	*a.v &&= b.o.x
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	var/q = (*a.o.v ||= b.o.x)
	return q
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return (*a.v &&= b.g())
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	*a.o.v ||= a.o.x
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	*a.o.v ||= *b.o.v
/datum/w/proc/m09()
	*v ||= x
/datum/w/proc/m10()
	*o.v ||= x

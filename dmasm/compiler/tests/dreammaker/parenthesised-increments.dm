// Guards: prefix and postfix `++` and `--` on parenthesized places whose value is used (variables, fields, list elements, globals, `::` statics, and `?.` chains)
/datum/w
	var/static/n = 0
	var/x = 0
	var/datum/w/o
var/gx
/proc/mk() as /datum/w
	return new /datum/w
/proc/p01(datum/w/a)
	return (a.x)++
/proc/p02(v)
	return (v)++
/proc/p03()
	return (gx)--
/proc/p04(datum/w/a)
	return (a::n)++
/proc/p05(datum/w/a)
	return ++(a.x)
/proc/p06()
	return (mk()::n)++
/proc/p07(datum/w/a)
	return --(mk()::n)
/proc/p08(datum/w/a)
	return ((a.x))++
/proc/p09(datum/w/a)
	return (a?.x)++
/proc/p10(list/l)
	return (l[1])++
/proc/p11(datum/w/a)
	var/v = (a.o.x)++
	return v
/proc/p12(v)
	return (v)++ + (v)--
/proc/p13(datum/w/a)
	return (a.n)++
/proc/p14(p)
	return (*p)++
/proc/p15(p)
	return ++(*p)
/proc/p16(v, p)
	v = (*p)++
	return v
/proc/p17(p)
	return ((*p))--
/proc/p18(p)
	return (*(p))++

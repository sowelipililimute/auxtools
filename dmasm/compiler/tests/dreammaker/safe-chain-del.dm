// Guards: `del` on places reached through `?.`, `?:`, and `?[]` (fields, list elements, `::` statics, calls, and nested safe accesses) and forms that write nothing (a trailing call or `type`)
/datum/w
	var/static/n = 0
	var/static/datum/w/s
	var/const/c = 3
	var/static/list/sl
	var/datum/w/o
	var/datum/w/d
	var/x = 0
	var/list/l
/datum/w/proc/g() as /datum/w
	return src
/proc/q01(datum/w/a)
	del a?.d
/proc/q02(datum/w/a)
	del a.o?.d
/proc/q03(datum/w/a)
	del a?.o.d
/proc/q04(datum/w/a)
	del a?.o::s
/proc/q05(datum/w/a)
	del a::s?.d
/proc/q06(datum/w/a)
	del a?.l[1]
/proc/q07(list/l)
	del l?[1]
/proc/q08(datum/w/a)
	del a?.o?.d
/proc/q09(datum/w/a)
	del a?.g().d
/proc/q10(datum/w/a)
	del a?:d
/proc/q11(datum/w/a)
	del a?.o::s.d
/proc/q12(datum/w/a)
	del a?.type
/proc/q13(datum/w/a)
	del (a?.d)
/proc/q14(datum/w/a)
	del a?.o::sl[1]
/proc/q15(datum/w/a)
	del a?.g()
/proc/q16(datum/w/a)
	del a?.o.n
/proc/q17(datum/w/a)
	del a?.l?[1]
/proc/q18(datum/w/a)
	del a?.c
/proc/q19(datum/w/a)
	del a?.o::c
/proc/q20(datum/w/a)
	del a?.o.c
/proc/q21(datum/w/a)
	del a?.o::s.c

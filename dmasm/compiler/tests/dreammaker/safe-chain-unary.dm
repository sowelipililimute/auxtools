// Guards: unary operators applied to safe navigation chains run after the `null` skip, while `++`, `--`, and `*` run inside it
/datum/w
	var/v = 5
	var/datum/w/o
	var/list/l
	var/static/sv = 7
/datum/w/proc/g() as /datum/w
	return src
/proc/t01(datum/w/a)
	return -a?.v
/proc/t02(datum/w/a)
	return !a?.v
/proc/t03(datum/w/a)
	return ~a?.v
/proc/t04(datum/w/a)
	return !!a?.v
/proc/t05(datum/w/a)
	return -!a?.v
/proc/t06(datum/w/a)
	return !a?.g()
/proc/t07(datum/w/a)
	return -a?.o?.v
/proc/t08(list/l)
	return ~l?[1]
/proc/t09(datum/w/a)
	return !a?:v
/proc/t10(datum/w/a)
	return a?.v++
/proc/t11(datum/w/a)
	return ++a?.v
/proc/t12(datum/w/a)
	return !(a?.v)
/proc/t13(datum/w/a)
	return -(a?.v)
/proc/t14(datum/w/a)
	return -*a?.v
/proc/t15(datum/w/a)
	return -a?.g()
/proc/t16(datum/w/a)
	return ~a?.g()
/proc/t17(datum/w/a)
	return !-a?.v
/proc/t18(datum/w/a)
	return !*a?.v
/proc/t19(datum/w/a)
	return -a?.o.v
/proc/t20(datum/w/a)
	return !a?.o?.v
/proc/t21(datum/w/a)
	return ~a?.o?.v
/proc/t22(datum/w/a)
	return -a?.l[1]
/proc/t23(datum/w/a)
	return -a?:v
/proc/t24(datum/w/a)
	return ~a?:v
/proc/t25(datum/w/a)
	return !(a?.g())
/proc/t26(datum/w/a)
	return -(a?.g())
/proc/t27(datum/w/a)
	return -a?.v++
/proc/t28(datum/w/a)
	return !a?.v++
/proc/t29(datum/w/a)
	return ~a?.v--
/proc/t30(datum/w/a)
	return -++a?.v
/proc/t31(datum/w/a)
	return !++a?.v
/proc/t32(datum/w/a)
	return -(a?.v++)
/proc/t33(datum/w/a)
	return !(a?.v++)

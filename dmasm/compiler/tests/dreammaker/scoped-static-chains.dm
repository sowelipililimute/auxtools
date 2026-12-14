// Guards: reads, writes, and calls through a `::` static followed by a field or call
/datum/u
	var/x = 1
	var/datum/u/d
/datum/u/proc/g()
	return 1
/datum/t
	var/static/datum/u/s
/proc/p01(datum/t/a)
	a::s.d.g()
/proc/p02()
	/datum/t::s.g()
/proc/p03(datum/t/a)
	return a::s.x
/proc/p04(datum/t/a)
	return a::s.g()
/proc/p05(datum/t/a)
	var/v = a::s.x
	return v
/proc/p06(datum/t/a)
	a::s.g()
/proc/p07(datum/t/a)
	a::s.x = 1
/proc/p08()
	return /datum/t::s.x
/proc/p09(datum/t/a)
	return a::s
/proc/p10(datum/t/a)
	if (a::s.x)
		return 1
/proc/p11(datum/t/a)
	(a::s.g())
/proc/p12(datum/t/a)
	a::s?.g()
/proc/p13(datum/t/a)
	return a::s.d.x
/proc/p14(datum/t/a)
	a::s.d.x = 2
/proc/p15()
	/datum/t::s.x = 3
/proc/p16(datum/t/a)
	return a::s.g(a::s.x)
/datum/t/proc/m()
	src::s.g()
/datum/t/proc/m2()
	return s.g()
/datum/v
	var/x = 1
	var/list/l
	var/datum/v/d
/datum/v/proc/g()
	return src
/datum/w
	var/static/datum/v/s
	var/static/list/sl
	var/datum/w/o
/proc/swap2()
	return 0
/proc/r01(datum/w/a)
	a::s.x++
/proc/r02(datum/w/a)
	a::s.x += 1
/proc/r03(datum/w/a)
	return a::sl[1]
/proc/r04(datum/w/a)
	a::sl[1] = 2
/proc/r07(datum/w/a)
	return a::s.l[1]
/proc/r08(datum/w/a)
	a::s.l[1] = 3
/proc/r09(datum/w/a)
	a::s.x ||= 1
/proc/r10(datum/w/a)
	return a::s:x
/proc/r11(datum/w/a)
	a::s:g()
/proc/r12(datum/w/a)
	a::s.d?.g()
/proc/r13(datum/w/a)
	return a::s.g().x
/proc/r14(datum/w/a)
	return a::s.g(1, 2)
/proc/r15(datum/w/a)
	return a::s.g(x = 1)
/proc/r16(datum/w/a, list/l)
	return a::s.g(arglist(l))
/proc/r17(datum/w/a)
	return a::s?.x
/proc/r18(datum/w/a)
	return a::s.d.g(swap2())
/proc/r19(datum/w/a)
	return a::s.x + a::s.x
/proc/r20(datum/w/a)
	a::s.x = a::s.g()
/proc/r21(datum/w/a)
	return a.o::s.g()
/proc/r22(datum/w/a)
	return a.o::s.x
/proc/r23(datum/w/a)
	return -a::s.x
/proc/r24(datum/w/a)
	return a::s.g()?.x
/proc/r25(datum/w/a)
	a::s.x--
/proc/r26(datum/w/a)
	return ++a::s.x
/proc/r27(datum/w/a)
	a::s.d.x += 2
/proc/r28(datum/w/a)
	a::s.l += 4
/proc/r29(datum/w/a)
	a::s.x := 5
/proc/r30(datum/w/a)
	return a::s.d
/proc/r31(datum/w/a)
	return istype(a::s.d, /datum/v)
/proc/r32(datum/w/a)
	for (var/v in a::s.l)
		return v
/proc/r33(datum/w/a)
	return a::s.x ? a::s.d : null
/proc/r34(datum/w/a)
	a::s.x &&= 0
/proc/r35(datum/w/a)
	return (a::s).x
/proc/r36(datum/w/a)
	return a::s.g(a::s.g())
/proc/r37(datum/w/a)
	return a?.o::s.g(swap2())
/proc/r38(datum/w/a)
	a?.o::s.g(swap2())
/proc/r39(datum/w/a)
	return a?.o::s.x
/proc/r40(datum/w/a)
	return a.o?.o::s.d.g(swap2())
/datum/t
	var/datum/t/o
/proc/q01(datum/t/a)
	a.s.g()
/proc/q02(datum/t/a)
	return a.s.x
/proc/q03(datum/t/a)
	a.o::s.g()
/proc/q04(datum/t/a)
	return a.o::s.x
/proc/q05(datum/t/a)
	return a::s.d
/datum/t/proc/m3()
	return src.s.x
/datum/t/proc/m4()
	return s.x

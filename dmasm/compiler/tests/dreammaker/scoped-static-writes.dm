// Guards: in-place updates and `=` on `::` statics, `del` of `::` statics and chains through them, and writes through `?.` chains with a `::` static
// Known -516.1672: /proc/s10  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/s14  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/s28  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/s32  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/s44  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/s45  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known: /proc/s47  DreamMaker evaluates the code between `?.` and `::` from what the value left in the cache (a BYOND bug that dmasm warns about), whereas dmasm restores the cache and evaluates it from the object `?.` tested
// Known: /proc/s48  DreamMaker evaluates the code between `?.` and `::` from what the value left in the cache (a BYOND bug that dmasm warns about), whereas dmasm restores the cache and evaluates it from the object `?.` tested
// Known: /proc/s49  DreamMaker evaluates the code between `?.` and `::` from what the value left in the cache (a BYOND bug that dmasm warns about), whereas dmasm restores the cache and evaluates it from the object `?.` tested
/datum/w
	var/static/n = 0
	var/static/list/sl
	var/static/datum/w/s
	var/const/c = 3
	var/datum/w/o
	var/datum/w/d
	var/datum/w/v
	var/x = 0
	var/list/l
/datum/w/proc/g() as /datum/w
	return src
/obj/q
	var/static/m = 0
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
/proc/w01()
	mk()::n++
/proc/w02()
	mk()::n += 1
/proc/w03()
	mk()::n--
/proc/w04()
	++mk()::n
/proc/w05()
	return mk()::n++
/proc/w06()
	mk()::n -= 1
/proc/w07()
	mk()::n |= 1
/proc/w08()
	mk()::n = 5
/proc/w09()
	return mk()::n
/proc/w10(datum/w/a)
	a::n++
/proc/w11()
	/datum/w::n++
/proc/w12()
	/obj/q::m += 2
/proc/w13()
	mk()::n += f()
/proc/w14()
	mk()::n ||= 1
/proc/w15()
	mk()::n &&= 1
/proc/w16()
	mk()::n := 1
/proc/w17(datum/w/a)
	a.o::n++
/proc/w18()
	mk().o::n++
/proc/w19()
	mk()::s::n++
/proc/w20()
	mk()::sl[1]++
/proc/w21()
	mk()::s.x += 1
/proc/w22()
	return mk()::n += 1
/proc/w23()
	var/v = mk()::n++
	return v
/proc/w24()
	return ++mk()::n
/proc/w25(datum/w/a)
	return a::n ? a::n++ : 0
/proc/w26()
	return &mk()::n
/proc/w27()
	return -mk()::n
/proc/w28(list/l)
	for (mk()::n = 1; mk()::n < 3; mk()::n++)
		return
/proc/w29()
	(mk()::n) += 1
/proc/w30()
	mk()::n++
	return mk().x
/proc/w31(datum/w/a)
	a::n ||= f()
/proc/w32(datum/w/b)
	mk()::n &&= b.x
/proc/w33(datum/w/a, datum/w/b)
	return (a::n ||= b.x)
/proc/w34(datum/w/a)
	a::n &&= a.o.x
/proc/d01(datum/w/a)
	del a::s
/proc/d02(datum/w/a)
	del a::s.d
/proc/d03()
	del mk()::s
/proc/d04()
	del mk()::s.d
/proc/d05()
	del /datum/w::s
/proc/d06(datum/w/a)
	del a.o::s
/proc/d07(datum/w/a)
	del a::s.d.o
/proc/d08(datum/w/a)
	del a::s::s
/proc/d09(datum/w/a)
	del a::sl[1]
/proc/d10(datum/w/a)
	del (a::s)
/proc/d11(datum/w/a)
	del a::s:d
/proc/d12(datum/w/a)
	del a::v.d
/proc/d13(datum/w/a)
	del a::s.type
/datum/w/proc/d14()
	del src::s
/proc/d15(datum/w/a)
	del a::c
/proc/d16(datum/w/a)
	del a.o::c
/proc/s01(datum/w/a)
	a?.o::s.x = 1
/proc/s02(datum/w/a)
	a?.o::s.x++
/proc/s03(datum/w/a)
	a?.o::s.x += 1
/proc/s04(datum/w/a)
	a?.o::n = 1
/proc/s05(datum/w/a)
	a?.o::n++
/proc/s06(datum/w/a)
	a?.o::n += 1
/proc/s07(datum/w/a)
	a?.o::s.d.x = 1
/proc/s08(datum/w/a)
	a?.o::s.l[1] = 1
/proc/s09(datum/w/a)
	a?.o::s?.x = 1
/proc/s10(datum/w/a)
	a?.o::s.x ||= 1
/proc/s11(datum/w/a)
	a?.o::sl[1] = 1
/proc/s12(datum/w/a)
	a?.o::sl[1] += 1
/proc/s13(datum/w/a)
	return a?.o::s.x++
/proc/s14(datum/w/a)
	a?.o::n ||= 1
/proc/s15(datum/w/a)
	return a?.o::n--
/proc/s16(datum/w/a)
	return (a?.o::n = 1)
/proc/s17(datum/w/a)
	return (a?.o::n += 1)
/proc/s18(datum/w/a)
	return (a?.o::s.x = 1)
/proc/s19(datum/w/a)
	a?.o::v.x = 1
/proc/s20(datum/w/a)
	a?.o::s::n++
/proc/s21(datum/w/a)
	a?.o::s::n = 1
/proc/s22(datum/w/a)
	a?.g()::n++
/proc/s23(datum/w/a)
	a?.o?.o::s.x = 1
/proc/s24(datum/w/a)
	a?.o::s?.d.x = 1
/proc/s25(datum/w/a)
	a?.o:o::s.x = 1
/proc/s26(datum/w/a)
	a?.o::s.n = 1
/proc/s27(datum/w/a)
	a?.o.g()::s.x++
/proc/s28(datum/w/a)
	return (a?.o::s.x &&= 1)
/proc/s29(datum/w/a)
	a::sl?[1] = 1
/proc/s30(datum/w/a)
	a::sl?[1]++
/proc/s31(datum/w/a)
	a::sl?[1] += 1
/proc/s32(datum/w/a)
	a::sl?[1] ||= 2
/proc/s33(datum/w/a)
	return (a::sl?[1] = 2)
/proc/s34(datum/w/a)
	a.o::sl?[1] = 1
/proc/s35(datum/w/a)
	a::s::sl?[1] = 1
/proc/s36()
	/datum/w::sl?[1] = 1
/proc/s37()
	mk()::sl?[1] = 1
/proc/s38(datum/w/a)
	a?.o::sl?[1] = 1
/proc/s39(datum/w/a)
	a?.o::sl?[1]++
/proc/s40(datum/w/a, datum/w/b)
	a?.o::s.x = b.x
/proc/s41(datum/w/a, datum/w/b)
	a?.o::n = b.x
/proc/s42(datum/w/a, datum/w/b)
	a?.o::s.x += b.x
/proc/s43(datum/w/a, datum/w/b)
	a?.o::sl[b.x] = b.x
/proc/s44(datum/w/a)
	a?.o::s.x ||= f()
/proc/s45(datum/w/a)
	a?.o::n ||= f()
/proc/s46(datum/w/a, datum/w/b)
	return (a?.o::s.x = b.g())
/proc/s47(datum/w/a, datum/w/b)
	a?.o::n += b.x
/proc/s48(datum/w/a, datum/w/b)
	a?.g()::n -= b.x
/proc/s49(datum/w/a, datum/w/b)
	return (a?.o::n += b.x)
/proc/s50(datum/w/a, datum/w/b)
	a?.o::s::n += b.x

// Guards: `__IMPLIED_TYPE__` in `new`, `istype()`, `locate()`, and typed assignments
/datum/w
	var/datum/w/child
	proc/p_src()
		return istype(src, __IMPLIED_TYPE__)
/datum/other

/proc/p01()
	var/datum/w/a = new __IMPLIED_TYPE__
	return a

/proc/p02()
	var/datum/w/a = new __IMPLIED_TYPE__()
	return a

/proc/p03()
	var/datum/w/a = new __IMPLIED_TYPE__(1, 2)
	return a

/proc/p04(datum/w/a)
	a = new __IMPLIED_TYPE__
	return a

/proc/p05(datum/w/a, c)
	a = c ? new __IMPLIED_TYPE__ : null
	return a

/proc/p06(datum/w/a)
	return istype(a, __IMPLIED_TYPE__)

/proc/p07(datum/w/a)
	var/datum/other/o = istype(a, __IMPLIED_TYPE__)
	return o

/proc/p08(datum/w/a)
	return istype(a.child, __IMPLIED_TYPE__)

/proc/p09()
	return istype(usr, __IMPLIED_TYPE__)

/proc/p10(datum/w/a)
	return istype(a, (__IMPLIED_TYPE__))

/proc/p11(datum/w/a)
	return istype(a, new)

/proc/p12(datum/w/a)
	return istype(a, new __IMPLIED_TYPE__)

/proc/p13(datum/w/a)
	return istype(a, locate())

/proc/p14(datum/w/a)
	a = locate(__IMPLIED_TYPE__)
	return a

/proc/p15(datum/w/a, list/L)
	a = locate(__IMPLIED_TYPE__) in L
	return a

/proc/p16(list/L)
	L[1] = new __IMPLIED_TYPE__
	return L

/proc/p17()
	var/list/L = new __IMPLIED_TYPE__
	return L

/proc/p18()
	var/list/datum/w/L
	return istype(L, __IMPLIED_TYPE__)

/proc/p19()
	var/datum/w/x = __IMPLIED_TYPE__
	return x

// Guards: two-argument `astype()` sets the implicit type for its second argument to the first argument's type
// Builds: 516.1648-
/datum/w
/datum/other

/proc/p01(datum/w/a)
	return astype(a, __IMPLIED_TYPE__)

/proc/p02(datum/w/a)
	var/datum/other/o = astype(a, __IMPLIED_TYPE__)
	return o

/proc/p03(datum/w/a)
	var/datum/other/o = astype(a)
	return o

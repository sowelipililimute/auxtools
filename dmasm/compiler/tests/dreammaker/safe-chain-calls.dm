// Guards: writes (including `:=`) and `del` through `?.` chains whose segment before the last `?.` holds several calls
// Known -516.1672: /proc/c04  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known: /proc/c14  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/c15  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/c16  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
/datum/w
	var/x
	var/d
	var/datum/w/o
	var/list/l
/datum/w/proc/g(q) as /datum/w
	return src
/proc/c01(datum/w/a)
	a?.g().g()?.x = 1
/proc/c02(datum/w/a)
	a?.g().g()?.x++
/proc/c03(datum/w/a)
	a?.g().g()?.x += 1
/proc/c04(datum/w/a)
	a?.g().g()?.x ||= 1
/proc/c05(datum/w/a)
	del a?.g().g()?.d
/proc/c06(datum/w/a)
	return a?.g().g()?.x++
/proc/c07(datum/w/a)
	return a?.g().g()?.x = 2
/proc/c08(datum/w/a)
	a?.g().g().g()?.x = 1
/proc/c09(datum/w/a)
	a?.g(1).g(a.x)?.g().g()?.x--
/proc/c10(datum/w/a)
	a?.g().g()?.l[1] = 1
/proc/c11(datum/w/a)
	a?.g().g()?.o.x = 1
/proc/c12(datum/w/a)
	return *a?.g().g()?.x
/proc/c13(datum/w/a)
	del a?.g().g()?.o.d
/proc/c14(datum/w/a)
	a?.g().g()?.x := 1
/proc/c15(datum/w/a)
	a?.g().g()?.o.x := 1
/proc/c16(datum/w/a)
	return a?.g().g()?.x := 1

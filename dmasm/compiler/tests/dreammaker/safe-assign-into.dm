// Guards: `:=` through `?.`, `?:`, and `?[]` chains (fields, `::` statics, calls, list elements, and several safe accesses) compiles without null tests, and writes its own target where DreamMaker writes to the object before the first `?.`
// Known: /proc/q04  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q05  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q06  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q15  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q17  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q18  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q19  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q20  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q21  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q22  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q23  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q24  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q32  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q33  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/q34  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
/datum/w
	var/static/datum/w/s
	var/static/list/sl
	var/datum/w/o
	var/x = 0
	var/list/l
/datum/w/proc/g(n) as /datum/w
	return o
/proc/q01(datum/w/a)
	a?.x := 1
/proc/q02(datum/w/a)
	a?.o.x := 1
/proc/q03(datum/w/a)
	a.o?.x := 1
/proc/q04(datum/w/a)
	a?.o?.x := 1
/proc/q05(datum/w/a)
	a?.o::s.x := 1
/proc/q06(datum/w/a)
	a?.l[1] := 1
/proc/q07(list/l)
	l?[1] := 1
/proc/q08(datum/w/a)
	a?.g().x := 1
/proc/q09(datum/w/a)
	a?:x := 1
/proc/q10(datum/w/a)
	return (a?.x := 1)
/proc/q11(datum/w/a, b)
	b = (a?.o.x := 1)
	return b
/proc/q12(datum/w/a)
	a?.o::s := 1
/proc/q13(datum/w/a)
	a::s?.x := 1
/proc/q14(datum/w/a)
	a?.o.o.x := 1
/proc/q15(datum/w/a)
	a?.o?.o?.x := 1
/proc/q16(datum/w/a)
	a?.g()?.x := 1
/proc/q17(datum/w/a)
	a?.o?.g().x := 1
/proc/q18(datum/w/a)
	a?.l[1].x := 1
/proc/q19(datum/w/a)
	a?.o::sl[1] := 1
/proc/q20(datum/w/a)
	a?.o?:x := 1
/proc/q21(datum/w/a, b)
	b = (a?.o?.x := 1)
	return b
/proc/q22(datum/w/a)
	a?.g().o?.x := 1
/proc/q23(datum/w/a, list/L)
	a?.l?[L[1]] := L[2]
/proc/q24(datum/w/a, b)
	b = (a?.g(1)?.l[1] := 2)
	return b
/proc/q25(datum/w/a)
	a?.o?.o::s := 1
/proc/q26(datum/w/a)
	a?.g()[1] := 1
/proc/q27(datum/w/a)
	a?.g(a.o.x).x := 1
/proc/q28(datum/w/a)
	a?.g(a?.o?.x)?.x := 1
/proc/q29(datum/w/a)
	a?.g()?.g()?.x := 1
/proc/q30(datum/w/a)
	a?.o.g()?.x := 1
/datum/w/proc/q31()
	src?.x := 1
/proc/q32(datum/w/a)
	a?.g().g().x := 1
/proc/q33(datum/w/a)
	a?.l[1].g().x := 1
/proc/q34(datum/w/a)
	a?.o::s.g().x := 1

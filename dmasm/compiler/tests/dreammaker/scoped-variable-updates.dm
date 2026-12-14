// Guards: `++`, `--`, augmented assignments, `:=`, `||=`, and `&&=` on non-static `::` variables, which DreamMaker compiles as updates to the object's own variable, alone, after `.`, a `::` static, or a type path, and through `?.`
// Known -516.1672: /proc/u12  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known: /proc/u35  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/u36  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
// Known: /proc/u38  DreamMaker restores the cache before `AssignInto` and writes to the object held at the earliest save not restored before a call (a BYOND bug reported as `ByondSafeAssignIntoTarget`), whereas dmasm emits `AssignInto` before `PopCache` and writes the target in the source
/datum/w
	var/v
	var/y = 5
	var/datum/w/o
	var/list/l
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/datum/w/proc/u00()
	src::v++
/proc/u01(datum/w/a)
	a::v++
/proc/u02(datum/w/a)
	a.o::v++
/proc/u03(datum/w/a)
	a?.o::v++
/proc/u04(datum/w/a)
	a::v += 1
/proc/u05(datum/w/a)
	a::v ||= 1
/proc/u06(datum/w/a)
	a::y &&= 2
/proc/u07(datum/w/a)
	a::y--
/proc/u08(datum/w/a)
	return a::v++
/proc/u09(datum/w/a)
	return ++a::y
/proc/u10(datum/w/a)
	a?.o::v += 1
/proc/u11(datum/w/a)
	return a?.o::v++
/proc/u12(datum/w/a)
	a?.o::v ||= 1
/proc/u13(datum/w/a)
	return a::v ||= 1
/proc/u14(datum/w/a)
	return a::v += a::y
/proc/u15(datum/w/a)
	return a.o::y--
/proc/u16(datum/w/a)
	a?.o.o::v++
/proc/u17(datum/w/a)
	a?.o?.o::v--
/proc/u18(datum/w/a)
	a::o.v++
/proc/u19(datum/w/a)
	a::l[1]++
/proc/u20(datum/w/a)
	return a::v + a::y++
/proc/u21(datum/w/a)
	a::v := 1
/proc/u22(datum/w/a)
	a.o::v := 1
/proc/u23(datum/w/a)
	a::s::v++
/proc/u24(datum/w/a)
	a.o::s::v += 1
/proc/u25(datum/w/a)
	return a::s::v--
/proc/u26(datum/w/a)
	a.s::v++
/proc/u27(datum/w/a)
	a?.o::s::v++
/proc/u28(datum/w/a)
	/datum/w::v++
/proc/u29(datum/w/a)
	/datum/w::y += 2
/proc/u30(datum/w/a)
	/datum/w::y ||= 2
/proc/u31(datum/w/a)
	return ++/datum/w::y
/proc/u32(datum/w/a)
	return /datum/w::y++
/proc/u33(datum/w/a)
	a::s::v := 3
/proc/u34(datum/w/a)
	/datum/w::v := 3
/proc/u35(datum/w/a)
	a?.o::v := 1
/proc/u36(datum/w/a)
	a?.o::s::v := 1
/proc/u37(datum/w/a)
	a::o?.g()::y := 1
/proc/u38(datum/w/a)
	return a?.o::v := 1

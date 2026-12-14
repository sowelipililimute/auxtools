// Guards: the iterator filter and `istype()` check of `for` loops over variables whose type path has a `list` segment, which use the type without its `list` segments
/datum/d
/obj/sub
/mob
	var/list/mob/ml
	var/list/turf/tl
	var/list/area/al
	var/list/obj/ol
	var/list/obj/sub/osl
	var/list/datum/d/dl
	var/mob/list/lm
	var/datum/d/list/ld
	var/list/list/ll
	var/list/atom/movable/aml
	var/list/client/cl
	var/list/g1 as mob
/proc/p01(mob/a, list/l)
	for (a.ml in l)
		world << 1
/proc/p02(mob/a, list/l)
	for (a.ml)
		world << 1
/proc/p03(mob/a, list/l)
	for (a.tl in l)
		world << 1
/proc/p04(mob/a, list/l)
	for (a.tl)
		world << 1
/proc/p05(mob/a, list/l)
	for (a.al in l)
		world << 1
/proc/p06(mob/a, list/l)
	for (a.al)
		world << 1
/proc/p07(mob/a, list/l)
	for (a.ol in l)
		world << 1
/proc/p08(mob/a, list/l)
	for (a.ol)
		world << 1
/proc/p09(mob/a, list/l)
	for (a.osl in l)
		world << 1
/proc/p10(mob/a, list/l)
	for (a.osl)
		world << 1
/proc/p11(mob/a, list/l)
	for (a.dl in l)
		world << 1
/proc/p12(mob/a, list/l)
	for (a.dl)
		world << 1
/proc/p13(mob/a, list/l)
	for (a.lm in l)
		world << 1
/proc/p14(mob/a, list/l)
	for (a.lm)
		world << 1
/proc/p15(mob/a, list/l)
	for (a.ld in l)
		world << 1
/proc/p16(mob/a, list/l)
	for (a.ld)
		world << 1
/proc/p17(mob/a, list/l)
	for (a.ll in l)
		world << 1
/proc/p18(mob/a, list/l)
	for (a.ll)
		world << 1
/proc/p19(mob/a, list/l)
	for (a.aml in l)
		world << 1
/proc/p20(mob/a, list/l)
	for (a.aml)
		world << 1
/proc/p21(mob/a, list/l)
	for (a.cl in l)
		world << 1
/proc/p22(mob/a, list/l)
	for (a.cl)
		world << 1
/proc/p23(mob/a, list/l)
	for (a.g1 in l)
		world << 1
/proc/p24(mob/a, list/l)
	for (a.g1)
		world << 1
/proc/p25(list/l)
	var/list/atom/x
	for (x)
		world << 1
/proc/p26(list/l)
	var/list/obj/x
	for (x)
		world << 1
/proc/p27(list/l)
	var/list/obj/sub/x
	for (x)
		world << 1
/proc/p28(list/l)
	var/list/turf/x
	for (x)
		world << 1
/proc/p29(list/l)
	var/list/mob/x
	for (x in l)
		world << 1
/proc/p30(list/l)
	var/list/x as mob
	for (x)
		world << 1
/proc/p31(list/l)
	var/datum/d/list/x
	for (x)
		world << 1
/proc/p32(list/l)
	var/mob/list/x
	for (x in l)
		world << 1
/proc/p33(list/l)
	for (var/list/mob/x in l)
		world << 1
// Guards: `for` loops over variables declared `/world` or as lists of `/world`, which get no filter or check
/mob
	var/world/w
	var/list/world/lw
/proc/p01(mob/a, list/l)
	for (a.w in l)
		world << 1
/proc/p02(mob/a, list/l)
	for (a.w)
		world << 1
/proc/p03(mob/a, list/l)
	for (a.lw in l)
		world << 1
/proc/p04(mob/a, list/l)
	for (a.lw)
		world << 1
/proc/p05(list/l)
	var/world/x
	for (x)
		world << 1
/proc/p06(list/l)
	var/world/x
	for (x in l)
		world << 1
/proc/p07(list/l)
	var/list/world/x
	for (x)
		world << 1
/proc/p08(list/l)
	var/list/world/x
	for (x in l)
		world << 1

// Guards: an untyped `x:name` finds the last declaration in DreamMaker's order: root types defined first come last, engine types such as /obj and /mob by the first definition naming them, the types stddef.dm defines after code's root types, `x:name` on a typed value searches its subtypes by inheritance, and engine built-in vars and procs count only where code and stddef.dm declare none (/mutable_appearance is a stddef.dm type before 515.1643, /sound's atom var is in stddef.dm from 516.1648)
/zb01/var/static/v01 = 1
/za01/var/v01 = 2
/zc01/var/v01 = 3
/proc/t01()
	var/x
	return x:v01
/mob/zm02/var/static/v02 = 1
/obj/zo02/var/v02 = 2
/proc/t02()
	var/x
	return x:v02
/sound/var/static/v03 = 1
/zz03/var/v03 = 2
/proc/t03()
	var/x
	return x:v03
/zz04/var/static/v04 = 1
/image/var/v04 = 2
/proc/t04()
	var/x
	return x:v04
/zr05
	parent_type = /datum
	var/static/v05 = 1
/datum/zp05/var/v05 = 2
/proc/t05()
	var/x
	return x:v05
/zx06
	parent_type = /obj
	var/static/v06 = 1
/obj/zy06/var/v06 = 2
/proc/t06()
	var/x
	return x:v06
/obj/zo07/var/static/v07 = 1
/zq07/var/v07 = 2
/proc/t07()
	var/atom/movable/x
	return x:v07
/turf/zt08/var/static/v08 = 1
/obj/zo08/var/v08 = 2
/proc/t08()
	var/x
	return x:v08
/datum/zd09/var/v09 = 2
/atom/var/static/v09 = 1
/proc/t09()
	var/x
	return x:v09
/datum/zd10/var/static/see_invisible = 1
/proc/t10()
	var/x
	return x:see_invisible
/datum/zd11/var/static/computer_id = 1
/client/var/v11 = 1
/proc/t11()
	var/x
	return x:computer_id
/datum/r12/var/static/v12 = 1
/datum/zd12/proc/Move() as /datum/r12
	return null
/proc/t12()
	var/x
	return x:Move().v12
/obj/zo13/var/static/ckey = 1
/proc/t13()
	var/atom/x
	return x:ckey
/datum/zd14/var/static/density = 1
/proc/t14()
	var/x
	return x:density
/datum/zd15/var/static/atom = 1
/proc/t15()
	var/x
	return x:atom
/zt16
	parent_type = /image
/zt16/var/static/v16 = 1
/mutable_appearance/var/v16 = 2
/image/zb16/var/v16 = 3
/proc/t16()
	var/x
	return x:v16
/proc/t17()
	var/image/x
	return x:v16
/zz18
	var/static/v18 = 1
/regex
	var/v18 = 2
/proc/t18()
	var/x
	return x:v18
/za19
/zr19
	parent_type = /obj
	var/static/v19 = 1
/za19/zs19
	parent_type = /obj
	var/v19 = 2
/proc/t19()
	var/x
	return x:v19
/database/zq21/var/static/v21 = 1
/database/query/var/v21 = 2
/proc/t21()
	var/x
	return x:v21

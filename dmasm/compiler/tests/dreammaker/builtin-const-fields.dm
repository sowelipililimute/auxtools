// Guards: writes to and `del` of built-in variables that are constant on some types only, and reads of constant `/world` variables
/world
	view = 7
	icon_size = 32
/proc/k01(u)
	u:view = 1
	u:bound_x = 1
/proc/k02()
	del world.contents
/proc/k03(obj/O)
	del O.locs
/proc/k04(u)
	del u:locs
/proc/k05()
	return world.view + world.icon_size + world.cpu
/proc/k06(client/C)
	C.view = 5
	return C.bound_x + C.address
/atom/movable/proc/k07()
	x = 1
	loc = null
/proc/k08(obj/O, turf/T)
	O.loc = T
	O.x = T.x
	O?.y = 2
/proc/k09(u)
	u:x = 1
/proc/k10(atom/A)
	del A.loc
/proc/k11(obj/O)
	del O.loc
/turf/proc/k12()
	del loc
/proc/k13(turf/T)
	del T?.loc
/proc/k14(turf/T)
	del T?:loc

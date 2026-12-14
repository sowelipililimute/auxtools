// Guards: the iterator filter and `istype()` check of key-value loops whose key is a variable declared outside the loop, which come from the key's declared type
// Builds: 516.1648-
/datum/d
/proc/t01(list/l)
	var/list/mob/k
	var/v
	for (k, v in l)
		world << 1
/proc/t02(mob/a, list/l)
	for (var/k, v in l)
		world << 1
/proc/t03(mob/a, list/l)
	var/v
	for (usr, v in l)
		world << 1
/proc/t04(list/l)
	var/obj/k
	var/v
	for (k, v in l)
		world << 1
/proc/t05(list/l)
	var/datum/d/k
	var/v
	for (k, v in l)
		world << 1
/proc/t06(list/l)
	var/mob/k
	var/v
	for (k, v in l)
		world << 1
/proc/t07(datum/d/k, list/l)
	var/v
	for (k, v in l)
		world << 1
/datum/d/proc/t08(list/l)
	var/v
	for (src, v in l)
		world << 1
/mob/proc/t09(list/l)
	var/v
	for (contents, v in l)
		world << 1
/proc/t10(list/l)
	for (var/k as password, v in l)
		world << k
/proc/t11(list/l)
	for (var/k as command_text, v in l)
		world << k
/proc/t12(list/l)
	for (var/k as color, v in l)
		world << k

// Guards: `for ... in` loops whose variable is a `:` field of an untyped value or of a type without that field, which DreamMaker types from a declaration of that name on any type, and `:` fields of a list element, parentheses, `::` static, or `locate()`, which it treats as untyped
/datum/d
	var/obj/o
	var/args
	var/static/datum/d/sd
/datum/e
	var/mob/o
/obj/item
	var/datum/d/only
/proc/t01(a, list/l)
	for (a:o in l)
		world << 1
/proc/t02(a, list/l)
	for (a:only in l)
		world << 1
/proc/t03(a)
	for (a:only)
		world << 1
/proc/t04(a, list/l)
	for (a:loc in l)
		world << 1
/proc/t05(a, list/l)
	for (a:contents in l)
		world << 1
/proc/t06(a, list/l)
	for (a:dir in l)
		world << 1
/proc/t07(a, list/l)
	for (a:transform in l)
		world << 1
/proc/t08(a, list/l)
	for (a:verbs in l)
		world << 1
/proc/t09(a, list/l)
	for (a:appearance in l)
		world << 1
/proc/t10(a, list/l)
	for (a:mob in l)
		world << 1
/proc/t11(a, list/l)
	for (a:args in l)
		world << 1
/proc/t12(a, list/l)
	for (a:client in l)
		world << 1
/proc/t13(a, list/l)
	for (a:group in l)
		world << 1
/proc/t14(a, list/l)
	for (a:icon in l)
		world << 1
/proc/t15(datum/d/a, list/l)
	for (a:o in l)
		world << 1
/proc/t16(a)
	for (a:loc)
		world << 1
/proc/t17(datum/d/a, list/l)
	for (a:dir in l)
		world << 1
/proc/t18(datum/d/a, list/l)
	for (a:loc in l)
		world << 1
/proc/t19(list/l)
	for (world:dir in l)
		world << 1
/proc/t20(list/q, list/l)
	for (q[1]:o in l)
		world << 1
/proc/t21(datum/d/a, list/l)
	for ((a):o in l)
		world << 1
/proc/t22(datum/d/a, list/l)
	for (a::sd:o in l)
		world << 1
/proc/t23(list/l)
	for (locate(/datum/d):o in l)
		world << 1

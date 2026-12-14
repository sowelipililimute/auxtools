// Guards: `:` calls and fields on literals in a ternary's else branch, where no enclosing ternary waits for its `:`
/datum/w
	var/y
/datum/w/proc/g()
	return src
/proc/t01(a)
	return a ? 1 : "x":len
/proc/t02(a, b)
	return a ? 1 : b ? 2 : "x":len
/proc/t03(a)
	return a ? 1 : 2 + "x":len
/proc/t04(a)
	return a ? 1 : "x":len ? 2 : 3
/proc/t05(a)
	return a ? 1 : 1:len
/proc/t06(a)
	return a ? 1 : 1.5:y
/proc/t07(a)
	return a ? 1 : "x":g()
/proc/t08(a, b)
	return a ? (b ? 1 : 2) : "x":len
/proc/t09(a, list/l)
	return l[a ? 1 : "x":len]
/proc/t10(a, list/l)
	return a ? 2 : l[a ? 1 : "x":len]
/proc/t11(a)
	return "[a ? 1 : "x":len]"
/proc/t12(a)
	return (a ? 1 : "x":len)
/proc/t13(a)
	return a ? 1 : locate(/datum) in "x":len
// Guards: a `:` after a field reached through a call or a list index in a ternary's first branch, which follows the field
/datum/v
	var/datum/v/y
/proc/gv()
	return new /datum/v
/proc/n01(a)
	return a ? gv().y:y : 2
/proc/n02(a, list/l)
	return a ? l[1].y:y : 2
/proc/n03(a)
	return a ? null:y : 2
/proc/n04(a, list/l)
	return a ? l[gv().y:y] : 2
/proc/n05(a)
	return a ? "[gv().y:y]" : 2
// Guards: a ternary inside parentheses in another ternary's first branch, where the parentheses end the wait for the outer `:`
// Builds: 515.1646-
/proc/p01(a, b)
	return a ? (b ? 1 : "x":len) : 2
/proc/p02(a)
	return a ? max(a ? 1 : "x":len, 0) : 2

// Guards: `:` follows inside parentheses within a ternary's first branch that BYOND builds before 515.1646 build alike, where a waiting ternary still waits inside parentheses
// Builds: 515.1637-515.1645
/datum/t
	var/n
	var/list/len
	proc/g()
		return src
/proc/t01(a, b)
	return a ? (b:len) : 2
/proc/t02(a)
	return a ? (null:len) : 2
/proc/t03(a, b)
	return a ? list(b:len) : 2
/proc/t04(a, b)
	return a ? (b ? 1 : 2) : 3
/proc/t05(a)
	return a ? 1 : max("x":len, 1)
/proc/t06(a)
	return ("x":len)
/proc/t07(a, b)
	return (a ? 1 : ("x":len))
/proc/t08(a, datum/t/b)
	return a ? max(b.n:len, 1) : 2

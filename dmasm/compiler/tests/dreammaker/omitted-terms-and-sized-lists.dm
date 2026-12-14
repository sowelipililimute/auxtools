// Guards: empty arguments and a conditional's missing else arm push null; `var/L[n]` creates a list of n elements, several sizes create nested lists, and in a loop the list var is cleared first
/proc/f(a, b, c)
	return a
/datum/sized
/proc/t01()
	return f(1, , 2)
/proc/t02()
	return f(, )
/proc/t03()
	return list(1, , 2)
/proc/t04()
	return new /datum/sized(, 1)
/proc/t05(a)
	return a ? 1 :
/proc/t06()
	var/L[3]
	return L
/proc/t07()
	var/L[2][3]
	return L
/proc/t08()
	var/L[][3]
	return L
/proc/t09(n)
	var/L[n + 1]
	return L.len
/proc/t10()
	for (var/i in 1 to 2)
		var/L[i]
		world << L.len

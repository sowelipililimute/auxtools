// Guards: local list declarations with sizes and an initializer, after which DreamMaker evaluates the sizes and builds a list it discards
/proc/g(a)
	return a
/proc/t01()
	var/L[g(1)] = list(1)
	return L
/proc/t02()
	var/L[3] = list(1)
	return L
/proc/t03()
	var/L[g(1)][g(2)] = list(1)
	return L
/proc/t04()
	var/L[][g(2)] = list(1)
	return L
/proc/t05()
	var/L[] = list(1)
	return L
/proc/t06()
	var/list/L[g(1)] = null
	return L
/proc/t07()
	var/L[g(1)] = list(1), M[g(2)] = list(2)
	return list(L, M)
/proc/t08()
	var/L[g(1)][g(2)][g(3)] = 5
	return L
/proc/t09()
	var/L[g(1)] = g(7)
	return L
/proc/t10()
	var/n = 0
	for (var/i in 1 to 3)
		var/L[g(1)] = list(i)
		n += L[1]
	return n

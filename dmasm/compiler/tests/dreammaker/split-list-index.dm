// Guards: list indexes split across lines at the statement's indentation
/datum/w
	var/list/l
	var/x
/proc/f()
	return 1
/proc/t01(datum/w/a, list/l)
	++l[
	f()]
/proc/t02(datum/w/a, list/l)
	--l[
	f()]
/proc/t03(datum/w/a, list/l)
	l[
	f()] = 1
/proc/t04(datum/w/a, list/l)
	return l[
	f()]
/proc/t05(datum/w/a, list/l)
	++a.l[
	f()]
/proc/t06(datum/w/a, list/l)
	++a.x[
	1]
/proc/t07(datum/w/a, list/l)
	if (a)
		l[
		f()
		] = 2
	return l?[
	1][
	f(
			1)]
/proc/t08(datum/w/a, list/l)
	var/list/z[
	5]
	return z

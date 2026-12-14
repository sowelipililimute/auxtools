// Guards: range loop `step` parsed as a single term, which DreamMaker keeps intact after safe access, parentheses, an embedded string, `::`, or a field after an index
#define NEG -1
/proc/g(a)
	return a
/var/gs = 2
/datum/w
	var/n = 2
	var/datum/w/x
	var/list/l
	proc/h()
		return 2
/proc/t01()
	for (var/i = 1 to 10 step -1.5)
		g(i)
/proc/t02()
	for (var/i = 10 to 1 step NEG)
		g(i)
/proc/t03(datum/w/d)
	for (var/i = 1 to 10 step d.x.n)
		g(i)
/proc/t04(datum/w/d)
	for (var/i = 1 to 10 step d?.n)
		g(i)
/proc/t12(list/l)
	for (var/i = 1 to 10 step l[1].n)
		g(i)
/proc/t13(list/l)
	for (var/i = 1 to 10 step l?[2])
		g(i)
/proc/t14(list/l)
	for (var/i = 1 to 10 step (l)[1])
		g(i)
/proc/t15(datum/w/d)
	for (var/i = 1 to 10 step d?.h())
		g(i)
/proc/t16(list/l)
	for (var/i = 1 to 10 step l[1].h())
		g(i)
/proc/t17(datum/w/d)
	for (var/i = 1 to 10 step d::l[1])
		g(i)
/proc/t20(s)
	for (var/i = 1 to 10 step "[s]"[1])
		g(i)

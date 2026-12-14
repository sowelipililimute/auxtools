// Guards: `for` loops whose variable is `null`, which store each item into the `null` variable
/datum/w
	var/y
/proc/t01(list/l)
	for (null in l)
		world << 1
/proc/t02()
	for (null)
		world << 1
/proc/t03(list/l)
	for (null as obj in l)
		world << 1
/proc/t04(list/l)
	for ((null) in l)
		world << 1
/proc/t05(datum/w/a, list/l)
	for (null in l)
		world << a.y
	world << a.y
/proc/t06(list/l)
	for (null as anything)
		world << 1

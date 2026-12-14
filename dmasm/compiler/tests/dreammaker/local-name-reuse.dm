// Guards: a local, loop variable, or static may reuse the name of one whose block has ended (refusing a name that is still visible must not refuse these)
var/gv = 1
/proc/n01()
	if (gv)
		var/e = 1
		gv = e
	var/e = 2
	return e
/proc/n02()
	if (gv) var/e = 1
	var/e = 2
	return e
/proc/n03()
	for (var/i in 1 to 2)
		gv = i
	for (var/i in 1 to 2)
		gv = i
	var/i = 3
	return i
/proc/n04()
	if (gv)
		var/e = 1
		gv = e
	else
		var/e = 2
		gv = e
/proc/n05()
	if (gv)
		var/e = 1
		gv = e
	if (gv)
		var/static/e = 2
		gv = e
/proc/n06()
	for (var/i = 0, i < 2, i++)
		gv = i
	for (var/i = 0, i < 2, i++)
		gv = i
/proc/n07(list/L)
	for (var/x in L)
		gv = x
	for (var/x in L)
		var/y = x
		gv = y
	var/y = 1
	return y
/proc/n08()
	while (gv)
		var/e = gv
		gv = e - 1
	do
		var/e = gv
		gv = e
	while (0)
	spawn()
		var/e = 1
		gv = e
	var/e = 3
	return e
/proc/n09()
	switch (gv)
		if (1)
			var/e = 1
			gv = e
		if (2)
			var/e = 2
			gv = e
		else
			var/e = 3
			gv = e
/proc/n10()
	try
		var/e = 1
		gv = e
	catch
		var/e = 2
		gv = e
	var/e = 3
	return e

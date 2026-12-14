// Guards: range loops with a `step` that is the constant 1, which DreamMaker compiles as if they had no step
var/const/ONE = 1
/datum/w
	var/const/one = 1
/proc/t01()
	var/x
	for (x = 1 to 3 step 1)
		world << x
/proc/t02()
	for (var/x in 1 to 3 step 1.0)
		world << x
/proc/t03()
	var/x
	for (x = 1 to 3 step (1))
		world << x
/proc/t04()
	var/x
	for (x = 1 to 3 step ONE)
		world << x
/proc/t05(datum/w/a)
	var/x
	for (x = 1 to 3 step a.one)
		world << x
/proc/t06()
	var/x
	for (x = 1 to 3 step 1e0)
		world << x
/proc/t07()
	var/x
	for (x = 3 to 1 step -1)
		world << x
/proc/t08()
	var/x
	for (x = 1 to 3 step 0)
		world << x
		break
/proc/t09()
	var/x
	for (x = 1 to 3 step 2)
		world << x
/proc/t10(datum/w/a)
	var/x
	for (x = 1 to 3 step x)
		world << x

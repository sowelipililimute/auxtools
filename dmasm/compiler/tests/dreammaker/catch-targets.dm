// Guards: `catch(x)` assignment targets, `catch(var/...)` enclosing-block scope, `var/static` and `var/global` catch statics, and name reuse after ended branches
var/gv = "start"
/datum/t
	var/n
/proc/c01()
	try
		throw "thrown"
	catch(gv)
	return gv
/proc/c02()
	var/e = "none"
	try
		throw "thrown"
	catch(e)
	return e
/datum/t/proc/c03()
	try
		throw "thrown"
	catch(n)
	return n
/proc/c04(a)
	try
		throw "thrown"
	catch(a)
	return a
/proc/c04b()
	var/static/s
	try
		throw "thrown"
	catch(s)
	return s
/proc/c05()
	for (var/i in 1 to 2)
		var/e
		try
			throw i
		catch(e)
/proc/c06()
	try
		throw "thrown"
	catch(usr)
	return usr
/proc/c07()
	try
		throw "thrown"
	catch(args)
	return args
/proc/c08()
	try
		throw "thrown"
	catch(var/e)
	return e
/proc/c09(a)
	if (a)
		try
			throw "thrown"
		catch(var/datum/t/e)
		return e
	for (var/i in 1 to 2)
		try
			throw i
		catch(var/e)
		return e
/proc/c10()
	try
		throw "thrown"
	catch(var/static/s)
	return s
/proc/c11()
	try
		throw "thrown"
	catch(var/global/g)
		return g
/proc/c12(a)
	if (a)
		try
			throw "thrown"
		catch(var/static/s)
			return s
	if (!a)
		var/static/s = 5
		return s
/proc/c13(a)
	if (a)
		var/static/s = 5
		return s
	if (!a)
		try
			throw "thrown"
		catch(var/list/static/s)
			return s
/proc/c14()
	for (var/i in 1 to 2)
		try
			throw i
		catch(var/static/s)
	return
/proc/c15(a)
	if (a)
		var/e = a
		return e
	try
		throw "thrown"
	catch(var/e)
		return e

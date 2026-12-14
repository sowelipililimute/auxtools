// Guards: calls on `global.vars`, `world.vars`, `world.contents`, `args`, and other built-in lists
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	return global.vars:Find("x")
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	return world.vars:Find("x")
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	return world.vars.Find("x")
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	return world.contents.Find(a)
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	return global.vars:Find(a.v)
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return a.vars.Find("x")
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return a::s.vars.Find("x")
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	return gl.Find(1)
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	return global.gl.Find(1)
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return args.Find(1)
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	global.vars:Cut()

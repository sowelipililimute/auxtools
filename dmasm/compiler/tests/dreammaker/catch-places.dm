// Guards: `catch` targets that need no evaluation: fields, static variables, parenthesized names, `.`, and `*` on a variable
var/gv = "start"
var/list/gl = list(1)
var/datum/t/gt
/datum/t
	var/n
	var/datum/t/p
	var/list/l
	var/static/s
	var/static/datum/t/sp
/datum/t/proc/g()
	return src
/proc/f()
	return 1
/proc/c01(datum/t/a)
	try
		throw "thrown"
	catch(a.n)
/proc/c02(datum/t/a)
	try
		throw "thrown"
	catch(a.p.n)
/proc/c03(a)
	try
		throw "thrown"
	catch(a:n)
/proc/c04(datum/t/a)
	try
		throw "thrown"
	catch(a.p:n)
/datum/t/proc/c05()
	try
		throw "thrown"
	catch(src.n)
/proc/c06()
	try
		throw "thrown"
	catch(usr.name)
/proc/c07()
	try
		throw "thrown"
	catch(gt.n)
/proc/c08()
	try
		throw "thrown"
	catch(global.gt.n)
/proc/c09()
	try
		throw "thrown"
	catch(global.gv)
/proc/c10()
	try
		throw "thrown"
	catch(::gv)
/proc/c11()
	try
		throw "thrown"
	catch((gv))
/proc/c12(datum/t/a)
	try
		throw "thrown"
	catch(((a.n)))
/proc/c13()
	try
		throw "thrown"
	catch(.)
/proc/c14()
	try
		throw "thrown"
	catch((.))
/proc/c15(datum/t/a)
	try
		throw "thrown"
	catch(a::s)
/proc/c16()
	try
		throw "thrown"
	catch(/datum/t::s)
/datum/t/proc/c17()
	try
		throw "thrown"
	catch(src::s)
/proc/c18(p)
	try
		throw "thrown"
	catch(*p)
/proc/c19(p)
	try
		throw "thrown"
	catch(*(p))
/proc/c34()
	try
		throw "thrown"
	catch(::gv)
/proc/c37()
	try
		throw "thrown"
	catch(var.e)
/proc/c38()
	try
		throw "thrown"
	catch(var:e)
/proc/c45()
	try
		throw "thrown"
	catch(var./e)
/proc/c46()
	try
		throw "thrown"
	catch(var/:e)
/proc/c47(a)
	try
		throw "thrown"
	catch(a.)
/proc/c48(a)
	try
		throw "thrown"
	catch(a:)

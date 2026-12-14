// Guards: `catch` parameters declaring a variable inside parentheses or `*`, a proc static variable, or a variable whose path uses `.` or `:`
var/gv = "start"
var/datum/t/gt
/datum/t
	var/n
	var/datum/t/p
	var/list/l
	var/static/sp
/datum/t/proc/g()
	return src
/proc/f()
	return 1
/datum/t/proc/c01(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch((var/e))
/datum/t/proc/c05(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(((var/e)))
/datum/t/proc/c07(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(*(var/e))
/datum/t/proc/c11(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var/static/e2)
/datum/t/proc/c12(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch((var/static/e3))
/datum/t/proc/c13(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var.e4)
/datum/t/proc/c14(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var:e5)
/datum/t/proc/c15(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var/datum.e6)
/datum/t/proc/c16(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var.list.e7)
/datum/t/proc/c17(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var/static)
/datum/t/proc/c18(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var/tmp)
// Guards: `catch` parameters ending in a separator or `;`, and `catch(;)`
var/gv = "start"
var/datum/t/gt
/datum/t
	var/n
	var/datum/t/p
	var/list/l
	var/static/sp
/datum/t/proc/g()
	return src
/proc/f()
	return 1
/datum/t/proc/c01(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.n.)
/datum/t/proc/c02(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.n:)
/datum/t/proc/c03(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.p.)
/datum/t/proc/c04(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.p.n.)
/datum/t/proc/c05(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(q.)
/datum/t/proc/c08(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(q;)
/datum/t/proc/c09(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(q;;)
/datum/t/proc/c10(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(var/e;)
/datum/t/proc/c11(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.n;)
/datum/t/proc/c12(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(a.n.;)
/datum/t/proc/c13(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(;)
// Guards: `catch` parameters dereferencing `.` or a global variable
var/gv = "start"
var/datum/t/gt
/datum/t
	var/n
	var/datum/t/p
	var/list/l
	var/static/sp
/datum/t/proc/g()
	return src
/proc/f()
	return 1
/datum/t/proc/c14(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(*.)
/datum/t/proc/c15(datum/t/a, list/L, q, i)
	try
		throw "thrown"
	catch(*global.gv)

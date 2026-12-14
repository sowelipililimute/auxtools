// Guards: globals beside proc statics, proc consts and type statics of the same name
var/gx = 1
/datum/q
	var/static/gx = 4
/datum/q/proc/type_gx()
	return gx
/proc/static_vars()
	var/static/vars = 5
	return vars
/proc/const_vars()
	var/const/vars = 5
	return vars
/proc/global_vars()
	return global.vars["gx"]
/proc/bare_vars()
	return vars["gx"]
/proc/static_gx()
	var/static/gx = 2
	return gx
/proc/static_and_global_gx()
	var/static/gx = 3
	return gx + global.gx
/proc/global_gx()
	return global.gx
/proc/bare_gx()
	return gx

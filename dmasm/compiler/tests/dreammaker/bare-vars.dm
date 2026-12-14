// Guards: bare `vars` in global and type procs, and parameters or locals that shadow it
var/gv = 1
/datum/t
	var/n
/proc/v01()
	return vars
/proc/v02()
	return vars["gv"]
/proc/v05(vars)
	return vars
/proc/v06()
	var/vars = 2
	return vars
/datum/t/proc/v07()
	return vars
/datum/t/proc/v08()
	return vars["n"]
/proc/v09()
	return length(vars)
/proc/v10()
	for (var/k in vars)
		return k
/proc/v11()
	return "gv" in vars
/proc/v13()
	return global.vars
/proc/v15()
	var/list/l = vars
	return l
/proc/v16()
	return istype(vars, /list)
/proc/v17()
	vars["gv"] = 3
/proc/v19()
	return isnull(vars)
/proc/v22()
	return vars == null
/proc/v23(x = vars)
	return x
/proc/v24()
	switch(1)
		if(1)
			return vars
/datum/t/proc/v25()
	return global.vars["gv"]
/datum/t/proc/v26(datum/t/a)
	return a.vars
/proc/v28()
	return "[vars]"

// Guards: `del` of a const (field, field chain, or global), which writes nothing, and of a static, which is cleared
/datum/w
	var/const/c = 3
	var/static/n
	var/datum/w/o
var/const/GC = 1
/proc/k01(datum/w/a)
	del a.c
/proc/k02(datum/w/a)
	del a.o.c
/proc/k03(datum/w/a)
	del a.o.n
/proc/k04()
	del GC
/proc/k05(datum/w/a)
	del a.n
/proc/k06(datum/w/a)
	del a.vars
/proc/k07(datum/w/a)
	del a.o:vars
/datum/w/proc/k08()
	del vars
/proc/k09(datum/w/a)
	del a?.vars
/proc/k10(datum/w/a)
	del a?.o.vars

// Guards: `||=` and `&&=` through a safe chain whose value calls a proc, reads a field, or indexes a list
// Known -516.1672: /proc/v01  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/v02  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/v03  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/v04  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/v05  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
// Known -516.1672: /proc/v06  before 516.1673 DreamMaker leaves out the null tests of `a?.b ||= v` and `&&=`; dmasm keeps them
/datum/w
	var/x
	var/datum/w/o
	var/list/l
/proc/f()
	return 1
/proc/v01(datum/w/a)
	a?.x ||= f()
/proc/v02(datum/w/a)
	a?.x &&= f()
/proc/v03(datum/w/a)
	return (a?.x ||= f())
/proc/v04(datum/w/a, datum/w/b)
	a?.x ||= b.x
/proc/v05(datum/w/a, list/l)
	a?.x ||= l[1]
/proc/v06(datum/w/a)
	a?.l[1] ||= f()

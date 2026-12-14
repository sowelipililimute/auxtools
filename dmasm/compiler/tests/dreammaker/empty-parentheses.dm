// Guards: `()` as an omitted expression, where BYOND builds before 516.1682 accept it
// Builds: -516.1681
/proc/g(a, b)
	return a
/datum/d
	var/n
/proc/t01()
	g(())
/proc/t02()
	g(1, ())
/proc/t03()
	return new /datum/d(())
/proc/t04()
	call(/proc/g)(())
/proc/t05(list/l)
	l[()] = 1
	return l[()]
/proc/t06()
	return list((), 1)
/proc/t07(a)
	return "a[()]b"
/proc/t08(a)
	return a ? () : 1
/proc/t09(a)
	return a ? 1 : ()
/proc/t10()
	. = 5
	return ()
/proc/t11(a)
	if (a)
		return()
	g(2)
/proc/t12(a)
	return istype((), /datum/d)
/proc/t13()
	CRASH(())

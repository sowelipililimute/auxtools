// Guards: `:` calls and fields on text and number literals
/datum/w
	var/y
	var/datum/w/n
/datum/w/proc/g()
	return src
/proc/t01(a)
	return "abc":g()
/proc/t02(a)
	return "abc":y
/proc/t03(a)
	return "[a]abc":g()
/proc/t04(a)
	return {"abc"}:g()
/proc/t05(a)
	return @"abc":g()
/proc/t06(a)
	return 1:g()
/proc/t07(a)
	return 1.5:y
/proc/t08(a)
	return "abc":n.y
/proc/t09(a)
	return "abc":y:g()
/proc/t10(a)
	"abc":g()
/proc/t11(a)
	return a ? "a":"b"
/proc/t12(a)
	return a ? 1:a

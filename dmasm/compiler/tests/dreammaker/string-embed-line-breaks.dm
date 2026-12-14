// Guards: line breaks after `[` or before `]` in a list index inside a string embed, followed by a line indented at least as far, or inside parentheses or brackets
/proc/f()
	return 1
/proc/t01(list/l)
	var/x = "[l[
	1]]"
	return x
/proc/t02(list/l)
	var/x = "a[l[1
	]]b"
	return x
/proc/t03(list/l)
	if ("[l[
	1]]")
		return 1
	return 2
/proc/t04(list/l)
	var/x = "[l[
	1]][l[
	1]]"
	return x
/proc/t05(list/l)
	var/x = "[l[
	l[
	1]]]"
	return x
/proc/t06(list/l)
	var/x = {"[l[
	f()]]"}
	return x
/proc/t07(list/l)
	if (l)
		world.log << "[l[
		1]]"
		return 1
/proc/t08(list/l)
	return length("[l[
	1]]")
/proc/t09(list/l)
	if (l)
		return length("[l[
		1]]")
	return 2
/proc/t10(list/l, list/m)
	return m["[l[
	1]]"]
/proc/t11(list/l, list/m)
	return m["x[ "[l[
	1]]" ]y"]
/proc/t12(list/l)
	return "[max(1,
		l[1])]"
/proc/t13(list/l)
	if (l)
		world.log << "[l[
		1]]" + "x"
	return 2
/proc/t14(list/l)
	if (l)
		world.log << "[l[
		1]]";
	return 2
/proc/t15(list/l)
	if (l)
		world.log << "[l[
		1]]"[1]
	return 2
/proc/t16(list/l)
	if (l) {
		world.log << "[l[
		1]]"
	}
	return 2
/proc/t17(list/l) {
	world.log << "[l[
	1]]"
}
#define SHOW_ITEM(x, y) world.log << "[x[y]]"
/proc/t18(list/l)
	if (l)
		SHOW_ITEM(l,
		1)
	return 2
// Guards: list index line breaks in string embeds continued one level less, before a line indented less or the end of the proc, after `}` closing a braced block, before a directive, or with the string's line ending inside parentheses
/proc/u01(list/l)
	return "[l[
1]]"
/proc/u02(list/l)
	if (l)
		world.log << "[l[
	1]]"
	return 2
/proc/u03(list/l)
	if (l)
		if (l)
			world.log << "[l[
		1]]"
	return 2
/proc/u04(list/l)
	if (l)
		world.log << "[l[1
	]]" // comment

	return 2
/proc/u05(list/l)
	if (l)
		world.log << "[l[
	1]]" /// doc
	return 2
/proc/u06(list/l)
	if (l) {
		world.log << "[l[
	1]]" }
	return 2
#define U07 1
/proc/u07(list/l)
	if (l)
		world.log << "[l[
		1]]"
#undef U07
	return 2
/proc/u08(list/l)
	if (l)
		world.log << max(1, "[l[
1]]"
			)
	return 2
/proc/u09(list/l)
	if (l)
		world.log << max("[l[
			1]]",
			2)
	return 2
/proc/u10(list/l)
	if (l)
		world.log << "[l["[l[
	1]]"]]"
	return 2
/proc/u11(list/l)
	if (l)
		world.log << "[l[
	1]][l[
	1]]"
	return 2
/proc/u12(list/l)
	world.log << "[l[
1]]"
/proc/u13(list/l)
	return 1

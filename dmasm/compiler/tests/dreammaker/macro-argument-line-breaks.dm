// Guards: line breaks DreamMaker joins in macro arguments, directly after the call's `(` or an argument's `,`, and line breaks inside parentheses in an argument
#define M1(a) world.log << (a)
#define M2(a, b) world.log << (a + b)
#define SHOW(x, y) world.log << "[x[y]]"
#define CHECK(c, r) if (!(c)) world.log << "failed: [r || "no reason"]"
/proc/f(x)
	return x
/proc/t01()
	if (1)
		M1(
			1)
	return 2
/proc/t02()
	if (1)
		M2(1,
2)
	return 2
/proc/t03()
	if (1)
		M2(1,

			2)
	return 2
/proc/t04()
	if (1)
		M1(max(1,
			2))
	return 2
/proc/t05()
	if (1)
		M1(list(1)[max(1,
			2)])
	return 2
/proc/t06(list/l)
	if (l)
		SHOW(l,
1)
	return 2
/proc/t07(list/l)
	if (l)
		SHOW(l,
			1)
	return 2
/proc/t08(list/l)
	if (l)
		CHECK(l,
			"got [l[1]]")
	return 2

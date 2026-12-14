// Guards: zero-argument `input()` with `as` or `in` clauses compiles to four `null` pushes and `Input` / `InputColor`
/proc/p01()
	return input() as text

/proc/p02()
	return input() as color

/proc/p03(list/L)
	return input() in L

/proc/p04(list/L, q)
	return input() in L || q

/proc/p05()
	return input() in world

/proc/p06()
	return input() in usr

/proc/p07()
	return input() in view()

/proc/p08()
	return input() as mob in view(3)

/proc/p09()
	return input() as anything

/proc/p10(list/L)
	input() in L

/proc/p11()
	input() as text

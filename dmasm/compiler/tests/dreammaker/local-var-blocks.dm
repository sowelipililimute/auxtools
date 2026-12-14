// Guards: block-form `var` declarations in proc bodies, with indented names, nested paths and blocks, flags, and braces
/datum/t
	var/n = 1
/proc/t01()
	var
		a
		b = 2
	return b
/proc/t02()
	var/datum/t
		c = new
	return c.n
/proc/t03()
	var
		datum/t/d = new
		datum/t
			e = new
	return d.n + e.n
/proc/t04()
	var/static
		f = 3
	var
		static
			g = 4
	return f + g
/proc/t05()
	var/const
		h = 5
	return h
/proc/t06()
	var/list
		l[3]
	return l.len
/proc/t07()
	var {i = 7; j = 8}
	return i + j
/proc/t08(q)
	if (q)
		var
			k = q
		return k
	for (var/x in list(1))
		var
			m = x
		return m

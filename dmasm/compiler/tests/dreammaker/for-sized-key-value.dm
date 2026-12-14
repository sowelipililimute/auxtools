// Guards: a key-value loop whose key is a list declaration with sizes, which declares the list and uses its element as the key
// Builds: 516.1648-
/proc/g(a)
	return a
/proc/t01(list/a)
	for (var/L[3], w in a)
		g(L)

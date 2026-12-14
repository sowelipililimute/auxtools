// Guards: the `IterLoad` type filter bits emitted for each `as` input type, alias, combination, pre-declared variable, and datum-instance loop
/datum/filter_probe
/proc/p01(list/L)
	for (var/x as mob in L)
		world << x
/proc/p02(list/L)
	for (var/x as obj in L)
		world << x
/proc/p03(list/L)
	for (var/x as text in L)
		world << x
/proc/p04(list/L)
	for (var/x as num in L)
		world << x
/proc/p05(list/L)
	for (var/x as file in L)
		world << x
/proc/p06(list/L)
	for (var/x as turf in L)
		world << x
/proc/p07(list/L)
	for (var/x as key in L)
		world << x
/proc/p08(list/L)
	for (var/x as null in L)
		world << x
/proc/p09(list/L)
	for (var/x as area in L)
		world << x
/proc/p10(list/L)
	for (var/x as icon in L)
		world << x
/proc/p11(list/L)
	for (var/x as sound in L)
		world << x
/proc/p12(list/L)
	for (var/x as message in L)
		world << x
/proc/p13(list/L)
	for (var/x as anything in L)
		world << x
/proc/p14(list/L)
	for (var/x as password in L)
		world << x
/proc/p15(list/L)
	for (var/x as command_text in L)
		world << x
/proc/p16(list/L)
	for (var/x as color in L)
		world << x
/proc/p17(list/L)
	for (var/x as movable in L)
		world << x
/proc/p18(list/L)
	for (var/x as atom in L)
		world << x
/proc/p19(list/L)
	for (var/x as mob|obj in L)
		world << x
/proc/p20(list/L)
	for (var/x as text|num|null in L)
		world << x
/proc/p21(list/L)
	for (var/x as password|command_text|color in L)
		world << x
/proc/p22(list/L)
	for (var/x as mob|obj|text|num|file|turf|key|null|area|icon|sound|message|password|command_text|color|anything in L)
		world << x
/proc/p23(list/L)
	for (var/x in L)
		world << x
/proc/p24(list/L)
	var/x as mob|obj
	for (x in L)
		world << x
/proc/p25()
	for (var/datum/filter_probe/x)
		world << x
/proc/p26(list/L)
	var/x as command_text
	for (x in L)
		world << x
/proc/p27(list/L)
	var/x as color
	for (x in L)
		world << x
/proc/p28(list/L)
	for (var/x as text in list("a", "b"))
		world << x
/proc/p29(list/L)
	for (var/x as color in list("a", 1))
		world << x

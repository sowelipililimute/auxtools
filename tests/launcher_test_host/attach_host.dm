var/rounds = 0
var/list/woken = list()
var/spawn_release = FALSE
var/branch_sleep_done = 0

#define DOUBLE_IT(x) ((x) * 2)
#define ANSWER 42
#define GONE 1
#undef GONE

var/datum/held/held = new

/datum/held
	var/count = 3

/datum/cached
	var/static/list/cache = list()

/datum/held/proc/double(n)
	return n * 2

/proc/slow_double(n, wait = 2)
	sleep(wait)
	woken += n
	return n * 2

/proc/slow_fail()
	sleep(1)
	return fail_deeper(5)

/world
	fps = 100

/world/New()
	..()
	spawn(1)
		run_until_stopped()
	doze()

/proc/doze()
	set waitfor = FALSE
	sleep(36000)

/world/Del()
	world.log << "attach test: world/Del"
	if (fexists("slow_del"))
		sleep(3)
	if (fexists("refuse_del"))
		return
	if (fexists("fail_del"))
		CRASH("attach test: world/Del failed")
	..()

/world/Reboot()
	if (fexists("slow_reboot"))
		sleep(3)
	if (fexists("refuse_reboot"))
		world.log << "attach test: reboot refused"
		return
	if (fexists("end_in_reboot"))
		end_soon()
		return
	return ..()

/proc/end_soon()
	set waitfor = FALSE
	sleep(0)
	world.log << "attach test: ending in reboot [two_loops()] [last_in_file()]"
	del(world)

/proc/run_until_stopped()
	var/said = 0
	if (fexists("branch_phase_1"))
		fdel("branch_phase_1")
		branch_exercise(1)
	if (fexists("branch_phase_2"))
		fdel("branch_phase_2")
		branch_exercise(2)
	while (!fexists("stop"))
		world.log << "attach test: [value()]"
		tally()
		rounds++
		said++
		if (rounds % 5 == 0)
			if (fexists("fail"))
				fdel("fail")
				spawn(0)
					fail()
			if (fexists("reboot"))
				fdel("reboot")
				world.Reboot()
			if (fexists("call"))
				fdel("call")
				spawn(0)
					fail_in(1)
		sleep(1)
	world.log << "attach test: done"
	del(world)

/proc/spin()
	var/x = 0
	for(var/i in 1 to 3000000)
		x++
	return x

/proc/value()
	return 1

/proc/tally()
	tick(1)
	if (rounds % 2 == 0)
		tick(2)

/proc/tick(n)
	return n

/proc/fail()
	var/list/L = null
	return L[1]

/obj/macro_named
	name = "\improper AI Chamber"

/datum/inits
	var/list/given = list(1)
/proc/two_loops()
	var/total = 0
	for(var/i = 1, i <= 3, i++)
		total += i // first loop
	for(var/i in list(10, 20))
		total += i // second loop
	return total

/proc/fail_in(n)
	var/got = fail_deeper(n)
	return got

/proc/fail_deeper(n)
	var/list/L = list()
	return L[n]

/proc/caught_inside()
	try
		fail()
	catch
		return "caught"

/proc/client_type()
	return /client

/datum/twice/proc/act()
	return "first"

/datum/twice/act()
	. = ..()
	return "second"

/datum/twice/more

/proc/twice_ref()
	return /datum/twice/more::act()

/proc/act()
	return "global"

/atom/proc/atom_act()
	return "atom"

/proc/branch_if_both(both_flag)
	if (both_flag)
		return 21
	return 22

/proc/branch_if_one(one_flag)
	if (one_flag)
		return 21
	return 22

/proc/branch_never_called(never_flag)
	if (never_flag)
		return 21
	return 22

/proc/branch_loops()
	var/total = 0
	for (var/range_i in 1 to 3)
		total += range_i
	for (var/step_j in 1 to 5 step 2)
		total += step_j
	for (var/iter_x in list(10, 20))
		total += iter_x
	return total

/proc/branch_short_circuit(sc_a, sc_b)
	if (sc_a && sc_b)
		return 21
	if (sc_a || sc_b)
		return 22
	return 20

/proc/branch_switch(sw_val)
	switch (sw_val)
		if (1, 2)
			return "shared"
		if (3)
			return "three"
		else
			return "other"

/proc/branch_switch_range(swr_val)
	switch (swr_val)
		if (1 to 3)
			return "range"
		if (10)
			return "ten"
		else
			return "other"

/proc/branch_null_safe(datum/held/ns_target)
	var/ns_count = ns_target?.count
	return ns_count

/proc/branch_sleeping(sleep_flag)
	if (sleep_flag)
		sleep(1)
	if (sleep_flag == 1)
		branch_sleep_done++
	else
		branch_sleep_done++

/proc/branch_across_reboot(reboot_phase)
	if (reboot_phase == 1)
		return "first"
	return "second"

/proc/branch_pick(pick_weight, pick_alt)
	var/pick_a = pick(prob(50); 1, pick_alt)
	var/pick_b = pick(pick_weight; 1, 2)
	return pick_a + pick_b

/proc/branch_exercise(phase)
	branch_across_reboot(phase)
	if (phase == 1)
		branch_if_both(1)
		branch_if_both(0)
		branch_if_one(1)
		branch_loops()
		branch_short_circuit(0, 1)
		branch_short_circuit(1, 0)
		branch_short_circuit(1, 1)
		branch_short_circuit(0, 0)
		branch_switch(1)
		branch_switch(2)
		branch_switch(3)
		branch_switch(9)
		branch_switch_range(2)
		branch_switch_range(10)
		branch_switch_range(99)
		branch_null_safe(held)
		branch_null_safe(null)
		for (var/pick_k in 1 to 4)
			branch_pick(50, 2)
		branch_sleep_done = 0
		spawn(0)
			branch_sleeping(1)
		spawn(0)
			branch_sleeping(0)
		while (branch_sleep_done < 2)
			sleep(1)

/proc/last_in_file()
	return "last [rounds]"

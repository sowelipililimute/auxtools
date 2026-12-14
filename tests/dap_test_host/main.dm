var/scenario
var/ticks = 0
var/idle_ticks = 0
var/idle_from = 0
var/global_number = 5
var/decline_reboot = FALSE
var/list/global_list = list(1, "two", 3)
var/early_global = early_value()

/proc/early_value()
	if (fexists("fail_early"))
		var/list/L = null
		return L[1] // @early_failure
	return 5 // @early_value

/world
	fps = 100
	maxx = 3
	maxy = 3
	maxz = 1

/world/New()
	..()
	world.log << "dap: world/New" // @world_new
	spawn(1)
		main_loop()

/world/Del()
	world.log << "dap: world/Del"
	..()

/world/Reboot()
	if (decline_reboot)
		return
	..()

/proc/main_loop()
	while (TRUE)
		ticks++
		if (scenario)
			var/name = scenario
			scenario = null
			world.log << "dap: running [name]"
			spawn(0)
				call("/proc/sc_[name]")()
				world.log << "dap: finished [name]"
		if (idle_ticks)
			var/idle = idle_ticks
			idle_ticks = 0
			idle_from = world.time
			world.log << "dap: idling"
			sleep(idle)
			world.log << "dap: idle over"
		sleep(world.tick_lag)

/proc/sc_quit()
	world.log << "dap: quitting"
	del(world)

/proc/sc_reboot()
	world.log << "dap: rebooting"
	world.Reboot()

/datum/reboots_when_deleted/Del()
	world.log << "dap: rebooting from Del"
	world.Reboot()

/proc/sc_hold_rebooter()
	var/held = new /datum/reboots_when_deleted
	world.log << "dap: holding [held]" // @hold_rebooter
	held = null

/proc/say_still_paused()
	world.log << "dap: still paused"

/proc/second_initializer()
	world.log << "dap: second initializer"
	return 2

/proc/reboot_choices()
	world.log << "dap: rebooting from an in list"
	world.Reboot()
	return list(1)

/mob/rebooting_chooser/verb/choose(choice in reboot_choices())
	return choice

/proc/reboot_once()
	if (fexists("rebooted_once"))
		return 1
	text2file("1", "rebooted_once")
	world.log << "dap: rebooting from an initializer"
	world.Reboot()

/proc/icon_built()
	return 'reload_built.dmi'

/proc/icon_built_2()
	return 'reload_built_2.dmi'

/proc/icon_reloaded()
	return null

/proc/sc_stderr()
	world.log << "dap: to the log"

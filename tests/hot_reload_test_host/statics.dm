var/st_total = 0

/proc/st_add_total()
	st_total++
	return st_total

var/const/ST_LIMIT = 5

/proc/st_limit()
	return ST_LIMIT

/proc/st_static_limit()
	var/static/ST_LIMIT = 7
	return ST_LIMIT

/proc/st_const_limit()
	var/const/ST_LIMIT = 8
	return ST_LIMIT

/datum/st_holder
	var/static/st_held = 1

var/ST_SCOPED = 1

/proc/st_scoped()
	var/const/ST_SCOPED = 5
	return global.ST_SCOPED

/proc/st_scoped_global()
	return ST_SCOPED

var/ST_MIXED = 1

/proc/st_mixed()
	var/static/ST_MIXED = 7
	ST_MIXED++
	return "[ST_MIXED] [global.ST_MIXED]"

/proc/st_mixed_global()
	return ST_MIXED

/datum/st_twice/proc/f()
	return 0

/datum/st_twice/f()
	return 1

/datum/st_twice/f()
	return 2

/proc/st_counter()
	var/static/st_count = 0
	st_count++
	if (/datum/st_twice::f())
		return st_count

var/const/ST_BOTH = 5

/proc/st_both_root()
	return ST_BOTH

/proc/st_both()
	var/static/ST_BOTH = 7
	return list(ST_BOTH, global.ST_BOTH)

var/st_registered = 0

/proc/st_register()
	st_registered++
	return st_registered

var/st_state = 1

/proc/st_stateful()
	var/static/st_state = st_register()
	return global.st_state + 1

var/ST_UNKNOWN = 1

/proc/st_unknown()
	var/const/ST_UNKNOWN = 5
	if (/datum/st_twice::f())
		return global.ST_UNKNOWN

/proc/st_unknown_global()
	return ST_UNKNOWN

/proc/st_branch(which)
	if (which == 1)
		var/static/st_branch_count = 0
		st_branch_count++
		return st_branch_count
	return 0

var/const/ST_RENAMED = 5

/proc/st_renamed_root()
	return ST_RENAMED

/proc/st_renamed()
	var/static/ST_RENAMED = 7
	ST_RENAMED++
	return ST_RENAMED

var/ST_DEFAULT = 1

/proc/st_defaulted(x = global.ST_DEFAULT)
	var/const/ST_DEFAULT = 5
	if (/datum/st_twice::f())
		return list(ST_DEFAULT + 1, x)

/proc/st_default_global()
	return ST_DEFAULT

/proc/st_seeded()
	var/static/st_seed = 1
	st_seed++
	return st_seed

var/const/ST_GONE = 5

/proc/st_gone_root()
	return ST_GONE

/datum/st_gone

/datum/st_gone/proc/count()
	var/static/ST_GONE = 7
	ST_GONE++
	return ST_GONE

var/const/ST_OVER_STEP = 1

/datum/st_over/proc/tick()
	return 0

/datum/st_over/tick()
	var/static/st_over_count = 0
	st_over_count += ST_OVER_STEP + 1
	return st_over_count

var/st_arm = 20

/proc/st_armed(x)
	if (x)
		var/static/st_arm = 1
		st_arm++
		return st_arm
	return 0

/proc/st_sown()
	var/const/ST_SOWN = 1
	return ST_SOWN

/datum/st_pair/proc/f()
	return 0

/datum/st_pair/f()
	var/static/st_pair_count = 0
	st_pair_count++
	return st_pair_count

/datum/st_pair/f()
	var/static/st_pair_count = 5
	st_pair_count++
	return ..() + st_pair_count

/datum/st_config
	var/const/ST_CONFIG_LIMIT = 5

/proc/st_configured()
	var/static/datum/st_config/st_config
	return isnull(st_config)

/datum/st_cast_item

/datum/st_cast_other

var/datum/st_cast_source = new /datum/st_cast_other

/proc/st_cast()
	return 0

/datum/st_receiver
	var/number

/datum/st_receiver/New(number)
	src.number = number

/datum/st_receiver/proc/get_number(x)
	return number

/datum/st_receivers
	var/static/datum/st_receiver/st_receiver
	var/datum/st_receivers/next

/proc/st_swap_receiver()
	var/datum/st_receivers/other = new
	other.st_receiver = new /datum/st_receiver(2)
	return 0

/proc/st_receiver_number()
	var/datum/st_receivers/receivers = new
	receivers.st_receiver = new /datum/st_receiver(1)
	return 0

/proc/st_safe_receiver_number()
	var/datum/st_receivers/receivers = new
	receivers.next = new
	receivers.st_receiver = new /datum/st_receiver(1)
	return -1

var/st_vars_value = 7

/proc/st_vars_read()
	return 0

var/st_hidden = 100

/proc/st_hidden_count()
	var/static/st_hidden = 1
	st_hidden++
	if (/datum/st_twice::f())
		return "[st_hidden] [global.st_hidden]"

/proc/st_blocks(which)
	if (which)
		var/static/st_block = 10
		st_block++
		return st_block
	var/static/st_block = 20
	st_block++
	if (/datum/st_twice::f())
		return st_block

var/st_shared = 100

/proc/st_shared_global()
	return st_shared

/proc/st_shared_count()
	var/static/st_shared = 1
	if (/datum/st_twice::f())
		return "[st_shared++] [global.st_shared]"

var/st_early = 100

/proc/st_early_count()
	st_early++
	var/static/st_early = 10
	if (/datum/st_twice::f())
		return "[st_early] [global.st_early]"

/proc/st_spread()
	var/static/st_spread = 1
	st_spread = max(0,
		max(st_spread, 0)) + 1
	if (/datum/st_twice::f())
		return st_spread

var/st_late = 50
var/st_late_runs = 0

/proc/st_late_seed()
	st_late_runs++
	return 7

/proc/st_late_value()
	var/static/st_late = st_late_seed()
	return 0

/proc/st_late_global()
	return st_late

/datum/st_tally
	var/static/st_tally_value = 0

var/st_tally_calls = 0

/proc/st_tallier() as /datum/st_tally
	st_tally_calls++
	return new /datum/st_tally

/proc/st_tally()
	return 0

var/st_doomed_seen = ""

/datum/st_doomed
	var/static/datum/st_doomed/st_doomed_static
	var/datum/st_doomed/st_doomed_inner

/datum/st_doomed/Del()
	var/datum/st_doomed/held = /datum/st_doomed::st_doomed_static
	st_doomed_seen += held ? (held.st_doomed_inner ? "both " : "static ") : "none "
	..()

/proc/st_doomed()
	return 0

/proc/st_safe_doomed()
	return 0

/datum/st_safe
	var/static/datum/st_safe/st_safe_static
	var/datum/st_safe/st_safe_next
	var/st_safe_x = 0

/proc/st_safe()
	return 0

var/st_alone = 1

/proc/st_alone_static()
	var/static/st_alone = 2
	if (/datum/st_twice::f())
		return st_alone

/proc/st_alone_read()
	return 0

var/st_read_twice = 1

/proc/st_read_twice_static()
	var/static/st_read_twice = 2
	if (/datum/st_twice::f())
		return st_read_twice

/proc/st_read_twice_global()
	return global.st_read_twice

/proc/st_read_twice_read()
	return 0

var/const/ST_HIDDEN = 5

/proc/st_hidden_static()
	var/static/ST_HIDDEN = 7
	ST_HIDDEN++
	if (/datum/st_twice::f())
		return ST_HIDDEN

/proc/st_hidden_global()
	return global.ST_HIDDEN

var/st_counted = 30

/proc/st_counted_static()
	var/static/st_counted = 3
	st_counted++
	return st_counted

/proc/st_counted_global()
	return st_counted

var/st_scoped_target = 7
var/st_scoped_seen = ""
var/st_scoped_steps = 0
var/datum/st_scoped/st_scoped_holder

/datum/st_scoped
	var/st_scoped_y = 5
	var/st_scoped_pointer
	var/datum/st_scoped/st_scoped_next
	var/datum/st_scoped_doomed/st_scoped_doomed

/datum/st_scoped/proc/st_scoped_step() as /datum/st_scoped
	st_scoped_steps++
	return st_scoped_next

/datum/st_scoped_doomed/Del()
	st_scoped_seen = st_scoped_holder.st_scoped_doomed ? "held" : "cleared"
	..()

/proc/st_scoped_deref_built()
	var/datum/st_scoped/a = new
	a.st_scoped_pointer = &st_scoped_target
	try
		return *a::st_scoped_pointer
	catch
		return "error"

/proc/st_scoped_deref()
	return 0

/proc/st_scoped_update_built()
	var/datum/st_scoped/a = new
	var/datum/st_scoped/b = new
	a.st_scoped_y = 10
	. = "[a::st_scoped_y]"
	a::st_scoped_y++
	. += " [a.st_scoped_y] [a::st_scoped_y]"
	var/r = a::st_scoped_y++
	. += " [r] [a.st_scoped_y]"
	a::st_scoped_y += 5
	. += " [a.st_scoped_y]"
	a.st_scoped_y = 0
	a::st_scoped_y ||= 3
	. += " [a.st_scoped_y]"
	b.st_scoped_next = a
	b?.st_scoped_next::st_scoped_y++
	. += " [a.st_scoped_y] [b.st_scoped_y]"
	var/datum/st_scoped/c = new
	. += " [c.st_scoped_y]"

/proc/st_scoped_update()
	return 0

/proc/st_scoped_calls_built()
	var/datum/st_scoped/a = new
	a.st_scoped_next = new
	a.st_scoped_next.st_scoped_next = new
	var/datum/st_scoped/c = a.st_scoped_next.st_scoped_next
	var/datum/st_scoped/none
	st_scoped_steps = 0
	a?.st_scoped_step().st_scoped_step()?.st_scoped_y = 1
	. = "[a.st_scoped_y] [c.st_scoped_y]"
	a?.st_scoped_step().st_scoped_step()?.st_scoped_y++
	a?.st_scoped_step().st_scoped_step()?.st_scoped_y += 3
	. += " [c.st_scoped_y]"
	a?.st_scoped_step().st_scoped_step()?.st_scoped_y -= 2
	none?.st_scoped_step().st_scoped_step()?.st_scoped_y = 9
	. += " [c.st_scoped_y] [a.st_scoped_y] [a.st_scoped_next.st_scoped_y] [st_scoped_steps]"
	c.st_scoped_doomed = new
	st_scoped_holder = c
	del a?.st_scoped_step().st_scoped_step()?.st_scoped_doomed
	. += " [st_scoped_seen] [st_scoped_steps]"

/proc/st_scoped_calls()
	return 0

#define ST_MACRO_PAIR if (which == 1) { var/static/st_mac = st_next_seq(); } if (which == 2) { var/static/st_mac = st_next_seq(); }

var/st_seq = 0

/proc/st_next_seq()
	st_seq++
	return st_seq

/proc/st_macro_unread(which)
	ST_MACRO_PAIR
	return 0

/proc/st_ident_a()
	var/static/st_ident = st_next_seq()
	return 0

/proc/st_ident_b()
	var/static/st_ident = st_next_seq()
	return 0

/datum/st_ident_ov/proc/get()
	var/static/st_ident = st_next_seq()
	return 0

/datum/st_ident_ov/get()
	var/static/st_ident = st_next_seq()
	return ..()

var/st_five = 100

/datum/st_five
	var/static/st_five = 200

/datum/st_five/proc/with_param(st_five)
	return st_five

/datum/st_five/proc/with_const()
	var/const/st_five = 300
	return 0

/datum/st_five/proc/with_static()
	var/static/st_five = st_next_seq()
	return 0

/proc/st_def_icon()
	return null

/proc/st_def_target(which)
	if (which == 1)
		var/static/st_def_val = st_def_seed()
		return 0
	return 0

/proc/st_def_rep()
	var/static/st_def_lit = 40
	return 0

var/st_def_runs = 0

/proc/st_def_seed()
	st_def_runs++
	return 7

var/st_ov_seq = 0

/proc/st_ov_next()
	st_ov_seq++
	return st_ov_seq

/datum/st_ov_reboot/proc/get()
	var/static/st_ov = st_ov_next()
	return "[st_ov]"

/datum/st_ov_reboot/get()
	var/static/st_ov = st_ov_next() + 20
	return "[..()] [st_ov]"

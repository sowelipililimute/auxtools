/datum
	var/__auxtools_weakref_id

/proc/auxtest_nested_lifecycle(entry_point)
	return call_ext(auxtools_test_dll(), entry_point)()

/proc/auxtools_test_dll()
	. = world.GetConfig("env", "AUXTEST_DLL")

/proc/auxtools_stack_trace(msg)
	CRASH(msg)

/proc/auxtest_out(msg)
	call_ext(auxtools_test_dll(), "auxtest_out")(msg)

/proc/auxtest_inc_counter()
	CRASH()

/proc/auxtest_jump_table()
	CRASH()

/proc/auxtest_push_eval()
	CRASH()

/proc/auxtest_init_off_thread()
	CRASH()

/proc/auxtest_failed_init(auxtest_dll)
	var/shutdowns = text2num(call_ext(auxtest_dll, "auxtest_world_shutdowns")())
	var/first = call_ext(auxtest_dll, "auxtools_init")()
	ASSERT(findtext(first, "FAILED") == 1)
	ASSERT(text2num(call_ext(auxtest_dll, "auxtest_world_shutdowns")()) == shutdowns + 1)
	ASSERT(call_ext(auxtest_dll, "auxtools_shutdown")() == "FAILED (already shut down)")

	var/reached_hook = TRUE
	try
		auxtest_hooks()
	catch
		reached_hook = FALSE
	ASSERT(!reached_hook)

	ASSERT(auxtest_raw_after_failed_init() == "dm")
	ASSERT(call_ext(auxtest_dll, "auxtest_raw_cleared_by_failed_init")() == "SUCCESS")
	var/fired = call_ext(auxtest_dll, "auxtest_obs_force_detour")()
	auxtest_obs_plain()
	auxtest_obs_call_bump()
	auxtest_obs_reader()
	ASSERT(call_ext(auxtest_dll, "auxtest_observers_cleared_by_failed_init")(fired) == "SUCCESS")
	ASSERT(call_ext(auxtest_dll, "auxtest_names_cleared_by_failed_init")() == "SUCCESS")

	ASSERT(call_ext(auxtest_dll, "auxtools_init")() == "SUCCESS")
	var/datum/auxtest_hooked/hooked = new
	ASSERT(hooked.hooked_method(2) == 4)

/proc/auxtest_failed_library_init(auxtest_dll)
	var/failing = text2num(call_ext(auxtest_dll, "auxtest_failing_library_inits")())
	call_ext(auxtest_dll, "auxtest_fail_next_library_init")()
	ASSERT(findtext(call_ext(auxtest_dll, "auxtools_init")(), "FAILED") == 1)
	ASSERT(text2num(call_ext(auxtest_dll, "auxtest_failing_library_inits")()) == failing)
	var/counted = text2num(call_ext(auxtest_dll, "auxtest_library_inits")())
	ASSERT(call_ext(auxtest_dll, "auxtools_init")() == "SUCCESS")
	ASSERT(text2num(call_ext(auxtest_dll, "auxtest_failing_library_inits")()) == failing + 1)
	ASSERT(text2num(call_ext(auxtest_dll, "auxtest_library_inits")()) == counted + 1)
	var/datum/auxtest_hooked/hooked = new
	ASSERT(hooked.hooked_method(3) == 6)
	ASSERT(call_ext(auxtest_dll, "auxtools_shutdown")() == "SUCCESS")
	ASSERT(call_ext(auxtest_dll, "auxtools_full_shutdown")() == "SUCCESS")

/proc/auxtest_failed_process_init(auxtest_dll)
	call_ext(auxtest_dll, "auxtest_fail_next_process_init")()
	ASSERT(findtext(call_ext(auxtest_dll, "auxtools_init")(), "FAILED") == 1)
	ASSERT(call_ext(auxtest_dll, "auxtools_shutdown")() == "FAILED (already shut down)")
	ASSERT(call_ext(auxtest_dll, "auxtools_init")() == "SUCCESS")
	var/datum/auxtest_hooked/hooked = new
	ASSERT(hooked.hooked_method(4) == 8)
	ASSERT(call_ext(auxtest_dll, "auxtools_shutdown")() == "SUCCESS")
	ASSERT(call_ext(auxtest_dll, "auxtools_full_shutdown")() == "SUCCESS")

/proc/concat_strings(a, b)
	return addtext(a, b)

/proc/text_lengths(t)
	return list(length(t), length_char(t), text2ascii_char(t, 2))

var/datum/weak_test_datum
/proc/create_datum_for_weak()
	weak_test_datum = new

/mob/verb/auxtest_verb()
	return

var/savefile/auxtest_savefile

/proc/auxtest_open_savefile()
	var/name = "auxtest_[world.process].sav"
	fdel(name)
	auxtest_savefile = new(name)
	return auxtest_savefile

/proc/auxtest_close_savefile()
	var/name = auxtest_savefile.name
	del(auxtest_savefile)
	fdel(name)

/proc/auxtest_islist_samples()
	var/mob/M = new
	M.filters += filter(type = "blur")
	var/savefile/F = auxtest_open_savefile()
	var/list/L = list(1, 2)
	. = list(
		null, 1, "string", M, /list, &L,
#if DM_VERSION >= 516
		alist("a" = 1),
#endif
		L, L.vars, args,
		M.verbs, M.contents, M.vars, M.overlays, M.group, M.vis_contents,
		M.filters, M.filters[1],
		world.contents, world.vars, global.vars,
	)
	. += list(F.dir)

#if DM_VERSION >= 516
/proc/auxtest_alist_sample()
	return alist("a" = 1, 7 = "seven", "n" = null)

/proc/auxtest_alist_tree()
	var/alist/A = alist()
	for (var/n in list(-5, -0.5, 0, 1.5, 2, 3, 10, 100))
		A[n] = "n[n]"
	for (var/s in list("a", "b", "c", "d", "e"))
		A[s] = "s[s]"
	A[/datum] = "type"
	return A

/proc/auxtest_alist_keys(alist/A)
	var/list/keys = list()
	for (var/k in A)
		keys += list(k)
	return keys
#endif

/proc/auxtest_islist(value)
	return islist(value)

/proc/auxtest_length(value)
	return length(value)

/datum/auxtest_discard/New()
	CRASH()

/proc/auxtest_new_discard()
	new /datum/auxtest_discard

/proc/auxtest_hooked_global(x)
	CRASH()

/datum/auxtest_hooked/proc/hooked_method(x)
	CRASH()

/proc/auxtest_new_hooked()
	return new /datum/auxtest_hooked

/datum/auxtest_parent/proc/implicit(x)
	return "dm"

/datum/auxtest_parent/proc/explicit(x)
	return "dm"

/datum/auxtest_parent/proc/unhooked(x)
	return x

/datum/auxtest_parent/child/implicit(x)
	return ..()

/datum/auxtest_parent/child/explicit(x)
	return ..(x)

/datum/auxtest_parent/child/unhooked(x)
	return ..()

/datum/auxtest_parent/child/grandchild/implicit(x)
	return ..()

/datum/auxtest_parent/proc/orphan(x)
	return ..(x)

/datum/auxtest_parent_new
	var/got

/datum/auxtest_parent_new/New(x)
	CRASH()

/datum/auxtest_parent_new/child/New(x)
	got = ..()

/proc/auxtest_parent_implicit(x)
	var/datum/auxtest_parent/child/C = new
	return C.implicit(x)

/proc/auxtest_parent_explicit(x)
	var/datum/auxtest_parent/child/C = new
	return C.explicit(x)

/proc/auxtest_parent_by_name(x)
	var/datum/auxtest_parent/child/C = new
	return call(C, "implicit")(x)

/proc/auxtest_parent_unhooked(x)
	var/datum/auxtest_parent/child/C = new
	return C.unhooked(x)

/proc/auxtest_parent_two_levels(x)
	var/datum/auxtest_parent/child/grandchild/G = new
	return G.implicit(x)

/proc/auxtest_parent_two_levels_by_name(x)
	var/datum/auxtest_parent/child/grandchild/G = new
	return call(G, "implicit")(x)

/proc/auxtest_parent_new(x)
	var/datum/auxtest_parent_new/child/C = new(x)
	return C.got

/proc/auxtest_parent_orphan(x)
	var/datum/auxtest_parent/P = new
	return P.orphan(x)

/proc/auxtest_grow_proc_table()
	var/mob/M = new
	for (var/i in 1 to 4096)
		new /mob/verb/auxtest_verb(M, "auxtest clone [i]")

/proc/auxtest_skips_an_arg(first, second, third)
	CRASH()

/proc/auxtest_names_an_arg_args(first, second)
	CRASH()

/proc/auxtest_does_not_wait()
	set waitfor = 0

/proc/auxtest_proc_internals()
	CRASH()

/datum/auxtest_erased/proc/outer()
	auxtest_erase(src)

/proc/auxtest_erase(datum/D)
	del D
	auxtest_erased_check()

/proc/auxtest_erased_check()
	CRASH()

/proc/auxtest_panics()
	CRASH()

/proc/auxtest_panic_is_caught(auxtest_dll)
	var/raised
	try
		auxtest_panics()
	catch(var/exception/e)
		raised = e.name
	ASSERT(findtext(raised, "panicked: auxtest asked for this panic"))
	ASSERT(findtext(raised, "HookPath: /auxtest_panics"))
	ASSERT(call_ext(auxtest_dll, "auxtest_ffi_panics")() == "")

/proc/auxtest_hooks()
	CRASH()

/proc/auxtest_raw_handled(x)
	return "dm"

/proc/auxtest_raw_declined(x)
	return x

/proc/auxtest_raw_stray()
	return "dm"

/proc/auxtest_raw_unhooks_itself()
	return "dm"

/proc/auxtest_raw_managed()
	return "dm"

/proc/auxtest_raw_left_over()
	return "dm"

/proc/auxtest_raw_after_failed_init()
	return "dm"

/datum/auxtest_raw_new/New()
	CRASH()

/proc/auxtest_raw_call_handled(x)
	return auxtest_raw_handled(x)

/proc/auxtest_raw_call_declined(x)
	return auxtest_raw_declined(x)

/proc/auxtest_raw_call_stray()
	return auxtest_raw_stray()

/proc/auxtest_raw_call_arglist()
	return auxtest_raw_handled(arglist(list(1, 2)))

/proc/auxtest_raw_call_unhooks_itself()
	return auxtest_raw_unhooks_itself()

/proc/auxtest_raw_call_managed()
	return auxtest_raw_managed()

/proc/auxtest_raw_call_left_over()
	return auxtest_raw_left_over()

/proc/auxtest_raw_new()
	new /datum/auxtest_raw_new

/datum/auxtest_raw_parent/proc/f(x)
	return "dm"

/datum/auxtest_raw_parent/child/f(x)
	return ..()

/proc/auxtest_raw_call_parent(x)
	var/datum/auxtest_raw_parent/child/C = new
	return C.f(x)

/proc/auxtest_raw_hooks()
	CRASH()

/proc/auxtest_obs_plain()
	return "dm"

/proc/auxtest_obs_declined()
	return "dm"

/proc/auxtest_obs_handled()
	return "dm"

/proc/auxtest_obs_ran_part()
	return "dm"

/proc/auxtest_obs_managed()
	CRASH()

/proc/auxtest_obs_excluded()
	CRASH()

/proc/auxtest_obs_child()
	CRASH()

/proc/auxtest_obs_plain_twice()
	auxtest_obs_plain()
	auxtest_obs_plain()

/proc/auxtest_obs_parent()
	auxtest_obs_child()

/proc/auxtest_obs_grandparent()
	auxtest_obs_parent()

/proc/auxtest_obs_swap_profiler()
	CRASH()

/proc/auxtest_obs_bump()
	call_ext(auxtools_test_dll(), "auxtest_obs_bump")()

/proc/auxtest_obs_call_bump()
	auxtest_obs_bump()

/proc/auxtest_obs_inside_reader()
	return "dm"

/proc/auxtest_obs_reader()
	return auxtest_obs_inside_reader()

/proc/auxtest_obs_replace_bracket()
	CRASH()

/proc/auxtest_obs_reader_replaces()
	auxtest_obs_replace_bracket()

/proc/auxtest_obs_reader_throws()
	CRASH("auxtest_obs_reader_throws raised this on purpose")

/proc/auxtest_obs_call_reader_throws()
	try
		auxtest_obs_reader_throws()
	catch
		return "caught"

/proc/auxtest_observers()
	CRASH()

/proc/auxtest_observers_last()
	CRASH()

/proc/auxtest_lists()
	CRASH()

/proc/auxtest_procs()
	CRASH()

/proc/auxtest_strings()
	CRASH()

/proc/auxtest_tables()
	CRASH()

/proc/auxtest_weak_remember(datum)
	CRASH()

/proc/auxtest_weak_upgrades()
	CRASH()

/proc/auxtest_value_from()
	CRASH()

/proc/auxtest_turfs(first, last)
	CRASH()

/proc/auxtest_typed_add(x, y, label)
	CRASH()

/proc/auxtest_typed_flags(a, b, c, d, count)
	CRASH()

/datum/auxtest_typed/proc/describe(first)
	CRASH()

/datum/auxtest_header/proc/present()
	return 7

/proc/auxtest_header(datum)
	CRASH()

/proc/auxtest_typed_nothing(x)
	CRASH()

/proc/auxtest_typed_error(x, y)
	try
		auxtest_typed_add(x, y)
	catch(var/exception/e)
		return e.name

/proc/auxtest_typed()
	ASSERT(auxtest_typed_add(1.5, 2, "x") == "3.5 x")
	ASSERT(auxtest_typed_add(1, 2) == "3 ")
	ASSERT(findtext(auxtest_typed_error("abc", 2), "/proc/auxtest_typed_add: argument 1 (x): expected a number, got \"abc\""))
	ASSERT(findtext(auxtest_typed_error(1, 2.5), "/proc/auxtest_typed_add: argument 2 (y): expected a whole number that fits an i32, got 2.5"))
	ASSERT(findtext(auxtest_typed_error(1), "argument 2 (y): expected a whole number that fits an i32, got null"))
	var/list/flags = auxtest_typed_flags(1, 0, "", "no")
	ASSERT(flags ~= list(1, 0, 0, 1, 1))
	var/datum/auxtest_typed/D = new
	var/list/described = D.describe(D, 7, 8)
	ASSERT(described ~= list(1, 1, 3, D))
	described = D.describe()
	ASSERT(described ~= list(1, 1, 0, null))
	ASSERT(isnull(auxtest_typed_nothing(1)))

var/auxtest_big = 0
#define BIG1 auxtest_big += 1;
#define BIG4 BIG1 BIG1 BIG1 BIG1
#define BIG16 BIG4 BIG4 BIG4 BIG4
#define BIG64 BIG16 BIG16 BIG16 BIG16
#define BIG256 BIG64 BIG64 BIG64 BIG64
#define BIG1K BIG256 BIG256 BIG256 BIG256
#define BIG4K BIG1K BIG1K BIG1K BIG1K
#define BIG_MAX BIG4K BIG4K BIG4K BIG256 BIG256 BIG256 BIG16 BIG16 BIG16 BIG1 BIG1
#define BIG_TWINS(first, second) /proc/first() { BIG_MAX } /proc/second() { BIG_MAX }
BIG_TWINS(auxtest_big_a, auxtest_big_b)

/proc/auxtest_code_p()
	return "p"

/proc/auxtest_code_q()
	return "q"

/proc/auxtest_code_r()
	return "r"

/proc/auxtest_code_s()
	return "s"

/proc/auxtest_code_t()
	return "t"

/proc/auxtest_code_u()
	return "u"

/proc/auxtest_code_v()
	return "v"

/proc/auxtest_code_w()
	return "w"

/proc/auxtest_code_x()
	return "x"

/proc/auxtest_code_f()
	return "f"

/proc/auxtest_code_y()
	return "y"

/proc/auxtest_code_z()
	return "z"

/proc/auxtest_code_g()
	return "g"

/proc/auxtest_locals_user()
	var/unused = 1
	return unused

/proc/auxtest_code_before_shutdown()
	CRASH()

/proc/auxtest_shared_code()
	CRASH()

/proc/auxtest_entry_users()
	CRASH()

/proc/do_tests()
	var/auxtest_dll = auxtools_test_dll()
	var/needs_byond = call_ext(auxtest_dll, "auxtest_ffi_needs_byond")()
	var/before_init = call_ext(auxtest_dll, "auxtest_ffi_before_init")(needs_byond)
	if (before_init != "SUCCESS")
		auxtest_out("FAILED: [before_init]")
	var/init_result = call_ext(auxtest_dll, "auxtools_init")()
	world.log << "init_result = [init_result]"
	ASSERT(init_result == "SUCCESS")

	ASSERT(findtext(auxtest_init_off_thread(), "FAILED") == 1)
	ASSERT(auxtest_hooks() == TRUE)
	ASSERT(auxtest_raw_hooks() == TRUE)
	auxtest_panic_is_caught(auxtest_dll)
	ASSERT(auxtest_lists() == TRUE)
	auxtest_close_savefile()
	ASSERT(auxtest_procs() == TRUE)
	ASSERT(auxtest_proc_internals() == TRUE)
	var/datum/auxtest_erased/erased = new
	erased.outer()
	var/erased_verdict = call_ext(auxtest_dll, "auxtest_erased_verdict")()
	if (erased_verdict != "SUCCESS")
		auxtest_out("FAILED: [erased_verdict ? erased_verdict : "the erased datum check gave an empty string"]")
	ASSERT(auxtest_strings() == TRUE)
	ASSERT(auxtest_tables() == TRUE)
	ASSERT(auxtest_value_from() == TRUE)
	world.maxx = 3
	world.maxy = 2
	world.maxz = 2
	ASSERT(auxtest_turfs(locate(1, 1, 1), locate(world.maxx, world.maxy, world.maxz)) == TRUE)
	auxtest_typed()
	ASSERT(auxtest_header(new /datum/auxtest_header) == TRUE)
	ASSERT(auxtest_push_eval() == TRUE)
	ASSERT(auxtest_code_before_shutdown() == TRUE)
	ASSERT(auxtest_shared_code() == TRUE)
	ASSERT(auxtest_entry_users() == TRUE)
	ASSERT(auxtest_jump_table() == TRUE)

	var/datum/weak_test = new
	ASSERT(auxtest_weak_remember(weak_test) == TRUE)
	del weak_test
	create_datum_for_weak()
	ASSERT(auxtest_weak_upgrades() == FALSE)

	var/datum/weak_gone = new
	ASSERT(auxtest_weak_remember(weak_gone) == TRUE)
	del weak_gone
	ASSERT(auxtest_weak_upgrades() == FALSE)

	var/world_count = auxtest_inc_counter()
	ASSERT(auxtest_observers() == TRUE)
	auxtest_obs_bump()
	ASSERT(auxtest_observers_last() == TRUE)

	if (world_count == 8)
		auxtest_shut_down(auxtest_dll)
		call_ext(auxtest_dll, "auxtest_fail_next_init")()
		auxtest_failed_init(auxtest_dll)
		var/shut_down = call_ext(auxtest_dll, "auxtools_shutdown")()
		if (shut_down != "SUCCESS")
			auxtest_out("FAILED: auxtools_shutdown after a retried init gave [shut_down ? shut_down : "an empty string"], expected SUCCESS")
		var/full_shut_down = call_ext(auxtest_dll, "auxtools_full_shutdown")()
		if (full_shut_down != "SUCCESS")
			auxtest_out("FAILED: auxtools_full_shutdown gave [full_shut_down ? full_shut_down : "an empty string"], expected SUCCESS")
		var/library_shut_down = call_ext(auxtest_dll, "auxtest_library_shutdown")()
		if (library_shut_down != "SUCCESS")
			auxtest_out("FAILED: [library_shut_down ? library_shut_down : "the library shutdown check gave an empty string"]")
		auxtest_failed_library_init(auxtest_dll)
		auxtest_failed_process_init(auxtest_dll)

		auxtest_out("SUCCESS: Finished")
		shutdown()
	else
		auxtest_shut_down(auxtest_dll)
		world.Reboot()

/proc/auxtest_shut_down(auxtest_dll)
	var/shut_down = call_ext(auxtest_dll, "auxtools_shutdown")()
	if (shut_down != "SUCCESS")
		auxtest_out("FAILED: auxtools_shutdown gave [shut_down ? shut_down : "an empty string"], expected SUCCESS")
	var/between = call_ext(auxtest_dll, "auxtest_between_worlds")()
	if (between != "SUCCESS")
		auxtest_out("FAILED: [between ? between : "the check between worlds gave an empty string"]")
	var/init_again = call_ext(auxtest_dll, "auxtest_init_from_rust")()
	if (init_again != "SUCCESS")
		auxtest_out("FAILED: init_auxtools after a shutdown gave [init_again ? init_again : "an empty string"], expected SUCCESS")
	var/restored = call_ext(auxtest_dll, "auxtest_code_after_shutdown")()
	if (restored != "SUCCESS")
		auxtest_out("FAILED: [restored ? restored : "the check of the code after shutdown gave an empty string"]")
	var/shut_down_again = call_ext(auxtest_dll, "auxtools_shutdown")()
	if (shut_down_again != "SUCCESS")
		auxtest_out("FAILED: auxtools_shutdown after init_auxtools gave [shut_down_again ? shut_down_again : "an empty string"], expected SUCCESS")

/datum/auxtest_push_eval_box
	var/val = 12
	proc/bump()
		val = 99
		return 41

/proc/auxtest_push_eval_new_box()
	return new /datum/auxtest_push_eval_box

/proc/auxtest_push_eval_new_icon()
	var/icon/I = new()
	return I.icon

/proc/auxtest_push_eval_probe(x, sentinel, rhs, datum/auxtest_push_eval_box/box)
	if (x)
		var/local_x = x
		return list(x, sentinel, rhs, box, local_x)

/proc/auxtest_push_eval_field_sample(datum/auxtest_push_eval_box/box)
	return box.val

/proc/auxtest_push_eval_call_sample(datum/auxtest_push_eval_box/box)
	return box.bump()

/proc/auxtest_push_eval_call_stmt_sample(datum/auxtest_push_eval_box/box)
	box.bump()

/world/New()
	do_tests()
	. = ..()

/world/Error(exception/e)
	auxtest_out("FAILED: world/Error([e.name]) [replacetext(e.desc, "\n", " ")]")
	. = ..()
	shutdown()

/proc/values(first, second)
	var/whole = 42
	var/fraction = 1.5
	var/past_24_bits = 16777217
	var/huge = 1e30
	var/negative = -0.25
	var/infinite = 1.#INF
	var/text = "hello \"quoted\"\nline two"
	var/empty_text = ""
	var/nothing = null
	var/path = /datum/thing
	var/proc_path = /proc/leaf
	var/datum/thing/named = new("A")
	named.other = new /datum/thing/sub("B")
	named.items = list(1, 2, 3)
	var/datum/made/unnamed = new(1)
	var/list/empty = list()
	var/list/plain = list(1, "b", null, named)
	var/list/assoc = list("a" = 1, "b" = named, "c" = null)
	var/list/nested = list(list(1, 2), list("x" = list(3)))
	var/list/dupes = list("a", "a", 1, 1)
	var/list/keyed = list("a\[b\]" = 1, "[]" = 2, "\improper x" = 3)
	keyed[named] = 4
	var/list/big = new(3000)
	var/file = 'values.dm'
	var/turf/T = locate(1, 1, 1)
	var/obj/O = new(T)
	var/mob/player/M = new(T)
	var/area/A = T.loc
	var/the_world = world
	var/matrix/mx = matrix()
	var/pointer = &whole
	var/var_list = named.vars
	var/contents = T.contents
	var/image/img = image(null, T)
	var/mutable_appearance/drawn = new
	var/image_vars = img.vars
	var/image/tasted/tasted = new
	var/tasted_vars = tasted.vars
	var/appearance = M.appearance
	var/regex/re = regex("a+")
	var/overlays = M.overlays
	var/verbs = M.verbs
	var/filters = M.filters
	var/world_contents = world.contents
	var/datum/thing/deleted = new("D")
	del(deleted)
	var/savefile/save = new("dap_test.sav")
	var/exception/error = new("boom", "file.dm", 3)
#if DM_VERSION >= 516
	var/alist/pairs = alist("a" = 1, 7 = "seven")
	var/alist/keyed_pairs = alist("\improper x" = 1)
	keyed_pairs[named] = 2
	var/vec = vector(1, 2, 3)
	var/pix = pixloc(1, 1, 1)
	var/callee/this_proc = callee
#endif
	if (whole)
		var/twin = 1
		whole += twin - 1 // @twin_1
	if (fraction)
		var/twin = 2
		whole += twin - 2 // @twin_2
	. = "dot"
	whole += length(args) // @values_stop
	fdel("dap_test.sav")
	del(O)
	del(M)
	return whole

/proc/sc_values()
	values(1, "two", 3)

/datum/thing/proc/inside(by)
	var/list/local_list = list(10, 20, 30)
	var/amount = 1
	n += by // @inside_stop
	return local_list

/proc/sc_inside()
	var/datum/thing/sub/s = new("S")
	s.items = list("x", "y")
	var/in_caller = 77
	var/amount = 2
	s.inside(4)
	return in_caller

/proc/sc_caught()
	try
		world.log << "dap: caught_inside gave [caught_inside()]"
	catch (var/exception/e)
		world.log << "dap: sc_caught caught [e.name]"

/proc/caught_inside()
	var/text = "a"
	return text // @caught_stop

/datum/counted
	var/reads = 0

/datum/counted/proc/operator[](index)
	reads++
	return src

/datum/counted/proc/operator+(other)
	reads++
	return 1

/proc/counted_current()
	counted.reads++
	return counted

var/datum/counted/counted = new
var/list/counted_in = list(counted)
var/list/counted_keys = list(1)
var/list/registry = list(/datum/counted = counted)
var/amount = 3

/proc/bump()
	return "global"
var/list/slots = list("slot (left)" = counted)

var/tasted_dels = 0

/image/tasted
	var/flavour = "sweet"

/image/tasted/Del()
	tasted_dels++
	..()

/proc/sc_database_query()
	var/path = "auxtools_db_test.db"
	fdel(path)
	var/database/db = new(path)
	var/database/query/setup = new("CREATE TABLE items (name TEXT, answer TEXT)")
	setup.Execute(db)
	setup.Close()
	var/database/query/seed = new("INSERT INTO items (name, answer) VALUES (?, ?)", "test", "test")
	seed.Execute(db)
	seed.Close()
	var/database/query/q = new("SELECT answer FROM items WHERE name = ?", "test") // @db_query_new
	var/list/row
	if (q.Execute(db) && q.NextRow()) // @db_query_exec
		row = q.GetRowData() // @db_query_row
	var/combined = row ? row["answer"] : null // @db_query_after
	q.Close() // @db_query_close
	var/database/query/split_q = new("SELECT ? AS answer", "test") // @db_split_new
	var/ran = split_q.Execute(db) // @db_split_exec
	var/has_row = ran && split_q.NextRow() // @db_split_next
	var/list/split_row
	if (has_row) // @db_split_if
		split_row = split_q.GetRowData() // @db_split_row
	var/split = split_row ? split_row["answer"] : null // @db_split_after
	split_q.Close()
	q = null
	split_q = null
	del(db)
	fdel(path)
	world.log << "dap: database_query [combined] [split] [!fexists(path)]"

/proc/sc_duplicate_locals()
	var/total = 0
	var/cond = 1
	for (var/i = 1; i <= 2; i++)
		total += i // @dup_loop_1
	for (var/i = 10; i <= 11; i++)
		total += i // @dup_loop_2
	var/arm = 2
	switch (arm)
		if (1)
			var/picked = "one"
			total += 1
		if (2)
			var/picked = "two"
			total += 1 // @dup_switch_2
		else
			var/picked = "other"
			total += 1
	if (cond)
		var/outer_dup = "outer_1"
		if (cond)
			var/inner_dup = 10
			total += inner_dup
		if (cond)
			var/inner_dup = 20
			total += 1 // @dup_nested
	if (cond)
		var/outer_dup = "outer_2"
		total += 1 // @dup_outer_2
	if (cond)
		var/err = "before_try"
		total += length(err)
	try
		throw EXCEPTION("dup_boom")
	catch (var/exception/err)
		total += 1 // @dup_catch
	total += 1 // @dup_after_catch
	var/list/done = list(0)
	if (cond)
		var/tag = "first_spawn"
		total += length(tag)
	spawn (0)
		var/tag = "inside_spawn"
		done[1] = 1 // @dup_spawn
	while (!done[1])
		sleep(1)
	return total

/proc/sc_duplicate_uninit()
	var/total = 0
	var/cond = 1
	if (cond)
		var/slot = "first"
		world.log << "dap: dup slot [slot]"
		total += 1 // @dup_after_use
		slot = "changed_first"
		total += 1 // @dup_after_watch
	if (cond)
		var/slot
		total += 1 // @dup_uninit
	return total

/proc/sc_duplicate_nocode_bp()
	var/total = 0
	var/cond = 1
	if (cond)
		var/twin = "first"
		total += length(twin)
	if (cond)
		var/unset // @dup_nocode_before
		var/twin = "second"
		total += 1 // @dup_nocode_after
	return total

/proc/sc_duplicate_folded_and_multiline()
	var/total = 0
	var/cond = 1
	if (0)
		var/dead_if = 1
	while (0)
		var/dead_while = 2
	if (cond)
		var/branch = "live_first"
		if ( \
			branch \
			&& cond \
		)
			total += 1 // @dup_multiline_cond
	if (cond)
		var/branch
		total += 1 // @dup_folded_uninit
	return total

/proc/dup_sleeper(cond)
	var/stage = 0
	if (cond)
		var/nap = "first_nap"
		stage = 1
		sleep(50)
	if (cond)
		var/nap = "second_nap"
		stage = 2
	return stage

/proc/sc_duplicate_sleep()
	spawn (0)
		dup_sleeper(1)
	sleep(1)
	var/ready = 1 // @dup_sleep_observe
	return ready

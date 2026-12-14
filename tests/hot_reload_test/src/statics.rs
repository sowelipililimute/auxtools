use super::*;

pub fn statics(built: Built) {
	let (mut source, _world, mut client, mut watcher) = start(built);

	assert!(
		eval_error(&mut client, "st_late").contains("cannot distinguish the global from static variables"),
		"evaluating a global beside a static of its name, before the procs that declare such statics are known"
	);
	let built_statics = auxtools_cli::reload::built_statics(source.snapshot.as_ref().unwrap());
	client.send(Request::BuiltStatics(built_statics.clone()));
	client.send(Request::SourceGlobals(auxtools_cli::reload::source_globals(
		source.snapshot.as_ref().unwrap()
	)));
	assert_eq!(eval(&mut client, "\"[st_late] [global.st_late]\""), "\"50 50\"");
	assert_eq!(eval(&mut client, "st_late = 99"), "99");
	assert_eq!(eval(&mut client, "st_late_global()"), "99", "the global as a proc reads it");
	assert_eq!(eval(&mut client, "global.st_late = 50"), "50");
	println!("ok: evaluation reads and writes a global and not a static of its name that only its initializer sets");

	assert_eq!(eval(&mut client, "st_counted = 99"), "99");
	assert_eq!(
		eval(&mut client, "\"[st_counted] [st_counted_global()] [st_counted_static()]\""),
		"\"99 99 4\"",
		"the global as evaluated and as a proc reads it, and the static of its name"
	);
	println!("ok: evaluation reads and writes a global and not a static of its name that its proc reads");

	assert_eq!(eval(&mut client, "st_add_total()"), "1");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_add_total()\n",
		"/proc/st_add_total()\n\tvar/static/st_total = 0\n"
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_add_total()] [st_total]\""), "\"1 1\"");
	println!("ok: a new static local beside a global of its name gets a slot of its own");

	let held = declared_references(&mut client, "/datum/st_holder");
	let changes = source.edit("statics.dm", "ST_LIMIT = 5", "ST_LIMIT = 10");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_limit()] [st_static_limit()] [st_const_limit()]\""), "\"10 7 8\"");
	println!("ok: a global const changes beside a proc's static and const of its name");
	assert_eq!(
		declared_references(&mut client, "/datum/st_holder"),
		held,
		"the declared vars of a type that the change of a global doesn't touch"
	);
	println!("ok: looking for a type's var of a global's name leaves the type's tables as they were");

	assert_eq!(eval(&mut client, "st_mixed()"), "\"8 1\"");
	let changes = source.edit("statics.dm", "ST_MIXED++", "ST_MIXED += 2");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_mixed()] [st_mixed_global()]\""), "\"10 1 1\"");
	println!("ok: a static that the old code read beside a global of its name keeps its slot");

	assert_eq!(eval(&mut client, "st_scoped()"), "1");
	let changes = source.edit("statics.dm", "return global.ST_SCOPED", "return ST_SCOPED");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_scoped()] [st_scoped_global()]\""), "\"5 1\"");
	println!("ok: a local const that the old code didn't read leaves the global of its name as it was");

	assert_eq!(eval(&mut client, "\"[st_counter()] [st_counter()]\""), "\"1 2\"");
	let changes = source.edit("statics.dm", "\tif (/datum/st_twice::f())\n\t\treturn st_count", "\treturn st_count");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_counter()"), "3");
	println!("ok: a static keeps its value when its proc's old code doesn't compile");

	let both = "\"[st_both_root()] [st_both()[1]] [st_both()[2]]\"";
	assert_eq!(eval(&mut client, both), "\"5 7 5\"");
	let changes = source.edit("statics.dm", "ST_BOTH = 5", "ST_BOTH = 10");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, both), "\"10 7 10\"");
	println!("ok: a global const changes beside a proc that reads both it and a static of its name");

	assert_eq!(eval(&mut client, "\"[st_stateful()] [st_registered]\""), "\"2 1\"");
	let changes = source.edit("statics.dm", "global.st_state + 1", "global.st_state + 2");
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_stateful()] [st_registered]\""),
		"\"3 1\"",
		"the proc's result and the runs of the initializer of a static that neither code reads"
	);
	println!("ok: an edit leaves alone a static that neither the old nor the new code reads");

	assert_eq!(eval(&mut client, "st_unknown()"), "1");
	let changes = source.edit(
		"statics.dm",
		"\tif (/datum/st_twice::f())\n\t\treturn global.ST_UNKNOWN",
		"\treturn ST_UNKNOWN"
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_unknown()] [st_unknown_global()]\""), "\"5 1\"");
	println!("ok: a local const leaves the global of its name as it was when its proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "\"[st_defaulted()[1]] [st_defaulted()[2]]\""), "\"6 1\"");
	let changes = source.edit(
		"statics.dm",
		"\tif (/datum/st_twice::f())\n\t\treturn list(ST_DEFAULT + 1, x)",
		"\treturn ST_DEFAULT"
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_defaulted()] [st_default_global()]\""), "\"5 1\"");
	println!("ok: a local const leaves the global of its name as it was when a parameter default reads the global");

	assert_eq!(eval(&mut client, "\"[st_branch(1)] [st_branch(1)]\""), "\"1 2\"");
	let changes = source.edit(
		"statics.dm",
		"\tif (which == 1)\n\t\tvar/static/st_branch_count = 0",
		"\tif (which == 2)\n\t\tvar/static/st_branch_count = 10\n\t\tst_branch_count++\n\t\treturn st_branch_count\n\tif (which == \
		 1)\n\t\tvar/static/st_branch_count = 0"
	);
	assert!(
		changes.deferred.is_empty(),
		"the added branch's static waits for a reboot: {:?}",
		changes.deferred
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_branch(1)] [st_branch(2)]\""),
		"\"3 11\"",
		"the counts of the old branch's static and of the added branch's"
	);
	println!("ok: a branch added above another with a static of the same name leaves the other's value with it");

	let renamed = "\"[st_renamed_root()] [st_renamed()]\"";
	assert_eq!(eval(&mut client, renamed), "\"5 8\"");
	let changes = source.edit(
		"statics.dm",
		"\tvar/static/ST_RENAMED = 7\n\tST_RENAMED++\n\treturn ST_RENAMED",
		"\tvar/static/st_renamed_count = 7\n\tst_renamed_count++\n\treturn st_renamed_count"
	);
	reload(&mut watcher, &changes);
	let changes = source.edit("statics.dm", "ST_RENAMED = 5", "ST_RENAMED = 10");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, renamed), "\"10 8\"");
	println!("ok: a global const changes after a static of its name was renamed");

	assert_eq!(eval(&mut client, "\"[st_seeded()] [st_seeded()]\""), "\"2 3\"");
	let changes = source.edit(
		"statics.dm",
		"\tst_seed++\n\treturn st_seed",
		"\tvar/static/list/st_cache = list(st_seed)\n\tst_seed++\n\treturn \"[st_seed] [st_cache[1]]\""
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_seeded()"), "\"4 3\"");
	println!("ok: a new static's initializer reads an earlier static of its proc");

	assert_eq!(eval(&mut client, "\"[st_gone_root()] [(new /datum/st_gone).count()]\""), "\"5 8\"");
	let changes = source.edit(
		"statics.dm",
		"\n/datum/st_gone/proc/count()\n\tvar/static/ST_GONE = 7\n\tST_GONE++\n\treturn ST_GONE\n",
		""
	);
	reload(&mut watcher, &changes);
	let changes = source.edit("statics.dm", "ST_GONE = 5", "ST_GONE = 10");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_gone_root()"), "10");
	println!("ok: a global const changes after a proc with a static of its name was removed");

	let tick = "(new /datum/st_over).tick()";
	assert_eq!(eval(&mut client, &format!("\"[{tick}] [{tick}]\"")), "\"2 4\"");
	let changes = source.edit_many("statics.dm", &[
		("ST_OVER_STEP = 1", "ST_OVER_STEP = 2"),
		(
			"\n/datum/st_over/tick()\n",
			"\n/datum/st_over/tick()\n\treturn ..()\n\n/datum/st_over/tick()\n"
		)
	]);
	assert!(changes.deferred.is_empty(), "the edit waits for a reboot: {:?}", changes.deferred);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, tick), "7");
	println!("ok: an override added above another that a changed const recompiles keeps the other's static");

	assert_eq!(eval(&mut client, "st_armed(1)"), "2");
	let changes = source.edit(
		"statics.dm",
		"\t\treturn st_arm\n\treturn 0",
		"\t\treturn st_arm\n\tvar/static/list/st_arm_cache = list(st_arm)\n\treturn st_arm_cache[1]"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_armed(0)] [st_armed(1)]\""),
		"\"20 3\"",
		"the new static's value from the global, and the count of the static in the block before it"
	);
	println!("ok: a new static's initializer reads a global when a static of its name is in a block that has ended");

	assert_eq!(eval(&mut client, "st_sown()"), "1");
	let changes = source.edit(
		"statics.dm",
		"\tvar/const/ST_SOWN = 1\n\treturn ST_SOWN",
		"\tvar/const/ST_SOWN = 2\n\tvar/static/list/st_sown_cache = list(ST_SOWN)\n\treturn st_sown_cache"
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_sown()[1]"), "2", "the new static's value from the changed const");
	println!("ok: a new static's initializer reads the new value of a local const that the edit changes");

	let pair = "(new /datum/st_pair).f()";
	assert_eq!(eval(&mut client, &format!("\"[{pair}] [{pair}]\"")), "\"7 9\"");
	let changes = source.edit(
		"statics.dm",
		"\n/datum/st_pair/proc/f()\n",
		"\nvar/st_rolled = rand(1, 2)\n\n/datum/st_pair/proc/f()\n"
	);
	assert!(changes.deferred.is_empty(), "the edit waits for a reboot: {:?}", changes.deferred);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, &format!("\"[{pair}] [st_rolled in list(1, 2)]\"")), "\"11 1\"");
	println!("ok: an added global leaves alone the statics of two overrides with the same name");

	assert_eq!(eval(&mut client, "st_configured()"), "1");
	let changes = source.edit(
		"statics.dm",
		"\treturn isnull(st_config)",
		"\tvar/static/list/st_config_limits = list(st_config.ST_CONFIG_LIMIT)\n\treturn st_config_limits"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "json_encode(st_configured())"),
		"\"[5]\"",
		"the new static's value from a const read through a null static of its proc"
	);
	println!("ok: a new static's initializer reads a const through a typed static of its proc");

	assert_eq!(eval(&mut client, "st_hidden_count()"), "\"2 100\"");
	let changes = source.edit(
		"statics.dm",
		"\tst_hidden++\n\tif (/datum/st_twice::f())\n\t\treturn",
		"\tst_hidden += 2\n\treturn"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_hidden_count()"),
		"\"4 100\"",
		"the static's count and the global of its name"
	);
	println!("ok: a static read beside a global of its name keeps its value when its proc's old code doesn't compile");

	let blocks = "\"[st_blocks(1)] [st_blocks(0)]\"";
	assert_eq!(eval(&mut client, blocks), "\"11 21\"");
	let changes = source.edit_many("statics.dm", &[
		("\t\tst_block++\n", "\t\tst_block += 2\n"),
		("\tif (/datum/st_twice::f())\n\t\treturn st_block", "\treturn st_block")
	]);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, blocks), "\"13 22\"", "the counts of the statics in the two blocks");
	println!("ok: statics of one name in two blocks keep their values when their proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "st_shared_count()"), "\"1 100\"");
	let changes = source.edit(
		"statics.dm",
		"\tif (/datum/st_twice::f())\n\t\treturn \"[st_shared++] [global.st_shared]\"",
		"\treturn \"[st_shared++]\""
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_shared_count()] [st_shared_global()]\""),
		"\"2 100\"",
		"the static's kept count and the global of its name"
	);
	println!("ok: a static read only on lines that also read a global of its name keeps its value when its proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "st_early_count()"), "\"11 100\"");
	let changes = source.edit(
		"statics.dm",
		"\tst_early++\n\tvar/static/st_early = 10\n\tif (/datum/st_twice::f())\n\t\treturn",
		"\tvar/static/st_early = 10\n\tst_early += 2\n\treturn"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_early_count()"),
		"\"13 100\"",
		"the static's count and the global of its name"
	);
	println!("ok: a static read before its declaration keeps its value when its proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "st_spread()"), "2");
	let changes = source.edit_many("statics.dm", &[
		("max(st_spread, 0)) + 1", "max(st_spread, 0)) + 2"),
		("\tif (/datum/st_twice::f())\n\t\treturn st_spread", "\treturn st_spread")
	]);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_spread()"), "4", "the static's count");
	println!("ok: a static read in a call on a later line of its statement keeps its value when its proc's old code doesn't compile");

	let late = "\"[st_late_value()] [st_late_runs] [st_late_global()]\"";
	assert_eq!(eval(&mut client, late), "\"0 1 50\"");
	let changes = source.edit("statics.dm", "\n/proc/st_late_value()\n", "\n\n/proc/st_late_value()\n");
	reload(&mut watcher, &changes);
	let changes = source.edit("statics.dm", "= st_late_seed()\n\treturn 0", "= st_late_seed()\n\treturn st_late");
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, late),
		"\"7 1 50\"",
		"the static's value, the runs of its initializer and the global of its name"
	);
	println!("ok: a static that only its initializer set keeps its value after an edit moved its proc's lines");

	if source.options.byond.is_some_and(|(version, _)| version >= 516) {
		let changes = source.edit(
			"statics.dm",
			"/proc/st_cast()\n\treturn 0",
			"var/datum/st_cast_item/st_cast_global = astype(st_cast_source)\n\n/proc/st_cast()\n\tvar/static/datum/st_cast_item/st_cast_static = \
			 astype(st_cast_source)\n\treturn \"[isnull(st_cast_global)] [isnull(st_cast_static)]\""
		);
		reload(&mut watcher, &changes);
		assert_eq!(
			eval(&mut client, "st_cast()"),
			"\"1 1\"",
			"whether the new global and static are null after casting a value of another type to their declared type"
		);
		println!("ok: a new global's and a new static's `astype()` cast to their declared type");
	}

	assert_eq!(eval(&mut client, "st_receiver_number()"), "0");
	let changes = source.edit(
		"statics.dm",
		"(1)\n\treturn 0",
		"(1)\n\treturn receivers::st_receiver.get_number(st_swap_receiver())"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_receiver_number()"),
		"1",
		"number of the object the static held before the argument replaced it"
	);
	println!("ok: call through `::` static reads receiver before arguments");

	assert_eq!(eval(&mut client, "st_safe_receiver_number()"), "-1");
	let changes = source.edit(
		"statics.dm",
		"(1)\n\treturn -1",
		"(1)\n\treturn receivers?.next::st_receiver.get_number(st_swap_receiver())"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_safe_receiver_number()"),
		"1",
		"number of the object the static after `?.` held before the argument replaced it"
	);
	println!("ok: call through `::` static after `?.` reads receiver before arguments");

	assert_eq!(eval(&mut client, "st_vars_read()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_vars_read()\n\treturn 0",
		"/proc/st_vars_read()\n\treturn vars[\"st_vars_value\"] + global.vars[\"st_vars_value\"] * 10"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_vars_read()"),
		"77",
		"global variable reads through bare `vars` and `global.vars` in a reloaded global proc"
	);
	println!("ok: bare `vars` and `global.vars` in a reloaded global proc read the global `vars` list");

	assert_eq!(eval(&mut client, "st_tally()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_tally()\n\treturn 0",
		&[
			"/proc/st_tally()",
			"st_tallier()::st_tally_value++",
			"st_tallier()::st_tally_value += 2",
			"return \"[st_tally_calls] [/datum/st_tally::st_tally_value]\""
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_tally()"),
		"\"2 3\"",
		"call count for the proc before `::` and updated static value"
	);
	println!("ok: `++` and `+=` on a `::` static evaluate the proc call before `::`");

	assert_eq!(eval(&mut client, "st_doomed()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_doomed()\n\treturn 0",
		&[
			"/proc/st_doomed()",
			"/datum/st_doomed::st_doomed_static = new /datum/st_doomed",
			"/datum/st_doomed::st_doomed_static.st_doomed_inner = new /datum/st_doomed",
			"del /datum/st_doomed::st_doomed_static.st_doomed_inner",
			"del /datum/st_doomed::st_doomed_static",
			"return st_doomed_seen"
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_doomed()"),
		"\"static none \"",
		"places still holding an object during each `Del()` call"
	);
	println!("ok: `del` clears a `::` static and a field through it before `Del()` runs");

	assert_eq!(eval(&mut client, "st_safe_doomed()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_safe_doomed()\n\treturn 0",
		&[
			"/proc/st_safe_doomed()",
			"st_doomed_seen = \"\"",
			"/datum/st_doomed::st_doomed_static = new /datum/st_doomed",
			"/datum/st_doomed::st_doomed_static.st_doomed_inner = new /datum/st_doomed",
			"var/datum/st_doomed/a = new",
			"var/datum/st_doomed/none",
			"del none?.st_doomed_inner",
			"del /datum/st_doomed::st_doomed_static?.st_doomed_inner",
			"del a?.st_doomed_inner::st_doomed_static",
			"return st_doomed_seen"
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_safe_doomed()"),
		"\"static none \"",
		"places still holding an object during each `Del()` call when deleting through `?.`"
	);
	println!("ok: `del` clears a place reached through `?.` before `Del()` runs");

	assert_eq!(eval(&mut client, "st_safe()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_safe()\n\treturn 0",
		&[
			"/proc/st_safe()",
			"var/datum/st_safe/a = new",
			"var/datum/st_safe/none",
			"a.st_safe_next = new",
			"a::st_safe_static = new /datum/st_safe",
			"a?.st_safe_next::st_safe_static.st_safe_x = 1",
			"a?.st_safe_next::st_safe_static.st_safe_x++",
			"a?.st_safe_next::st_safe_static.st_safe_x += 3",
			"none?.st_safe_next::st_safe_static.st_safe_x = 10",
			"return a::st_safe_static.st_safe_x"
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_safe()"),
		"5",
		"field value after `=`, `++`, and `+=` through `?.` and a skipped `null` write"
	);
	println!("ok: safe-chain writes through `?.` update a `::` static's field");

	assert_eq!(eval(&mut client, "st_alone_read()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_alone_read()\n\treturn 0",
		"/proc/st_alone_read()\n\treturn global.st_alone"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_alone_read()] [st_alone_static()]\""),
		"\"1 2\"",
		"the global read by the reloaded proc and the static of its name"
	);
	println!("ok: a reloaded proc reads a global and not a static of its name whose proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "st_read_twice_read()"), "0");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_read_twice_read()\n\treturn 0",
		"/proc/st_read_twice_read()\n\treturn global.st_read_twice"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_read_twice_read()] [st_read_twice_static()]\""),
		"\"1 2\"",
		"the global read by the reloaded proc and the static of its name"
	);
	println!("ok: a reloaded proc reads a global that other code reads beside a static of its name whose proc's old code doesn't compile");

	assert_eq!(eval(&mut client, "\"[st_hidden_global()] [st_hidden_static()]\""), "\"5 8\"");
	let changes = source.edit("statics.dm", "ST_HIDDEN = 5", "ST_HIDDEN = 10");
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "\"[st_hidden_global()] [st_hidden_static()]\""), "\"10 9\"");
	println!("ok: a global const changes beside a static of its name whose proc's old code doesn't compile");

	let built = eval(&mut client, "st_scoped_deref_built()");
	if eval(&mut client, "world.byond_build").parse::<u32>().expect("a build number") < 1668 {
		assert_eq!(built, "7", "`*a::v` in DreamMaker's build before 516.1668");
	}
	let changes = source.edit(
		"statics.dm",
		"/proc/st_scoped_deref()\n\treturn 0",
		&[
			"/proc/st_scoped_deref()",
			"var/datum/st_scoped/a = new",
			"a.st_scoped_pointer = &st_scoped_target",
			"try",
			"\treturn *a::st_scoped_pointer",
			"catch",
			"\treturn \"error\""
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_scoped_deref()"),
		built,
		"`*a::v` reloaded and in DreamMaker's build"
	);
	println!("ok: `*` on a non-static `::` variable reads what DreamMaker's build reads");

	let built = eval(&mut client, "st_scoped_update_built()");
	assert_eq!(built, "\"5 11 5 11 12 17 3 4 5 5\"", "values after updates in DreamMaker's build");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_scoped_update()\n\treturn 0",
		&[
			"/proc/st_scoped_update()",
			"var/datum/st_scoped/a = new",
			"var/datum/st_scoped/b = new",
			"a.st_scoped_y = 10",
			". = \"[a::st_scoped_y]\"",
			"a::st_scoped_y++",
			". += \" [a.st_scoped_y] [a::st_scoped_y]\"",
			"var/r = a::st_scoped_y++",
			". += \" [r] [a.st_scoped_y]\"",
			"a::st_scoped_y += 5",
			". += \" [a.st_scoped_y]\"",
			"a.st_scoped_y = 0",
			"a::st_scoped_y ||= 3",
			". += \" [a.st_scoped_y]\"",
			"b.st_scoped_next = a",
			"b?.st_scoped_next::st_scoped_y++",
			". += \" [a.st_scoped_y] [b.st_scoped_y]\"",
			"var/datum/st_scoped/c = new",
			". += \" [c.st_scoped_y]\""
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_scoped_update()"),
		built,
		"values after updates, reloaded and in DreamMaker's build"
	);
	println!("ok: `++`, `+=`, and `||=` on a non-static `::` variable update the object's own variable");

	let built = eval(&mut client, "st_scoped_calls_built()");
	assert!(built.contains("cleared"), "the place seen by `Del()` in DreamMaker's build, got {built}");
	let changes = source.edit(
		"statics.dm",
		"/proc/st_scoped_calls()\n\treturn 0",
		&[
			"/proc/st_scoped_calls()",
			"var/datum/st_scoped/a = new",
			"a.st_scoped_next = new",
			"a.st_scoped_next.st_scoped_next = new",
			"var/datum/st_scoped/c = a.st_scoped_next.st_scoped_next",
			"var/datum/st_scoped/none",
			"st_scoped_steps = 0",
			"a?.st_scoped_step().st_scoped_step()?.st_scoped_y = 1",
			". = \"[a.st_scoped_y] [c.st_scoped_y]\"",
			"a?.st_scoped_step().st_scoped_step()?.st_scoped_y++",
			"a?.st_scoped_step().st_scoped_step()?.st_scoped_y += 3",
			". += \" [c.st_scoped_y]\"",
			"a?.st_scoped_step().st_scoped_step()?.st_scoped_y -= 2",
			"none?.st_scoped_step().st_scoped_step()?.st_scoped_y = 9",
			". += \" [c.st_scoped_y] [a.st_scoped_y] [a.st_scoped_next.st_scoped_y] [st_scoped_steps]\"",
			"c.st_scoped_doomed = new",
			"st_scoped_holder = c",
			"del a?.st_scoped_step().st_scoped_step()?.st_scoped_doomed",
			". += \" [st_scoped_seen] [st_scoped_steps]\""
		]
		.join("\n\t")
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "st_scoped_calls()"),
		built,
		"values, call count, and the place seen by `Del()` through a `?.` segment with two calls, reloaded and in DreamMaker's build"
	);
	println!("ok: writes and `del` through a `?.` segment with two calls reach the object and clear the place");

	let seq_before: i32 = eval(&mut client, "st_seq").parse().expect("st_seq");
	assert_eq!(seq_before, 7, "initial unread computed statics ran once");

	let changes = source.edit(
		"statics.dm",
		"/proc/st_macro_unread(which)\n\tST_MACRO_PAIR\n\treturn 0",
		"/proc/st_macro_unread(which)\n\tif (which == 1)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac\n\tif (which == \
		 2)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac\n\treturn 0"
	);
	reload(&mut watcher, &changes);
	assert_eq!(eval(&mut client, "st_seq"), "7", "macro statics did not re-run");
	let mac1: i32 = eval(&mut client, "st_macro_unread(1)").parse().expect("mac1");
	let mac2: i32 = eval(&mut client, "st_macro_unread(2)").parse().expect("mac2");
	assert_eq!((mac1, mac2), (1, 2), "two unread macro statics on one line kept distinct slots");
	println!("ok: two unread computed statics sharing a name and source line via a macro keep their slots");

	let changes = source.edit(
		"statics.dm",
		"/proc/st_macro_unread(which)\n\tif (which == 1)",
		"/proc/st_macro_unread(which)\n\tif (which == 3)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac\n\tif (which == 1)"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_macro_unread(1)] [st_macro_unread(2)] [st_macro_unread(3)] [st_seq]\""),
		"\"1 2 8 8\"",
		"surviving macro statics keep their values when a new branch is inserted above"
	);
	println!("ok: inserting a same-named static block above surviving unread blocks keeps their slots");

	let saved = source.text("statics.dm");
	let bad = source.edit_many("statics.dm", &[
		(
			"/proc/st_macro_unread(which)\n\tif (which == 3)",
			"/proc/st_macro_unread(which)\n\tif (which == 4)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac\n\tif (which == 3)"
		),
		(
			"/proc/st_ident_a()\n\tvar/static/st_ident = st_next_seq()\n\treturn 0",
			"/proc/st_ident_a()\n\tvar/static/st_ident = st_next_seq()\n\treturn 99"
		)
	]);
	let Request::HotReload(mut bad_req) = reload_request(&bad) else {
		unreachable!()
	};
	let macro_pos = bad_req
		.plan
		.reloads
		.iter()
		.position(|r| r.proc.path.ends_with("/st_macro_unread"))
		.expect("st_macro_unread reload");
	bad_req.plan.reloads.swap(0, macro_pos);
	let other_pos = bad_req
		.plan
		.reloads
		.iter()
		.position(|r| r.proc.path.ends_with("/st_ident_a"))
		.expect("st_ident_a reload");
	assert!(other_pos > 0);
	bad_req.plan.reloads[other_pos].proc.path = "/proc/no_such_proc_for_statics_test".to_owned();
	let bad_result = expect_reload_result(watcher.request(Request::HotReload(bad_req)));
	assert!(!bad_result.applied, "bad reload should be refused");
	std::fs::write(source.dir.join("statics.dm"), saved).unwrap();
	source.snapshot = Some(bad.before);
	let changes = source.edit(
		"statics.dm",
		"\tif (which == 2)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac",
		"\tif (which == 2)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac + 10"
	);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_macro_unread(1)] [st_macro_unread(2)] [st_macro_unread(3)] [st_seq]\""),
		"\"1 12 8 8\"",
		"a refused reload after staging a static renumbering left static ownership intact"
	);
	println!("ok: a refused reload leaves static ownership untouched");

	let changes = source.edit_many("statics.dm", &[
		(
			"/proc/st_ident_a()\n\tvar/static/st_ident = st_next_seq()\n\treturn 0",
			"/proc/st_ident_a()\n\tvar/static/st_ident = st_next_seq()\n\treturn st_ident"
		),
		(
			"/proc/st_ident_b()\n\tvar/static/st_ident = st_next_seq()\n\treturn 0",
			"/proc/st_ident_b()\n\tvar/static/st_ident = st_next_seq()\n\treturn st_ident"
		),
		(
			"/datum/st_ident_ov/proc/get()\n\tvar/static/st_ident = st_next_seq()\n\treturn 0",
			"/datum/st_ident_ov/proc/get()\n\tvar/static/st_ident = st_next_seq()\n\treturn \"[st_ident]\""
		),
		(
			"/datum/st_ident_ov/get()\n\tvar/static/st_ident = st_next_seq()\n\treturn ..()",
			"/datum/st_ident_ov/get()\n\tvar/static/st_ident = st_next_seq()\n\treturn \"[..()] [st_ident]\""
		)
	]);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_ident_a()] [st_ident_b()] [(new /datum/st_ident_ov).get()] [st_seq]\""),
		"\"3 4 5 6 8\"",
		"identical unread initializers across procs and overrides kept distinct slots"
	);
	println!("ok: identical unread initializers across procs and overrides keep distinct slots");

	let changes = source.edit_many("statics.dm", &[
		("\n/proc/st_ident_a()\n", "\n\n\n/proc/st_ident_a()\n"),
		(
			"\n/datum/st_ident_ov/get()\n",
			"\n/datum/st_ident_ov/get()\n\treturn \"[..()] top\"\n\n/datum/st_ident_ov/get()\n"
		)
	]);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(&mut client, "\"[st_ident_a()] [(new /datum/st_ident_ov).get()] [st_seq]\""),
		"\"3 5 top 6 8\"",
		"moving a proc and inserting an override preserves existing static slots"
	);
	println!("ok: moved procs and inserted overrides preserve existing static slots");

	assert_eq!(eval(&mut client, "st_five"), "100");
	assert_eq!(eval(&mut client, "/datum/st_five::st_five"), "200");
	assert_eq!(eval(&mut client, "(new /datum/st_five).with_param(400)"), "400");
	let changes = source.edit_many("statics.dm", &[
		(
			"/datum/st_five/proc/with_const()\n\tvar/const/st_five = 300\n\treturn 0",
			"/datum/st_five/proc/with_const()\n\tvar/const/st_five = 300\n\treturn st_five"
		),
		(
			"/datum/st_five/proc/with_static()\n\tvar/static/st_five = st_next_seq()\n\treturn 0",
			"/datum/st_five/proc/with_static()\n\tvar/static/st_five = st_next_seq()\n\treturn st_five"
		)
	]);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(
			&mut client,
			"\"[st_five] [/datum/st_five::st_five] [(new /datum/st_five).with_param(400)] [(new /datum/st_five).with_const()] [(new \
			 /datum/st_five).with_static()] [st_seq]\""
		),
		"\"100 200 400 300 7 8\"",
		"root global, type static, parameter, local const, and proc static sharing a name stay disjoint"
	);
	println!("ok: root global, type static, parameter, local const, and proc static sharing a name stay distinct");

	assert_eq!(eval(&mut client, "st_add_total()"), "2");
	watcher.send(Request::Disconnect);
	watcher.wait_closed();
	let mut watcher = _world.connect_watcher();
	watcher.send(Request::BuiltStatics(built_statics));
	watcher.send(Request::SourceGlobals(auxtools_cli::reload::source_globals(
		source.snapshot.as_ref().unwrap()
	)));
	let changes = source.edit_many("statics.dm", &[
		(
			"/proc/st_add_total()\n\tvar/static/st_total = 0\n\tst_total++\n\treturn st_total",
			"/proc/st_add_total()\n\tvar/static/st_total = 0\n\tst_total += 10\n\treturn st_total"
		),
		(
			"\tif (which == 3)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac",
			"\tif (which == 3)\n\t\tvar/static/st_mac = st_next_seq()\n\t\treturn st_mac + 100"
		)
	]);
	reload(&mut watcher, &changes);
	assert_eq!(
		eval(
			&mut client,
			"\"[st_add_total()] [st_total] [st_macro_unread(1)] [st_macro_unread(2)] [st_macro_unread(3)] [st_seq]\""
		),
		"\"12 1 1 12 108 8\"",
		"a second hot-reload client sending BuiltStatics kept earlier reload-added statics and their values"
	);
	println!("ok: a second hot-reload client sending BuiltStatics preserves reload-added statics");

	eval(&mut client, "request_reboot()");
	client.wait_closed();
	watcher.wait_closed();
	source.restore();
	let mut watcher = _world.connect_watcher_before_start();
	let mut built_statics = auxtools_cli::reload::built_statics(source.snapshot.as_ref().unwrap());
	let mut forced_unresolved = false;
	for entry in &mut built_statics.names {
		if entry.name == "st_def_lit" {
			for slot in &mut entry.slots {
				slot.literal = Some(BuiltStaticValue::Number(999.0f32.to_bits()));
				forced_unresolved = true;
			}
		}
	}
	assert!(forced_unresolved, "expected st_def_lit in BuiltStatics manifest");
	watcher.send(Request::BuiltStatics(built_statics));
	watcher.send(Request::SourceGlobals(auxtools_cli::reload::source_globals(
		source.snapshot.as_ref().unwrap()
	)));

	let deferred1 = source.edit_many("statics.dm", &[
		("/proc/st_def_icon()\n\treturn null", "/proc/st_def_icon()\n\treturn 'lamp_edited.dmi'"),
		(
			"/proc/st_def_target(which)\n\tif (which == 1)\n\t\tvar/static/st_def_val = st_def_seed()\n\t\treturn 0",
			"/proc/st_def_target(which)\n\tif (which == 2)\n\t\tvar/static/st_def_val = st_def_seed() + 100\n\t\treturn st_def_val\n\tif (which == \
			 1)\n\t\tvar/static/st_def_val = st_def_seed() + 10\n\t\treturn 0"
		),
		(
			"/proc/st_def_rep()\n\tvar/static/st_def_lit = 40\n\treturn 0",
			"/proc/st_def_rep()\n\tvar/static/st_def_lit = 40\n\tvar/static/st_def_dep = st_def_lit + st_def_seed()\n\treturn \"[st_def_lit] \
			 [st_def_dep]\""
		)
	]);
	let raw_req1 = auxtools_cli::reload::request(
		&deferred1.changes,
		&deferred1.before,
		auxtools_cli::reload::shadowing_procs(&deferred1.before),
		deferred1.after.clone(),
		true
	);
	assert!(
		raw_req1.plan.reloads.iter().any(|r| {
			r.proc.path == "/st_def_rep" && r.statics.iter().any(|s| s.name == "st_def_lit") && r.statics.iter().any(|s| s.name == "st_def_dep")
		}),
		"expected st_def_rep reload to carry both st_def_lit and st_def_dep: {:?}",
		raw_req1.plan.reloads
	);
	assert!(
		raw_req1
			.global_init
			.as_ref()
			.is_some_and(|init| init.owners.iter().flatten().any(|o| o.proc.path == "/st_def_rep")),
		"expected global_init to include st_def_rep's dependent initializer"
	);
	let req1 = Request::HotReload(Box::new(raw_req1));
	let res1 = expect_reload_result(watcher.request(req1));
	assert!(res1.applied, "first deferred reload failed: {:?}", res1);
	assert!(
		res1.warnings.iter().any(|w| w.contains("deferred until world/New")),
		"expected first reload to defer: {:?}",
		res1.warnings
	);
	assert!(
		!res1.warnings.iter().any(|w| w.contains("reboot will use the build's")),
		"first early global init failed: {:?}",
		res1.warnings
	);

	let deferred2 = source.edit(
		"statics.dm",
		"\tif (which == 1)\n\t\tvar/static/st_def_val = st_def_seed() + 10\n\t\treturn 0",
		"\tif (which == 1)\n\t\tvar/static/st_def_val = st_def_seed() + 20\n\t\treturn st_def_val"
	);
	let req2 = Request::HotReload(Box::new(auxtools_cli::reload::request(
		&deferred2.changes,
		&deferred2.before,
		auxtools_cli::reload::shadowing_procs(&deferred2.before),
		deferred2.after.clone(),
		true
	)));
	let res2 = expect_reload_result(watcher.request(req2));
	assert!(res2.applied, "second deferred reload failed: {:?}", res2);
	assert!(
		res2.warnings.iter().any(|w| w.contains("queued behind an earlier reload")),
		"expected second reload to queue: {:?}",
		res2.warnings
	);
	assert!(
		!res2.warnings.iter().any(|w| w.contains("reboot will use the build's")),
		"second early global init failed: {:?}",
		res2.warnings
	);

	let mut client = _world.connect();
	wait_for_world_new(&mut client);
	assert_eq!(
		eval(
			&mut client,
			"\"[st_def_target(1)] [st_def_target(2)] [st_def_rep()] [st_def_runs] [st_five]\""
		),
		"\"27 107 40 47 3 100\"",
		"two deferred reloads before world/New kept staged static ownership, replaceable literals, and globals"
	);
	println!("ok: two deferred reloads before world/New resolve early initializers and preserve globals");

	eval(&mut client, "request_reboot()");
	client.wait_closed();
	watcher.wait_closed();
	source.restore();
	let mut watcher = _world.connect_watcher_before_start();
	watcher.send(Request::BuiltStatics(auxtools_cli::reload::built_statics(
		source.snapshot.as_ref().unwrap()
	)));
	watcher.send(Request::SourceGlobals(auxtools_cli::reload::source_globals(
		source.snapshot.as_ref().unwrap()
	)));

	let ov_reboot = source.edit(
		"statics.dm",
		"/datum/st_ov_reboot/get()\n\tvar/static/st_ov = st_ov_next() + 20\n\treturn \"[..()] [st_ov]\"",
		"/datum/st_ov_reboot/get()\n\tvar/static/st_ov = st_ov_next() + 100\n\treturn \"[..()] \
		 [st_ov]\"\n\n/datum/st_ov_reboot/get()\n\tvar/static/st_ov = st_ov_next() + 200\n\treturn \"[..()] \
		 [st_ov]\"\n\n/datum/st_ov_reboot/get()\n\tvar/static/st_ov = st_ov_next() + 20\n\treturn \"[..()] [st_ov]\""
	);
	let inserted_ids: Vec<u32> = ov_reboot
		.changes
		.plan
		.new_procs
		.iter()
		.filter(|p| p.code.proc.path == "/datum/st_ov_reboot/get")
		.map(|p| p.code.proc.override_id)
		.collect();
	assert_eq!(inserted_ids, vec![1, 2], "two new overrides must insert ahead of the surviving override");
	assert!(
		!ov_reboot.changes.plan.reloads.iter().any(|p| p.proc.path == "/datum/st_ov_reboot/get"),
		"surviving override must shift unchanged instead of pairing with a new override: {:?}",
		ov_reboot.changes.plan.reloads
	);
	let ov_req = Request::HotReload(Box::new(auxtools_cli::reload::request(
		&ov_reboot.changes,
		&ov_reboot.before,
		auxtools_cli::reload::shadowing_procs(&ov_reboot.before),
		ov_reboot.after.clone(),
		true
	)));
	let ov_res = expect_reload_result(watcher.request(ov_req));
	assert!(ov_res.applied, "override reboot reload failed: {:?}", ov_res);
	assert!(
		!ov_res.warnings.iter().any(|w| w.contains("reboot will use the build's")),
		"override reboot global init failed: {:?}",
		ov_res.warnings
	);

	let mut client = _world.connect();
	wait_for_world_new(&mut client);
	assert_eq!(
		eval(&mut client, "(new /datum/st_ov_reboot).get()"),
		"\"1 102 203 24\"",
		"two inserted overrides with same-named computed statics stayed distinct from each other and from the shifted survivor on reboot"
	);
	println!("ok: two inserted overrides with same-named computed statics stay distinct from the shifted survivor on reboot");
}

fn declared_references(client: &mut Client, path: &str) -> (u32, u32) {
	let answer = eval(client, &format!("#declared-refs {}", path));
	let parsed = answer
		.strip_prefix("table ")
		.and_then(|rest| rest.strip_suffix(" references"))
		.and_then(|rest| rest.split_once(": "))
		.and_then(|(table, references)| Some((table.parse().ok()?, references.parse().ok()?)));
	parsed.unwrap_or_else(|| panic!("expected the declared vars of {} and their references, got {}", path, answer))
}

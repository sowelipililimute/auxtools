use serde_json::{json, Value};
use test_support::cli;

use crate::{
	groups::{
		logpoints::logged,
		reloading::{copy_of_the_world, edit}
	},
	ok,
	world::World
};

fn address(text: &Value) -> u128 {
	let text = text.as_str().unwrap_or_else(|| panic!("{} isn't an address", text));
	u128::from_str_radix(text.strip_prefix("0x").unwrap(), 16).unwrap()
}

fn hex(address: u128) -> String {
	format!("0x{:020X}", address)
}

const CODE: u128 = !0xFFFF;

fn disassemble(world: &mut World, reference: u128, shift: i64, count: i64) -> Vec<Value> {
	let answer = world.request(
		"disassemble",
		json!({ "memoryReference": hex(reference), "instructionOffset": shift, "instructionCount": count, "resolveSymbols": true })
	);
	answer["instructions"].as_array().unwrap().clone()
}

fn is_code(instruction: &Value) -> bool {
	instruction["presentationHint"] != "invalid"
}

fn listing(world: &mut World, reference: u128) -> Vec<Value> {
	disassemble(world, reference & CODE, 0, 1000).into_iter().filter(is_code).collect()
}

fn texts(listing: &[Value]) -> Vec<String> {
	listing.iter().map(|i| i["instruction"].as_str().unwrap().to_owned()).collect()
}

fn break_at(world: &mut World, addresses: &[u128]) -> Vec<Value> {
	let breakpoints: Vec<Value> = addresses.iter().map(|&a| json!({ "instructionReference": hex(a) })).collect();
	let set = world.request("setInstructionBreakpoints", json!({ "breakpoints": breakpoints }));
	set["breakpoints"].as_array().unwrap().clone()
}

fn find(listing: &[Value], text: &str) -> u128 {
	let found = listing.iter().find(|i| i["instruction"] == text);
	address(&found.unwrap_or_else(|| panic!("no {} in {:?}", text, texts(listing)))["address"])
}

fn step_by(world: &mut World, command: &str, granularity: &str) -> (String, u128) {
	let thread = world.thread;
	world.request(command, json!({ "threadId": thread, "granularity": granularity }));
	let stop = world.stop();
	assert_eq!(stop.reason, "step");
	(stop.proc, frame_address(world))
}

fn frame_address(world: &mut World) -> u128 {
	let frame = world.top_frame();
	address(&frame["instructionPointerReference"])
}

pub fn run() {
	let mut world = World::start();
	let at = world.marks.clone();

	world.run_to("middle", "/leaf", "leaf_1");
	let frame = world.top_frame();
	let here = address(&frame["instructionPointerReference"]);
	let one = disassemble(&mut world, here, 0, 1);
	assert_eq!(one.len(), 1, "{:?}", one);
	assert_eq!(address(&one[0]["address"]), here);
	assert_eq!(one[0]["line"], at.line("leaf_1"));
	assert_eq!(one[0]["location"]["path"], frame["source"]["path"]);
	assert_eq!(one[0]["symbol"], "/leaf");
	ok("frame instruction disassembly and source location");

	world.request("auxtoolsProfile", json!({ "action": "start" }));
	assert_eq!(
		world.refused("auxtoolsProfile", json!({ "action": "start" })),
		"another profile is already running"
	);
	let evaluated = world.request("evaluate", json!({ "expression": "middle(1)", "context": "repl" }));
	assert_eq!(evaluated["result"], "14");
	let report = world.request("auxtoolsProfile", json!({ "action": "stop" }));
	let page = report["html"].as_str().unwrap();
	assert!(
		report["procs"] == 2
			&& report["instructions"].as_u64().unwrap() > 20
			&& page.contains("<title>Instruction timing</title>")
			&& page.contains(r#""proc":"/middle""#)
			&& page.contains(r#""source":"var/y = x + 1 // @leaf_1""#),
		"unexpected profile report: {}",
		report
	);
	assert_eq!(
		world.refused("auxtoolsProfile", json!({ "action": "start", "procs": ["/nothing_called_this"] })),
		"the world has no proc /nothing_called_this"
	);
	assert_eq!(
		world.refused("auxtoolsProfile", json!({ "action": "pause" })),
		"unknown profile action 'pause': expected start or stop"
	);
	ok("profile report");

	let window = disassemble(&mut world, here, -100, 300);
	assert_eq!(window.len(), 300);
	let addresses: Vec<u128> = window.iter().map(|i| address(&i["address"])).collect();
	assert!(
		addresses.windows(2).all(|pair| pair[0] < pair[1]),
		"addresses out of order: {:?}",
		addresses
	);
	assert!(addresses.contains(&here));
	let code: Vec<usize> = (0..window.len()).filter(|&i| is_code(&window[i])).collect();
	let (first, last) = (code[0], *code.last().unwrap());
	assert!(first > 0 && last < window.len() - 1, "no room before and after leaf()");
	assert_eq!(code.len(), last - first + 1, "something that isn't code in the middle of leaf()");
	assert_eq!(address(&window[first]["address"]), here & CODE, "leaf()'s code doesn't start at offset 0");
	assert!(window[..first]
		.iter()
		.chain(&window[last + 1..])
		.all(|i| i["instruction"] == "" && i["instructionBytes"].is_null()));
	ok("padded disassembly window");

	for pair in window[first..=last + 1].windows(2) {
		let words = pair[0]["instructionBytes"].as_str().unwrap().split(' ').count() as u128;
		assert_eq!(
			address(&pair[0]["address"]) + words,
			address(&pair[1]["address"]),
			"{} and {}",
			pair[0],
			pair[1]
		);
	}
	ok("word-based instruction addresses");

	let from_start = disassemble(&mut world, here & CODE, 0, 5);
	let from_third = disassemble(&mut world, address(&from_start[2]["address"]), -2, 5);
	assert_eq!(from_start, from_third);
	let wide = window[first..=last]
		.iter()
		.find(|i| i["instructionBytes"].as_str().unwrap().contains(' '))
		.unwrap();
	let inside = disassemble(&mut world, address(&wide["address"]) + 1, 0, 1);
	assert_eq!(&inside[0], wide);
	ok("instruction reference normalization");

	let leaf = listing(&mut world, here);
	let texts = texts(&leaf);
	let lines: Vec<u64> = leaf.iter().filter_map(|i| i["line"].as_u64()).collect();
	assert!(texts[0].starts_with("DbgFile"), "{:?}", texts);
	assert!(texts.iter().any(|t| *t == format!("DbgLine {}", at.line("leaf_1"))), "{:?}", texts);
	assert!(texts.iter().any(|t| *t == format!("DbgLine {}", at.line("leaf_2"))), "{:?}", texts);
	assert!(texts.iter().any(|t| t.starts_with("Ret")), "{:?}", texts);
	assert_eq!(texts.last().unwrap(), "End", "{:?}", texts);
	assert!(
		lines.windows(2).all(|pair| pair[0] <= pair[1]) && lines.len() == leaf.len(),
		"{:?}",
		lines
	);
	ok("proc disassembly and debug lines");
	world.resume_through("middle");

	instruction_breakpoints(&mut world, &leaf);
	instruction_steps(&mut world);
	world.end();
	old_code();
}

fn instruction_breakpoints(world: &mut World, leaf: &[Value]) {
	let at = world.marks.clone();
	let mul = find(leaf, "Mul");
	let set = break_at(world, &[mul]);
	assert_eq!(set[0]["verified"], true, "{}", set[0]);
	assert_eq!(address(&set[0]["instructionReference"]), mul);
	assert_eq!(set[0]["line"], at.line("leaf_2"));
	let id = set[0]["id"].as_u64().unwrap();
	world.run("middle");
	let stop = world.stop();
	assert_eq!(
		(stop.reason.as_str(), stop.proc.as_str(), stop.line),
		("instruction breakpoint", "/leaf", at.line("leaf_2"))
	);
	assert_eq!(stop.hit, [id]);
	assert_eq!(frame_address(world), mul);
	assert_eq!(world.eval("y"), "4");
	ok("instruction breakpoint stop and ID");
	world.resume();
	world.stopped("instruction breakpoint");
	break_at(world, &[]);
	world.resume_through("middle");
	ok("instruction breakpoint removal");

	let wide = leaf.iter().find(|i| i["instructionBytes"].as_str().unwrap().contains(' ')).unwrap();
	let wide = address(&wide["address"]);
	let past = break_at(world, &[(mul & CODE) + 0xFFF0]);
	assert_eq!(past[0]["verified"], false, "{}", past[0]);
	let set = break_at(world, &[wide + 1, wide]);
	assert_eq!(set[0]["verified"], false, "{}", set[0]);
	let why = set[0]["message"].as_str().unwrap();
	assert!(why.contains("is inside an instruction in") && why.contains(&hex(wide)), "{}", why);
	assert_eq!(set[1]["verified"], true, "{}", set[1]);
	world.run("middle");
	let stop = world.stop();
	assert_eq!((stop.proc.as_str(), stop.hit.len()), ("/leaf", 1));
	world.resume();
	world.stopped("instruction breakpoint");
	break_at(world, &[]);
	world.resume_through("middle");
	ok("invalid instruction boundary rejection");

	let line_2 = leaf
		.iter()
		.position(|i| i["instruction"] == format!("DbgLine {}", at.line("leaf_2")))
		.unwrap();
	let after = address(&leaf[line_2 + 1]["address"]);
	world.break_on(&["leaf_2"]);
	let by_address = break_at(world, &[after])[0]["id"].as_u64().unwrap();
	world.run("middle");
	let stop = world.stop();
	assert_eq!(stop.reason, "breakpoint");
	assert_eq!(stop.hit.len(), 2, "{:?}", stop.hit);
	assert!(stop.hit.contains(&by_address));
	assert_eq!(frame_address(world), after);
	break_at(world, &[]);
	world.resume();
	world.stop_on("breakpoint", "/leaf", "leaf_2");
	world.break_on(&[]);
	world.resume_through("middle");
	ok("independent line and instruction breakpoints");

	let (file, line) = at.place("leaf_2");
	world.set_breakpoints(&file, json!([{ "line": line, "logMessage": "y is {y}" }]));
	let by_address = break_at(world, &[after])[0]["id"].as_u64().unwrap();
	let from = world.outputs.len();
	world.run("middle");
	let stop = world.stop();
	assert_eq!((stop.reason.as_str(), &stop.hit), ("instruction breakpoint", &vec![by_address]));
	assert_eq!(logged(world, from, 1), ["y is 4\n"]);
	break_at(world, &[]);
	world.resume_through("middle");
	assert_eq!(logged(world, from, 2), ["y is 4\n", "y is 9\n"]);
	world.set_breakpoints(&file, json!([]));
	ok("logpoint on an instruction breakpoint's instruction");

	world.run_to("recurse", "/recurse", "recurse_1");
	let paused = frame_address(world);
	let recurse = listing(world, paused);
	let call = recurse
		.iter()
		.find(|i| i["instruction"].as_str().unwrap().starts_with("CallGlob") && i["instruction"].as_str().unwrap().contains("recurse"))
		.unwrap_or_else(|| panic!("no call of /recurse in {:?}", texts(&recurse)));
	let call = address(&call["address"]);
	break_at(world, &[call]);
	for depth in ["3", "2", "1"] {
		world.resume();
		let stop = world.stop();
		assert_eq!((stop.reason.as_str(), stop.proc.as_str()), ("instruction breakpoint", "/recurse"));
		assert_eq!((world.argument("depth"), frame_address(world)), (depth.to_owned(), call));
	}
	break_at(world, &[]);
	world.resume_through("recurse");
	ok("instruction breakpoint on a recursive call");

	let set = world.request(
		"setInstructionBreakpoints",
		json!({ "breakpoints": [{ "instructionReference": hex(mul), "condition": "x == 8", "hitCondition": "2" }] })
	);
	assert_eq!(set["breakpoints"][0]["verified"], true, "{}", set);
	let worlds = world.count("dap: world/New");
	world.run("reboot");
	world.wait_count("dap: world/New", worlds + 1);
	world.wait_output("Reconnected to the world");
	world.run("middle");
	world.finish("middle");
	assert!(!world.has_event("stopped"), "it stopped at the first hit");
	world.run("middle");
	world.stopped("instruction breakpoint");
	assert_eq!((world.eval("x"), frame_address(world)), ("8".to_owned(), mul));
	break_at(world, &[]);
	world.resume_through("middle");
	ok("instruction conditions, counts and reboot restoration");
}

fn old_code() {
	let dir = copy_of_the_world("bytecode");
	let mut world = World::launch_in(dir.to_path_buf(), json!({ "hotReload": true }));
	world.catch_runtimes(false);
	world.configure();
	world.wait_output("Hot reload active");

	world.run_to("middle", "/leaf", "leaf_1");
	let paused = frame_address(&mut world);
	let before = listing(&mut world, paused);
	edit(
		&mut world,
		"stepping.dm",
		"\tvar/y = x + 1 // @leaf_1\n",
		"\tvar/y = x + 1 // @leaf_1\n\tvar/extra = 5 // @leaf_extra\n\ty += extra\n"
	);
	let extra = format!("DbgLine {}", world.marks.line("leaf_2"));

	let frame = world.top_frame();
	assert_eq!(frame["name"], "/leaf (old code)");
	let here = address(&frame["instructionPointerReference"]);
	assert_ne!(here & (0xFFFF_FFFFu128 << 16), 0, "an old code's address is the proc's");
	let old = listing(&mut world, here);
	assert_eq!(
		old,
		before
			.iter()
			.map(|i| {
				let mut i = i.clone();
				i["address"] = hex(address(&i["address"]) - (address(&before[0]["address"]) & CODE) + (here & CODE)).into();
				i["symbol"] = "/leaf (old code)".into();
				i["location"] = Value::Null;
				i
			})
			.collect::<Vec<_>>()
	);
	assert!(!texts(&old).contains(&extra));
	let one = disassemble(&mut world, here, 0, 1);
	assert_eq!(one[0]["line"], frame["line"]);
	let now = listing(&mut world, here & (0xFFFF_FFFFu128 << 48));
	assert!(texts(&now).contains(&extra), "{:?}", texts(&now));
	ok("current and pre-reload disassembly");

	world.resume_through("middle");
	let mul = find(&now, "Mul");
	let set = break_at(&mut world, &[mul]);
	assert_eq!(set[0]["verified"], true, "{}", set[0]);
	let id = set[0]["id"].as_u64().unwrap();
	edit(&mut world, "stepping.dm", "\ty += extra\n", "\ty += extra\n\textra = 0\n");
	let moved = find(&listing(&mut world, mul), "Mul");
	assert_ne!(moved, mul, "the reload didn't move the Mul");
	let event = world.event("breakpoint");
	let changed = &event["body"]["breakpoint"];
	assert_eq!(
		(changed["id"].as_u64(), address(&changed["instructionReference"])),
		(Some(id), moved),
		"{}",
		event
	);
	world.run("middle");
	let stop = world.stop();
	assert_eq!(
		(stop.reason.as_str(), stop.proc.as_str(), &stop.hit),
		("instruction breakpoint", "/leaf", &vec![id])
	);
	assert_eq!(frame_address(&mut world), moved);
	world.resume();
	world.stopped("instruction breakpoint");
	world.resume_through("middle");
	ok("instruction breakpoint moved by a reload");

	let set = world.request(
		"setInstructionBreakpoints",
		json!({ "breakpoints": [{ "instructionReference": hex(mul), "condition": "x > 3" }] })
	);
	let edited = &set["breakpoints"][0];
	assert_eq!(
		(&edited["verified"], edited["id"].as_u64(), address(&edited["instructionReference"])),
		(&json!(true), Some(id), moved),
		"{}",
		edited
	);
	world.run("middle");
	let stop = world.stop();
	assert_eq!(
		(stop.reason.as_str(), &stop.hit, frame_address(&mut world), world.eval("x")),
		("instruction breakpoint", &vec![id], moved, "18".to_owned())
	);
	world.resume_through("middle");
	ok("condition edit of a moved instruction breakpoint");

	let after = listing(&mut world, moved);
	let ret = address(&after[after.iter().position(|i| address(&i["address"]) == moved).unwrap() + 1]["address"]);
	let set = break_at(&mut world, &[mul, ret]);
	assert_eq!(address(&set[0]["instructionReference"]), moved, "{}", set[0]);
	assert_eq!(set[1]["verified"], true, "{}", set[1]);
	let by_ret = set[1]["id"].as_u64().unwrap();
	world.run("middle");
	let stop = world.stop();
	assert_eq!(frame_address(&mut world), moved);
	assert_eq!((stop.reason.as_str(), &stop.hit), ("instruction breakpoint", &vec![id]));
	world.resume();
	let stop = world.stop();
	assert_eq!(
		(stop.reason.as_str(), &stop.hit, frame_address(&mut world)),
		("instruction breakpoint", &vec![by_ret], ret)
	);
	break_at(&mut world, &[]);
	world.resume_through("middle");
	ok("moved instruction breakpoint kept when another is added");

	let zero = |world: &World| format!("DbgLine {}", world.marks.line_starting("stepping.dm", "\textra = 0"));
	let after = |listing: &[Value], text: &str| {
		let line = find(listing, text);
		address(&listing[listing.iter().position(|i| address(&i["address"]) == line).unwrap() + 1]["address"])
	};
	let leaf = listing(&mut world, moved);
	let (first, second) = (
		after(&leaf, &zero(&world)),
		after(&leaf, &format!("DbgLine {}", world.marks.line("leaf_2")))
	);
	let breakpoints = [(first, "x == 3"), (second, "x == 18")];
	let send = |world: &mut World, order: [usize; 2]| {
		let wanted = order.map(|i| json!({ "instructionReference": hex(breakpoints[i].0), "condition": breakpoints[i].1 }));
		let set = world.request("setInstructionBreakpoints", json!({ "breakpoints": wanted }));
		let set = set["breakpoints"].as_array().unwrap().clone();
		set.iter()
			.map(|b| (b["id"].as_u64().unwrap(), address(&b["instructionReference"])))
			.collect::<Vec<_>>()
	};
	let ids = send(&mut world, [0, 1]).iter().map(|(id, _)| *id).collect::<Vec<_>>();
	edit(&mut world, "stepping.dm", "\textra = 0\n", "\textra = 7\n\textra = 0\n");
	let shift = second - first;
	assert_eq!(
		after(&listing(&mut world, moved), &zero(&world)),
		second,
		"the reload didn't move extra = 0 to the next statement"
	);
	world.drop_events("breakpoint");
	let now = [second, second + shift];
	for order in [[1, 0], [0, 1]] {
		assert_eq!(
			send(&mut world, order),
			order.map(|i| (ids[i], now[i])),
			"the breakpoints sent in the order {:?}",
			order
		);
	}
	world.run("middle");
	for (i, x) in [(0, "3"), (1, "18")] {
		let stop = world.stop();
		assert_eq!(
			(&stop.hit, frame_address(&mut world), world.eval("x")),
			(&vec![ids[i]], now[i], x.to_owned())
		);
		world.resume();
	}
	world.finish("middle");
	ok("moved instruction breakpoints sent again in another order");

	for (wrong, right) in [
		(json!({ "condition": "x ==" }), json!({ "condition": "x == 3" })),
		(json!({ "hitCondition": "often" }), json!({ "hitCondition": "1" }))
	] {
		let mut send = |trigger: &Value| {
			let mut wanted = trigger.clone();
			wanted["instructionReference"] = hex(first).into();
			let set = world.request("setInstructionBreakpoints", json!({ "breakpoints": [wanted] }));
			set["breakpoints"][0].clone()
		};
		let refused = send(&wrong);
		assert_eq!(
			(refused["id"].as_u64(), &refused["verified"]),
			(Some(ids[0]), &json!(false)),
			"{}",
			refused
		);
		let set = send(&right);
		assert_eq!(
			(set["id"].as_u64(), &set["verified"], address(&set["instructionReference"])),
			(Some(ids[0]), &json!(true), second),
			"{} corrected to {}: {}",
			wrong,
			right,
			set
		);
	}
	world.run("middle");
	let stop = world.stop();
	assert_eq!((&stop.hit, frame_address(&mut world)), (&vec![ids[0]], second));
	world.resume();
	world.stop();
	world.resume_through("middle");
	break_at(&mut world, &[]);
	ok("moved instruction breakpoint kept through a refused trigger");
	let moved = find(&listing(&mut world, moved), "Mul");

	let id = break_at(&mut world, &[moved])[0]["id"].as_u64().unwrap();
	edit(&mut world, "stepping.dm", "\treturn y * 2 // @leaf_2\n", "");
	let event = world.event("breakpoint");
	let removed = &event["body"]["breakpoint"];
	assert_eq!((removed["id"].as_u64(), &removed["verified"]), (Some(id), &json!(false)), "{}", event);
	let set = break_at(&mut world, &[moved]);
	assert_eq!((set[0]["id"].as_u64(), &set[0]["verified"]), (Some(id), &json!(false)), "{}", set[0]);
	world.run_through("middle");
	break_at(&mut world, &[]);
	ok("instruction breakpoint removed by a reload");
	world.end();
	moved_by_another();
}

fn moved_by_another() {
	let dir = copy_of_the_world("bytecode_another");
	let mut a = World::launch_in(dir.to_path_buf(), json!({ "hotReload": true }));
	a.catch_runtimes(false);
	a.configure();
	a.wait_output("Hot reload active");
	a.run_to("middle", "/leaf", "leaf_1");
	let here = frame_address(&mut a);
	let mul = find(&listing(&mut a, here), "Mul");
	a.resume_through("middle");

	let mut b = World::attach_in(dir.to_path_buf(), cli::listed_world("dap_test_host.dmb"));
	b.catch_runtimes(false);
	let id = break_at(&mut b, &[mul])[0]["id"].as_u64().unwrap();
	edit(
		&mut a,
		"stepping.dm",
		"\tvar/y = x + 1 // @leaf_1\n",
		"\tvar/y = x + 1 // @leaf_1\n\ty += 0\n"
	);
	let moved = find(&listing(&mut a, mul), "Mul");
	assert_ne!(moved, mul, "the reload didn't move the Mul");
	let event = b.event("breakpoint");
	let changed = &event["body"]["breakpoint"];
	assert_eq!(
		(changed["id"].as_u64(), address(&changed["instructionReference"])),
		(Some(id), moved),
		"{}",
		event
	);
	let set = break_at(&mut b, &[mul]);
	assert_eq!(
		(set[0]["id"].as_u64(), address(&set[0]["instructionReference"])),
		(Some(id), moved),
		"{}",
		set[0]
	);
	a.run("middle");
	for _ in 0..2 {
		let stop = b.stop();
		assert_eq!(
			(stop.reason.as_str(), &stop.hit, frame_address(&mut b)),
			("instruction breakpoint", &vec![id], moved)
		);
		a.stopped("breakpoint");
		b.resume();
		a.event("continued");
	}
	a.finish("middle");
	ok("instruction breakpoint moved by another client's reload");
	b.end();
	a.end();
}

fn instruction_steps(world: &mut World) {
	let at = world.marks.clone();

	world.run_to("middle", "/leaf", "leaf_1");
	let mut here = frame_address(world);
	let leaf = listing(world, here);
	for _ in 0..3 {
		let next = leaf.iter().position(|i| address(&i["address"]) == here).unwrap() + 1;
		let (proc, now) = step_by(world, "next", "instruction");
		assert_eq!((proc.as_str(), now), ("/leaf", address(&leaf[next]["address"])), "{:?}", texts(&leaf));
		here = now;
	}
	ok("instruction Step Over");

	world.step_on("next", "/leaf", "leaf_2");
	ok("line stepping after instruction stepping");
	world.resume_through("middle");

	world.run_to("middle", "/middle", "middle_1");
	let mut here = frame_address(world);
	let middle = listing(world, here);
	let mut steps = 0;
	loop {
		let next = middle.iter().position(|i| address(&i["address"]) == here).unwrap() + 1;
		let (proc, now) = step_by(world, "next", "instruction");
		assert_eq!(
			(proc.as_str(), now),
			("/middle", address(&middle[next]["address"])),
			"{:?}",
			texts(&middle)
		);
		here = now;
		steps += 1;
		if middle[next]["instruction"] == format!("DbgLine {}", at.line("middle_2")) {
			break;
		}
	}
	assert!(steps > 2);
	assert_eq!(world.local("r"), "8");
	ok("instruction Step Over across a call");
	world.resume_through("middle");

	world.run_to("middle", "/middle", "middle_1");
	let mut last = frame_address(world);
	let entered = loop {
		let (proc, now) = step_by(world, "stepIn", "instruction");
		if proc == "/leaf" {
			break now;
		}
		assert_eq!(proc, "/middle");
		assert!(now > last);
		last = now;
	};
	assert_eq!(entered & 0xFFFF, 0, "leaf() wasn't entered at its first instruction");
	assert_eq!(world.argument("x"), "3");
	ok("instruction Step Into enters callee");

	let first = listing(world, entered)[0]["instructionBytes"].as_str().unwrap().split(' ').count() as u128;
	let (proc, now) = step_by(world, "stepIn", "instruction");
	assert_eq!((proc.as_str(), now), ("/leaf", entered + first));
	world.step_on("stepOut", "/middle", "middle_1");
	world.step_on("next", "/middle", "middle_2");
	let thread = world.thread;
	world.request("next", json!({ "threadId": thread, "granularity": "statement" }));
	let stop = world.stop();
	assert_eq!(
		(stop.reason.as_str(), stop.proc.as_str(), stop.line),
		("step", "/middle", at.line("middle_3"))
	);
	world.resume_through("middle");
	ok("instruction stepping and Step Out");
}

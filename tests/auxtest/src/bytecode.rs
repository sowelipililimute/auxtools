use std::sync::Mutex;

use auxtools::{
	internals::{
		bytecode::{bytecode_changes, own_code},
		procs::ProcInternals,
		raw_types,
		runtime_tables::{self, ProcEntryWords}
	},
	*
};

fn find(byond: Byond, path: &str) -> Result<Proc, Error> {
	byond.proc(path).ok_or_else(|| runtime!("{} is not defined", path))
}

fn code_of(proc: &Proc) -> Vec<u32> {
	proc.bytecode()
}

fn entry_of(proc: &Proc) -> u32 {
	unsafe { runtime_tables::proc_entry(proc.id()) }.unwrap().0[ProcEntryWords::BYTECODE]
}

#[hook("/proc/auxtest_shared_code")]
fn test_shared_code(byond: Byond) {
	let mut failures = vec![];

	let (big_a, big_b) = (find(byond, "/proc/auxtest_big_a")?, find(byond, "/proc/auxtest_big_b")?);
	let big_code = code_of(&big_a);
	if big_code.len() != u16::MAX as usize {
		return Err(runtime!("test_shared_code: /proc/auxtest_big_a has {} words, not 65535", big_code.len()));
	}
	if entry_of(&big_a) != entry_of(&big_b) {
		return Err(runtime!("test_shared_code: /proc/auxtest_big_a and /proc/auxtest_big_b don't share code"));
	}
	let small_code = code_of(&find(byond, "/proc/auxtest_code_r")?);
	if unsafe { big_a.set_bytecode(small_code.clone()) }.is_ok() {
		failures.push("replacing the code of a 65,535-word proc that shares it succeeded");
	}
	if code_of(&big_b) != big_code {
		failures.push("replacing the code of a 65,535-word proc changed the code of a proc that shared it");
	}
	if code_of(&big_a) != big_code {
		failures.push("a 65,535-word proc that couldn't get code of its own got new code");
	}

	let (p, q) = (find(byond, "/proc/auxtest_code_p")?, find(byond, "/proc/auxtest_code_q")?);
	let q_code = code_of(&q);
	unsafe { p.set_bytecode(small_code.clone()) }.map_err(|e| runtime!("test_shared_code: {}", e))?;
	unsafe { runtime_tables::set_proc_entry_word(p.id(), ProcEntryWords::BYTECODE, entry_of(&q)) };
	let other_code = code_of(&find(byond, "/proc/auxtest_code_s")?);
	unsafe { p.set_bytecode(other_code.clone()) }.map_err(|e| runtime!("test_shared_code: {}", e))?;
	if code_of(&q) != q_code {
		failures.push("replacing the code of a proc that shares its entry since an earlier replacement changed the other proc's code");
	}
	if code_of(&p) != other_code {
		failures.push("a proc that shares its entry since an earlier replacement didn't get its new code");
	}

	for code in [small_code, other_code] {
		let before = bytecode_changes();
		unsafe { p.set_bytecode(code) }.map_err(|e| runtime!("test_shared_code: {}", e))?;
		if bytecode_changes() == before {
			failures.push("replacing the code of a proc that owns its entry didn't advance bytecode_changes");
			break;
		}
	}

	if !failures.is_empty() {
		return Err(runtime!("test_shared_code: {}", failures.join("; ")));
	}
	byond.value(true)
}

#[hook("/proc/auxtest_entry_users")]
fn test_entry_users(byond: Byond) {
	let mut failures = vec![];
	let r_code = code_of(&find(byond, "/proc/auxtest_code_r")?);
	let s_code = code_of(&find(byond, "/proc/auxtest_code_s")?);
	let fail = |e: String| runtime!("test_entry_users: {}", e);

	let (v, w) = (find(byond, "/proc/auxtest_code_v")?, find(byond, "/proc/auxtest_code_w")?);
	unsafe { v.set_bytecode(r_code.clone()) }.map_err(|e| fail(e.to_string()))?;
	let entry = entry_of(&v);
	unsafe { raw_types::misc::add_ref(&raw_types::misc::MiscId::from_raw(entry)) };
	unsafe { runtime_tables::set_proc_entry_word(w.id(), ProcEntryWords::BYTECODE, entry) };
	unsafe { v.set_bytecode(s_code.clone()) }.map_err(|e| fail(e.to_string()))?;
	if code_of(&w) != r_code {
		failures.push(format!(
			"replacing a proc's code again changed the code of a proc pointed at its entry: {:?}, not {:?}",
			code_of(&w),
			r_code
		));
	}
	if code_of(&v) != s_code {
		failures.push("a proc whose entry another proc was pointed at didn't get its new code".to_owned());
	}

	let (x, locals_user) = (find(byond, "/proc/auxtest_code_x")?, find(byond, "/proc/auxtest_locals_user")?);
	let x_code = code_of(&x);
	let entry = unsafe { runtime_tables::intern_misc(&x_code) }.map_err(fail)?;
	unsafe { runtime_tables::set_proc_entry_word(x.id(), ProcEntryWords::BYTECODE, entry) };
	let locals = unsafe { runtime_tables::intern_misc(&x_code) }.map_err(fail)?;
	if locals != entry {
		return Err(runtime!(
			"test_entry_users: interning the same words again gave entry {}, not {}",
			locals,
			entry
		));
	}
	let user_locals = unsafe { runtime_tables::proc_entry(locals_user.id()) }.unwrap().0[ProcEntryWords::LOCALS];
	unsafe { runtime_tables::set_proc_entry_word(locals_user.id(), ProcEntryWords::LOCALS, locals) };
	let replaced = unsafe { x.set_bytecode(r_code.clone()) };
	unsafe { runtime_tables::set_proc_entry_word(locals_user.id(), ProcEntryWords::LOCALS, user_locals) };
	replaced.map_err(|e| fail(e.to_string()))?;
	let words = unsafe { runtime_tables::misc_words(entry) };
	if words.as_ref() != Some(&x_code) {
		failures.push(format!(
			"replacing a proc's code changed an entry that is also a locals table: {:?}, not {:?}",
			words, x_code
		));
	}
	if code_of(&x) != r_code {
		failures.push("a proc whose code entry is also a locals table didn't get its new code".to_owned());
	}

	let (y, z) = (find(byond, "/proc/auxtest_code_y")?, find(byond, "/proc/auxtest_code_z")?);
	let y_code = code_of(&y);
	let shared = unsafe { runtime_tables::intern_misc(&y_code) }.map_err(fail)?;
	unsafe { runtime_tables::set_proc_entry_word(y.id(), ProcEntryWords::BYTECODE, shared) };
	unsafe { runtime_tables::set_proc_entry_word(z.id(), ProcEntryWords::BYTECODE, shared) };
	unsafe { runtime_tables::intern_misc(&y_code) }.map_err(fail)?;
	let (at, _) = unsafe { y.bytecode_mut_ptr() };
	unsafe { own_code(&y) }.map_err(fail)?;
	let own = entry_of(&y);
	if own == shared || entry_of(&z) != shared {
		failures.push(format!(
			"own_code gave the procs entries {} and {}, not a new one and {}",
			own,
			entry_of(&z),
			shared
		));
	}
	if unsafe { y.bytecode_mut_ptr() }.0 != at {
		failures.push("own_code moved the proc's code".to_owned());
	}
	let patched = unsafe { std::mem::replace(&mut *at, u32::MAX) };
	let words = unsafe { runtime_tables::misc_words(shared) };
	unsafe { *at = patched };
	if words.as_ref() != Some(&y_code) || code_of(&z) != y_code {
		failures.push(format!("patching code after own_code changed the shared entry: {:?}", words));
	}
	unsafe { own_code(&y) }.map_err(fail)?;
	if entry_of(&y) != own {
		failures.push("own_code gave a proc a new entry although it had one of its own".to_owned());
	}

	let g = find(byond, "/proc/auxtest_code_g")?;
	let g_entry = entry_of(&g);
	let theirs: &'static mut [u32] = Box::leak(code_of(&g).into_boxed_slice());
	let refused = unsafe {
		let id = (*g.entry()).metadata.bytecode;
		let (byond_code, len) = raw_types::misc::get_bytecode(id);
		raw_types::misc::set_bytecode(id, theirs.as_mut_ptr(), len);
		let refused = own_code(&g).is_err();
		raw_types::misc::set_bytecode(id, byond_code, len);
		refused
	};
	if !refused || entry_of(&g) != g_entry {
		failures.push("own_code took over code that another library put in a proc's entry".to_owned());
	}
	unsafe { own_code(&g) }.map_err(fail)?;
	if entry_of(&g) == g_entry {
		failures.push("own_code refused a proc whose entry has its code from when the world loaded".to_owned());
	}

	if !failures.is_empty() {
		return Err(runtime!("test_entry_users: {}", failures.join("; ")));
	}
	byond.value(true)
}

struct Entry {
	id: u32,
	words: Vec<u32>
}

struct BeforeShutdown {
	replaced: Entry,
	reloaded: Entry,
	foreign: (raw_types::procs::ProcId, Vec<u32>),
	interned: Entry
}

static BEFORE_SHUTDOWN: Mutex<Option<BeforeShutdown>> = Mutex::new(None);

#[hook("/proc/auxtest_code_before_shutdown")]
fn code_before_shutdown(byond: Byond) {
	let fail = |e: String| runtime!("code_before_shutdown: {}", e);
	let (t, u) = (find(byond, "/proc/auxtest_code_t")?, find(byond, "/proc/auxtest_code_u")?);
	let r_code = code_of(&find(byond, "/proc/auxtest_code_r")?);
	let t_code = code_of(&t);
	let reloaded = Entry {
		id: entry_of(&u),
		words: code_of(&u)
	};
	unsafe { t.set_bytecode(r_code.clone()) }.map_err(|e| fail(e.to_string()))?;
	let replaced = Entry {
		id: entry_of(&t),
		words: t_code
	};
	unsafe { runtime_tables::set_proc_entry_word(t.id(), ProcEntryWords::BYTECODE, reloaded.id) };

	let f = find(byond, "/proc/auxtest_code_f")?;
	let theirs: &'static mut [u32] = Box::leak(code_of(&find(byond, "/proc/auxtest_code_s")?).into_boxed_slice());
	let foreign = (f.id(), theirs.to_vec());
	unsafe {
		let id = (*f.entry()).metadata.bytecode;
		let (own, len) = raw_types::misc::get_bytecode(id);
		raw_types::misc::set_bytecode(id, theirs.as_mut_ptr(), theirs.len() as u16);
		f.set_bytecode(r_code).map_err(|e| fail(e.to_string()))?;
		raw_types::misc::set_bytecode(id, own, len);
	}
	theirs.fill(0xDEAD_DEAD);

	let mut words = code_of(&find(byond, "/proc/auxtest_code_z")?);
	words.push(0x00A0_7E57);
	let interned = Entry {
		id: unsafe { runtime_tables::intern_misc(&words) }.map_err(fail)?,
		words
	};

	*BEFORE_SHUTDOWN.lock().unwrap() = Some(BeforeShutdown {
		replaced,
		reloaded,
		foreign,
		interned
	});
	byond.value(true)
}

byond_ffi_fn! {
	fn auxtest_code_after_shutdown() -> String {
	let Some(saved) = BEFORE_SHUTDOWN.lock().unwrap().take() else {
		return "nothing was saved before shutdown".to_owned();
	};
	let mut changed: Vec<String> = [saved.replaced, saved.reloaded]
		.iter()
		.filter_map(|entry| {
			let words = unsafe { runtime_tables::misc_words(entry.id) };
			(words.as_ref() != Some(&entry.words)).then(|| format!("code entry {} has {:?}, not {:?}", entry.id, words, entry.words))
		})
		.collect();
	let (proc, words) = saved.foreign;
	let now = unsafe { runtime_tables::proc_entry(proc).and_then(|entry| runtime_tables::misc_words(entry.0[ProcEntryWords::BYTECODE])) };
	if now.as_ref() != Some(&words) {
		changed.push(format!("a proc whose code another library had replaced has {:?}, not {:?}", now, words));
	}
	if let Err(why) = own_interned_code_again(&saved.interned) {
		changed.push(why);
	}
	if changed.is_empty() {
		"SUCCESS".to_owned()
	} else {
		format!("shutdown didn't give back the code it replaced: {}", changed.join(", "))
	}
	}
}

fn own_interned_code_again(interned: &Entry) -> Result<(), String> {
	let byond = Byond::try_new().map_err(|e| e.to_string())?;
	let z = byond.proc("/proc/auxtest_code_z").ok_or("/proc/auxtest_code_z is not defined")?;
	let again = unsafe { runtime_tables::intern_misc(&interned.words) }?;
	if again != interned.id {
		return Err(format!("interning the same words again gave entry {}, not {}", again, interned.id));
	}
	let before = entry_of(&z);
	unsafe { runtime_tables::set_proc_entry_word(z.id(), ProcEntryWords::BYTECODE, again) };
	let owned = unsafe { own_code(&z) };
	unsafe { runtime_tables::set_proc_entry_word(z.id(), ProcEntryWords::BYTECODE, before) };
	owned.map_err(|e| format!("own_code refused an entry interned before the shutdown: {}", e))
}

fn ignore_instruction(_: Byond, _: *mut raw_types::procs::ExecutionContext) {}

#[hook("/proc/auxtest_jump_table")]
fn test_jump_table(byond: Byond) {
	use auxtools::internals::instruction_hook::{hear_all, hear_only, set_handler};
	set_handler(byond, ignore_instruction).map_err(|why| runtime!("test_jump_table: set_handler failed: {}", why))?;
	hear_all();
	let patched = hear_only(&[]);
	if !patched {
		return Err(runtime!(
			"test_jump_table: the instruction hook detoured the dispatcher instead of taking its opcode jump table"
		));
	}
	byond.value(true)
}

const OP_END: u32 = 0x00;
const OP_RET: u32 = 0x12;
const OP_NEW_LIST: u32 = 0x1A;
const OP_GET_VAR: u32 = 0x33;
const OP_SET_VAR: u32 = 0x34;
const OP_SET_VAR_EXPR: u32 = 0x35;
const OP_AUG_ADD: u32 = 0x45;
const OP_AUG_SUB: u32 = 0x46;
const OP_AUG_MUL: u32 = 0x47;
const OP_AUG_DIV: u32 = 0x48;
const OP_AUG_MOD: u32 = 0x49;
const OP_AUG_BAND: u32 = 0x4A;
const OP_AUG_BOR: u32 = 0x4B;
const OP_AUG_XOR: u32 = 0x4C;
const OP_AUG_LSHIFT: u32 = 0x4D;
const OP_AUG_RSHIFT: u32 = 0x4E;
const OP_PUSH_INT: u32 = 0x50;
const OP_POP: u32 = 0x51;
const OP_PUSH_VAL: u32 = 0x60;
const OP_PRE_INC: u32 = 0x62;
const OP_POST_INC: u32 = 0x63;
const OP_PRE_DEC: u32 = 0x64;
const OP_POST_DEC: u32 = 0x65;
const OP_INC: u32 = 0x66;
const OP_DEC: u32 = 0x67;
const OP_TURN_OR_FLIP_ICON: u32 = 0xDF;
const OP_ICON_BLEND_SIMPLE: u32 = 0xE0;
const OP_ICON_INTENSITY: u32 = 0xE1;
const OP_ICON_SWAP_COLOR: u32 = 0xE2;
const OP_SHIFT_ICON: u32 = 0xE3;
const OP_ICON_DRAW_BOX: u32 = 0x105;
const OP_ICON_INSERT: u32 = 0x106;
const OP_ICON_MAP_COLORS: u32 = 0x110;
const OP_ICON_SCALE: u32 = 0x111;
const OP_ICON_CROP: u32 = 0x112;
const OP_ICON_BLEND: u32 = 0x119;
const OP_PUSH_EVAL: u32 = 0x13F;
const OP_ASSIGN_INTO: u32 = 0x15A;
const OP_AUG_FLOAT_MOD: u32 = 0x177;

const MOD_ARG: u32 = 0xFFD9;
const MOD_LOCAL: u32 = 0xFFDA;
const MOD_SET_CACHE: u32 = 0xFFDC;
const MOD_PROC: u32 = 0xFFDD;

const OP_CALL: u32 = 0x29;
const OP_CALL_STMT: u32 = 0x2A;

fn read_numbers(value: &Value) -> Result<Vec<f32>, String> {
	let list = value.as_list().map_err(|e| format!("expected list, got {:?}", e))?;
	let mut out = Vec::with_capacity(list.len() as usize);
	for i in 1..=list.len() {
		let index = ListIndex::new(i).ok_or_else(|| format!("invalid list index {}", i))?;
		let item = list.get(index).map_err(|e| format!("list[{}] failed: {:?}", i, e))?;
		let num = item.as_number().map_err(|e| format!("list[{}] not a number: {:?}", i, e))?;
		out.push(num);
	}
	Ok(out)
}

fn field_id_from_sample(sample: &[u32]) -> Result<u32, String> {
	for window in sample.windows(4) {
		if window[0] == MOD_SET_CACHE && window[1] == MOD_ARG && window[2] == 0 {
			return Ok(window[3]);
		}
	}
	Err(format!("field id not found in sample {:?}", sample))
}

fn read_values(value: &Value) -> Result<Vec<Value>, String> {
	let list = value.as_list().map_err(|e| format!("expected list, got {:?}", e))?;
	let mut out = Vec::with_capacity(list.len() as usize);
	for i in 1..=list.len() {
		let index = ListIndex::new(i).ok_or_else(|| format!("invalid list index {}", i))?;
		let item = list.get(index).map_err(|e| format!("list[{}] failed: {:?}", i, e))?;
		out.push(item);
	}
	Ok(out)
}

fn call_words_for_arg3(sample: &[u32], opcode: u32) -> Result<Vec<u32>, String> {
	let mut found = None;
	for window in sample.windows(7) {
		if window[0] == opcode && window[1] == MOD_SET_CACHE && window[2] == MOD_ARG && window[3] == 0 && window[4] == MOD_PROC && window[6] == 0 {
			if found.is_some() {
				return Err(format!("multiple matches for opcode {:#x} in sample {:?}", opcode, sample));
			}
			found = Some(vec![opcode, MOD_SET_CACHE, MOD_ARG, 3, MOD_PROC, window[5], 0]);
		}
	}
	found.ok_or_else(|| format!("call encoding for opcode {:#x} not found in sample {:?}", opcode, sample))
}

#[hook("/proc/auxtest_push_eval")]
fn test_push_eval(byond: Byond) {
	let probe = find(byond, "/proc/auxtest_push_eval_probe")?;
	let original_entry = entry_of(&probe);
	let new_box = find(byond, "/proc/auxtest_push_eval_new_box")?;
	let new_icon = find(byond, "/proc/auxtest_push_eval_new_icon")?;
	let field_sample = code_of(&find(byond, "/proc/auxtest_push_eval_field_sample")?);
	let val_id = field_id_from_sample(&field_sample).map_err(|e| runtime!("test_push_eval: {}", e))?;
	let call_sample = code_of(&find(byond, "/proc/auxtest_push_eval_call_sample")?);
	let call_stmt_sample = code_of(&find(byond, "/proc/auxtest_push_eval_call_stmt_sample")?);

	let result = run_push_eval_cases(&probe, &new_box, &new_icon, val_id, &call_sample, &call_stmt_sample);
	unsafe { runtime_tables::set_proc_entry_word(probe.id(), ProcEntryWords::BYTECODE, original_entry) };
	result?;
	byond.value(true)
}

fn run_push_eval_cases(
	probe: &Proc,
	new_box: &Proc,
	new_icon: &Proc,
	val_id: u32,
	call_sample: &[u32],
	call_stmt_sample: &[u32]
) -> Result<(), Error> {
	let mut failures = Vec::new();

	let run = |name: &str, body: &[u32], x: f32, sentinel: f32, rhs: f32, expected: &[f32], failures: &mut Vec<String>| {
		let mut code = vec![OP_PUSH_INT, 1, OP_AUG_ADD, MOD_ARG, 1];
		code.extend_from_slice(body);
		code.extend_from_slice(&[OP_RET, OP_END]);
		let entry = match unsafe { runtime_tables::intern_misc(&code) } {
			Ok(entry) => entry,
			Err(e) => {
				failures.push(format!("{}: intern_misc failed: {}", name, e));
				return;
			}
		};
		unsafe { runtime_tables::set_proc_entry_word(probe.id(), ProcEntryWords::BYTECODE, entry) };
		let box_val = match new_box.call(()) {
			Ok(v) => v,
			Err(e) => {
				failures.push(format!("{}: new box failed: {:?}", name, e));
				return;
			}
		};
		let ret = match probe.call((x, sentinel, rhs, &box_val)) {
			Ok(v) => v,
			Err(e) => {
				failures.push(format!("{}: call failed: {:?}", name, e));
				return;
			}
		};
		match read_numbers(&ret) {
			Ok(got) if got == expected => {}
			Ok(got) => failures.push(format!("{}: got {:?}, expected {:?}", name, got, expected)),
			Err(e) => failures.push(format!("{}: {}", name, e))
		}
	};

	let aug_cases: &[(&str, u32, f32, f32, f32)] = &[
		("AugAdd", OP_AUG_ADD, 12.0, 5.0, 17.0),
		("AugSub", OP_AUG_SUB, 12.0, 5.0, 7.0),
		("AugMul", OP_AUG_MUL, 12.0, 5.0, 60.0),
		("AugDiv", OP_AUG_DIV, 20.0, 4.0, 5.0),
		("AugMod", OP_AUG_MOD, 17.0, 5.0, 2.0),
		("AugFloatMod", OP_AUG_FLOAT_MOD, 17.0, 5.0, 2.0),
		("AugBand", OP_AUG_BAND, 13.0, 6.0, 4.0),
		("AugBor", OP_AUG_BOR, 12.0, 5.0, 13.0),
		("AugXor", OP_AUG_XOR, 12.0, 5.0, 9.0),
		("AugLShift", OP_AUG_LSHIFT, 3.0, 2.0, 12.0),
		("AugRShift", OP_AUG_RSHIFT, 12.0, 2.0, 3.0),
		("AssignInto", OP_ASSIGN_INTO, 12.0, 5.0, 5.0)
	];
	for &(name, op, x, rhs, expected) in aug_cases {
		let body = [
			OP_GET_VAR,
			MOD_ARG,
			2,
			op,
			MOD_ARG,
			0,
			OP_PUSH_EVAL,
			OP_GET_VAR,
			MOD_ARG,
			0,
			OP_NEW_LIST,
			2
		];
		run(name, &body, x, 73.0, rhs, &[expected, expected], &mut failures);
	}

	let inc_stmt_cases: &[(&str, u32, f32)] = &[("Inc", OP_INC, 13.0), ("Dec", OP_DEC, 11.0)];
	for &(name, op, expected) in inc_stmt_cases {
		let body = [op, MOD_ARG, 0, OP_PUSH_EVAL, OP_GET_VAR, MOD_ARG, 0, OP_NEW_LIST, 2];
		run(name, &body, 12.0, 73.0, 5.0, &[expected, expected], &mut failures);
	}

	let inc_expr_cases: &[(&str, u32, f32, f32)] = &[
		("PreInc", OP_PRE_INC, 13.0, 13.0),
		("PreDec", OP_PRE_DEC, 11.0, 11.0),
		("PostInc", OP_POST_INC, 12.0, 13.0),
		("PostDec", OP_POST_DEC, 12.0, 11.0)
	];
	for &(name, op, expr_val, updated) in inc_expr_cases {
		let body = [op, MOD_ARG, 0, OP_PUSH_EVAL, OP_GET_VAR, MOD_ARG, 0, OP_NEW_LIST, 3];
		run(name, &body, 12.0, 73.0, 5.0, &[expr_val, updated, updated], &mut failures);
	}

	let local_aug = [
		OP_GET_VAR,
		MOD_ARG,
		0,
		OP_SET_VAR,
		MOD_LOCAL,
		0,
		OP_GET_VAR,
		MOD_ARG,
		2,
		OP_AUG_ADD,
		MOD_LOCAL,
		0,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		MOD_LOCAL,
		0,
		OP_NEW_LIST,
		2
	];
	run("AugAdd_local", &local_aug, 12.0, 73.0, 5.0, &[17.0, 17.0], &mut failures);

	let local_post_inc = [
		OP_GET_VAR,
		MOD_ARG,
		0,
		OP_SET_VAR,
		MOD_LOCAL,
		0,
		OP_POST_INC,
		MOD_LOCAL,
		0,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		MOD_LOCAL,
		0,
		OP_NEW_LIST,
		3
	];
	run("PostInc_local", &local_post_inc, 12.0, 73.0, 5.0, &[12.0, 13.0, 13.0], &mut failures);

	let field_aug = [
		OP_GET_VAR,
		MOD_ARG,
		2,
		OP_AUG_ADD,
		MOD_SET_CACHE,
		MOD_ARG,
		3,
		val_id,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		val_id,
		OP_NEW_LIST,
		2
	];
	run("AugAdd_field", &field_aug, 12.0, 73.0, 5.0, &[17.0, 17.0], &mut failures);

	let field_post_inc = [
		OP_POST_INC,
		MOD_SET_CACHE,
		MOD_ARG,
		3,
		val_id,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		val_id,
		OP_NEW_LIST,
		3
	];
	run("PostInc_field", &field_post_inc, 12.0, 73.0, 5.0, &[12.0, 13.0, 13.0], &mut failures);

	let set_var = [
		OP_PUSH_INT,
		5,
		OP_SET_VAR,
		MOD_ARG,
		0,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		MOD_ARG,
		0,
		OP_NEW_LIST,
		2
	];
	run("SetVar_stale", &set_var, 12.0, 73.0, 5.0, &[74.0, 5.0], &mut failures);

	let set_var_expr = [
		OP_PUSH_INT,
		5,
		OP_SET_VAR_EXPR,
		MOD_ARG,
		0,
		OP_PUSH_EVAL,
		OP_GET_VAR,
		MOD_ARG,
		0,
		OP_NEW_LIST,
		3
	];
	run("SetVarExpr_stale", &set_var_expr, 12.0, 73.0, 5.0, &[5.0, 74.0, 5.0], &mut failures);

	let get_var = [OP_GET_VAR, MOD_ARG, 0, OP_PUSH_EVAL, OP_GET_VAR, MOD_ARG, 0, OP_NEW_LIST, 3];
	run("GetVar_stale", &get_var, 12.0, 73.0, 5.0, &[12.0, 74.0, 12.0], &mut failures);

	let push_int = [OP_PUSH_INT, 5, OP_PUSH_EVAL, OP_NEW_LIST, 2];
	run("PushInt_stale", &push_int, 12.0, 73.0, 5.0, &[5.0, 74.0], &mut failures);

	let pop = [OP_PUSH_INT, 5, OP_POP, OP_PUSH_EVAL, OP_NEW_LIST, 1];
	run("Pop_stale", &pop, 12.0, 73.0, 5.0, &[74.0], &mut failures);

	let mut call_body = call_words_for_arg3(call_sample, OP_CALL).map_err(|e| runtime!("test_push_eval: {}", e))?;
	call_body.extend_from_slice(&[OP_PUSH_EVAL, OP_NEW_LIST, 2]);
	run("Call_stale", &call_body, 12.0, 73.0, 5.0, &[41.0, 74.0], &mut failures);

	let mut call_stmt_body = call_words_for_arg3(call_stmt_sample, OP_CALL_STMT).map_err(|e| runtime!("test_push_eval: {}", e))?;
	call_stmt_body.extend_from_slice(&[OP_POP, OP_PUSH_EVAL, OP_GET_VAR, MOD_SET_CACHE, MOD_ARG, 3, val_id, OP_NEW_LIST, 2]);
	run("CallStatement_stale", &call_stmt_body, 12.0, 73.0, 5.0, &[74.0, 99.0], &mut failures);

	let icon_cases: &[(&str, &[u32], usize)] = &[
		("TurnOrFlipIcon", &[OP_PUSH_INT, 90, OP_TURN_OR_FLIP_ICON, 5, MOD_ARG, 0], 2),
		(
			"IconBlendSimple",
			&[OP_GET_VAR, MOD_ARG, 0, OP_PUSH_INT, 0, OP_ICON_BLEND_SIMPLE, MOD_ARG, 0],
			2
		),
		(
			"IconIntensity",
			&[OP_PUSH_INT, 1, OP_PUSH_INT, 1, OP_PUSH_INT, 1, OP_ICON_INTENSITY, MOD_ARG, 0],
			2
		),
		(
			"IconSwapColor",
			&[OP_PUSH_VAL, 0, 0, OP_PUSH_VAL, 0, 0, OP_ICON_SWAP_COLOR, MOD_ARG, 0],
			2
		),
		(
			"ShiftIcon",
			&[OP_PUSH_INT, 1, OP_PUSH_INT, 1, OP_PUSH_INT, 0, OP_SHIFT_ICON, MOD_ARG, 0],
			2
		),
		(
			"IconDrawBox",
			&[
				OP_PUSH_VAL,
				0,
				0,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_ICON_DRAW_BOX,
				MOD_ARG,
				0
			],
			2
		),
		(
			"IconInsert",
			&[
				OP_GET_VAR,
				MOD_ARG,
				0,
				OP_GET_VAR,
				MOD_ARG,
				0,
				OP_PUSH_VAL,
				0,
				0,
				OP_PUSH_VAL,
				0,
				0,
				OP_PUSH_VAL,
				0,
				0,
				OP_PUSH_VAL,
				0,
				0,
				OP_PUSH_VAL,
				0,
				0,
				OP_ICON_INSERT,
				7,
				MOD_ARG,
				0
			],
			3
		),
		(
			"IconMapColors",
			&[
				OP_GET_VAR,
				MOD_ARG,
				0,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				0,
				OP_PUSH_INT,
				0,
				OP_PUSH_INT,
				1,
				OP_ICON_MAP_COLORS,
				4,
				MOD_ARG,
				0
			],
			3
		),
		(
			"IconScale",
			&[OP_GET_VAR, MOD_ARG, 0, OP_PUSH_INT, 1, OP_PUSH_INT, 1, OP_ICON_SCALE, MOD_ARG, 0],
			3
		),
		(
			"IconCrop",
			&[
				OP_GET_VAR,
				MOD_ARG,
				0,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_ICON_CROP,
				MOD_ARG,
				0
			],
			3
		),
		(
			"IconBlend",
			&[
				OP_GET_VAR,
				MOD_ARG,
				0,
				OP_PUSH_INT,
				0,
				OP_PUSH_INT,
				1,
				OP_PUSH_INT,
				1,
				OP_ICON_BLEND,
				MOD_ARG,
				0
			],
			2
		)
	];
	for &(name, op_words, expected_len) in icon_cases {
		let mut code = vec![OP_PUSH_INT, 1, OP_AUG_ADD, MOD_ARG, 1];
		code.extend_from_slice(op_words);
		code.extend_from_slice(&[OP_PUSH_EVAL, OP_GET_VAR, MOD_ARG, 0, OP_NEW_LIST, expected_len as u32, OP_RET, OP_END]);
		let entry = match unsafe { runtime_tables::intern_misc(&code) } {
			Ok(entry) => entry,
			Err(e) => {
				failures.push(format!("{}: intern_misc failed: {}", name, e));
				continue;
			}
		};
		unsafe { runtime_tables::set_proc_entry_word(probe.id(), ProcEntryWords::BYTECODE, entry) };
		let icon_val = match new_icon.call(()) {
			Ok(v) => v,
			Err(e) => {
				failures.push(format!("{}: new icon failed: {:?}", name, e));
				continue;
			}
		};
		let box_val = match new_box.call(()) {
			Ok(v) => v,
			Err(e) => {
				failures.push(format!("{}: new box failed: {:?}", name, e));
				continue;
			}
		};
		let ret = match probe.call((&icon_val, 73.0f32, 5.0f32, &box_val)) {
			Ok(v) => v,
			Err(e) => {
				failures.push(format!("{}: call failed: {:?}", name, e));
				continue;
			}
		};
		match read_values(&ret) {
			Ok(vals) if vals.len() == expected_len => {
				let pushed = &vals[expected_len - 2];
				let stored = &vals[expected_len - 1];
				if pushed.as_number().is_ok() {
					failures.push(format!("{}: PushEval returned numeric sentinel {:?}", name, pushed.as_number()));
				} else if pushed != stored {
					failures.push(format!("{}: PushEval did not match updated icon variable", name));
				}
			}
			Ok(vals) => failures.push(format!("{}: got {} values, expected {}", name, vals.len(), expected_len)),
			Err(e) => failures.push(format!("{}: {}", name, e))
		}
	}

	if !failures.is_empty() {
		return Err(runtime!("test_push_eval: {}", failures.join("; ")));
	}
	Ok(())
}

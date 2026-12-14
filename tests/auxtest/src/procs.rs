use auxtools::{internals::procs::ProcInternals, *};

#[hook("/proc/auxtest_procs")]
fn test_procs(byond: Byond) {
	let table_start = || byond.proc_by_id(ProcId::new(0)).unwrap().entry();

	let before: Vec<(Proc, Vec<u32>)> = (0..)
		.map_while(|id| byond.proc_by_id(ProcId::new(id)))
		.map(|proc| {
			let bytecode = proc.bytecode();
			(proc, bytecode)
		})
		.collect();
	let old_start = table_start();

	byond
		.proc("/proc/auxtest_grow_proc_table")
		.ok_or_else(|| runtime!("test_procs: /proc/auxtest_grow_proc_table not defined"))?
		.call(())?;

	if table_start() == old_start {
		return Err(runtime!("test_procs: the proc table never moved, so this checked nothing"));
	}

	for (proc, bytecode) in before {
		if proc.bytecode() != bytecode {
			return Err(runtime!(
				"test_procs: {} reads different bytecode after the proc table moved",
				proc.path()
			));
		}
	}

	byond.value(true)
}

#[hook("/proc/auxtest_proc_internals")]
fn test_proc_internals(byond: Byond) {
	let find = |path: &str| byond.proc(path).ok_or_else(|| runtime!("test_proc_internals: {} not defined", path));
	let base = find("/datum/auxtest_parent/proc/implicit")?;
	let child = find("/datum/auxtest_parent/child/implicit")?;
	let grandchild = find("/datum/auxtest_parent/child/grandchild/implicit")?;

	if child.parent().map(|p| p.id()) != Some(base.id()) {
		return Err(runtime!(
			"test_proc_internals: the child's parent is {:?}, not the base definition",
			child.parent()
		));
	}
	if grandchild.parent().map(|p| p.id()) != Some(child.id()) {
		return Err(runtime!(
			"test_proc_internals: the grandchild's parent is {:?}, not the child",
			grandchild.parent()
		));
	}
	if let Some(parent) = base.parent() {
		return Err(runtime!("test_proc_internals: the base definition has parent {:?}", parent));
	}

	for (path, count) in [
		("/proc/auxtest_skips_an_arg", 3),
		("/proc/auxtest_names_an_arg_args", 2),
		("/proc/auxtest_code_p", 0)
	] {
		let found = find(path)?.parameters_count();
		if found != count {
			return Err(runtime!("test_proc_internals: {} has {} parameters, not {}", path, found, count));
		}
	}

	let waits = unsafe { (*find("/proc/auxtest_code_p")?.entry()).flags } & 0x04;
	let does_not_wait = unsafe { (*find("/proc/auxtest_does_not_wait")?.entry()).flags } & 0x04;
	if waits == 0 || does_not_wait != 0 {
		return Err(runtime!(
			"test_proc_internals: the waitfor bit reads {:#x} on a plain proc and {:#x} on a set waitfor = 0 proc",
			waits,
			does_not_wait
		));
	}

	byond.value(true)
}

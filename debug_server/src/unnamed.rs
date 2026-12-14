use auxtools::{
	internals::{raw_types::procs::ProcId, runtime_tables},
	Proc
};

use auxtools_protocol::{ProcRef, Reloaded, GLOBAL_INIT};

use crate::hot_reload;

const IN_LIST: &str = "(in list)";
const OTHER: &str = "(var initializer)";

pub fn proc_ref(proc: &Proc) -> ProcRef {
	if !proc.path().is_empty() {
		return ProcRef {
			path: proc.path().to_owned(),
			override_id: proc.override_id()
		};
	}
	if let Some(now) = crate::proc_by_id(proc.id()).filter(|now| !now.path().is_empty()) {
		return ProcRef {
			path: now.path().to_owned(),
			override_id: 0
		};
	}
	UnnamedProcKinds::read()
		.ok()
		.and_then(|kinds| kinds.name(proc))
		.unwrap_or_else(|| ProcRef {
			path: OTHER.to_owned(),
			override_id: proc.override_id()
		})
}

pub fn proc_name(proc: &Proc) -> String {
	let proc = proc_ref(proc);
	match proc.override_id {
		0 => proc.path,
		n => format!("{}#{}", proc.path, n)
	}
}

pub fn find(path: &str, override_id: u32) -> Option<Proc> {
	if !path.starts_with('(') {
		return crate::byond().proc_override(path, override_id);
	}
	if path == OTHER {
		return crate::byond().proc_override("", override_id);
	}
	let kinds = UnnamedProcKinds::read().ok()?;
	let id = match (path, override_id) {
		(GLOBAL_INIT, 0) => kinds.global_init?,
		(IN_LIST, n) => *kinds.in_lists.get(n as usize)?,
		_ => return None
	};
	crate::proc_by_id(ProcId::new(id))
}

struct UnnamedProcKinds {
	in_lists: Vec<u32>,
	global_init: Option<u32>
}

impl UnnamedProcKinds {
	fn read() -> Result<Self, String> {
		let in_lists = unsafe { runtime_tables::in_list_procs() }?;
		let global_init = crate::byond()
			.proc_overrides("")
			.iter()
			.map(|proc| proc.id())
			.filter(|&id| {
				crate::proc_by_id(id).is_some_and(|now| now.path().is_empty())
					&& !in_lists.contains(&id.index())
					&& hot_reload::reloaded(id.index()) != Some(Reloaded::Added)
			})
			.map(|id| id.index())
			.max();
		Ok(Self { in_lists, global_init })
	}

	fn name(&self, proc: &Proc) -> Option<ProcRef> {
		let id = proc.id().index();
		let (path, override_id) = if self.global_init == Some(id) {
			(GLOBAL_INIT, 0)
		} else {
			(IN_LIST, self.in_lists.iter().position(|&listed| listed == id)? as u32)
		};
		Some(ProcRef {
			path: path.to_owned(),
			override_id
		})
	}
}

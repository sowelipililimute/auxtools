pub use ctor;

/// Does what the `auxtools_init` export does, for a library that starts
/// auxtools from Rust instead of from DM.
///
/// # Safety
///
/// Must be called on BYOND's thread. The first initialization records the
/// calling thread as BYOND's, so a first call from another thread would let
/// auxtools touch BYOND from that thread.
///
/// # Errors
///
/// Returns the message the export would put inside `FAILED (...)`.
pub unsafe fn init_auxtools() -> Result<(), String> {
	crate::init_auxtools()
}

pub mod appearance_tables {
	pub use crate::appearance_tables::*;
}

pub mod bytecode {
	pub use crate::bytecode_manager::{bytecode_at, bytecode_changes, copy_code, own_code, remember_bytecode};
}

pub mod debug {
	pub use crate::debug::*;
}

pub mod procs {
	use crate::{raw_types::procs::ProcEntry, Byond, Proc, ProcId};

	pub const APART: u32 = crate::proc::APART;

	pub trait ProcInternals {
		fn entry(&self) -> *mut ProcEntry;
		unsafe fn bytecode_mut_ptr(&self) -> (*mut u32, u16);
		fn set_apart(&self);

		/// Returns the definition this proc's override link names, which is
		/// what `..()` usually calls, or `None` when the link is empty or the
		/// proc no longer exists.
		fn parent(&self) -> Option<Proc>;
	}

	impl ProcInternals for Proc {
		fn entry(&self) -> *mut ProcEntry {
			Proc::entry(self)
		}

		unsafe fn bytecode_mut_ptr(&self) -> (*mut u32, u16) {
			Proc::bytecode_mut_ptr(self)
		}

		fn set_apart(&self) {
			crate::proc::set_apart(self)
		}

		fn parent(&self) -> Option<Proc> {
			let entry = self.entry();
			if entry.is_null() {
				return None;
			}
			let next = unsafe { (*entry).metadata.next_override };
			if next.index() == 0xFFFF {
				return None;
			}
			Proc::from_id(self.byond(), next)
		}
	}

	pub fn strip_path(path: &str) -> String {
		crate::proc::strip_path(path)
	}

	pub fn set_overrides(byond: Byond, path: &str, procs: Vec<Proc>) {
		crate::proc::set_overrides(byond, path, procs)
	}

	pub fn add_to_table(byond: Byond, first: ProcId) {
		crate::proc::add_to_table(byond, first)
	}

	pub fn from_id(byond: Byond, id: ProcId) -> Option<Proc> {
		Proc::from_id(byond, id)
	}
}

pub mod held_releases {
	pub use crate::held_releases::{hold, release_held, HeldReleases};
}

pub mod testing {
	pub fn fail_next_process_init() {
		crate::FAIL_NEXT_PROCESS_INIT.store(true, std::sync::atomic::Ordering::Relaxed);
	}
}

pub mod observers {
	pub use crate::observers::*;
}

pub mod instruction_hook {
	pub use crate::instruction_hook::*;
}

pub mod pointer {
	pub use crate::pointer::*;
}

pub mod raw_types {
	pub use crate::raw_types::values;

	pub mod funcs {
		pub use crate::raw_types::funcs::*;
	}

	pub mod lists {
		pub use crate::raw_types::lists::*;
	}

	pub mod misc {
		pub use crate::raw_types::misc::*;
	}

	pub mod procs {
		pub use crate::raw_types::procs::*;
	}

	pub mod strings {
		pub use crate::raw_types::strings::*;
	}
}

pub mod registry {
	#[doc(inline)]
	pub use crate::__registry_find as find;
	pub use crate::registry::*;
}

pub mod runtime_tables {
	pub use crate::runtime_tables::*;
}

pub mod version {
	pub use crate::version::*;
}

pub mod dm_index {
	use crate::{DMResult, IntoValue, List, Value};

	pub fn get(list: &List, index: &Value) -> DMResult {
		list.read(index)
	}

	pub fn set(list: &List, index: &Value, value: impl IntoValue) -> DMResult<()> {
		list.write(index, value)
	}
}

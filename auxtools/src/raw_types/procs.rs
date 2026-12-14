//! Raw proc table identifier (`ProcId`) for DM procs.

#![allow(clippy::missing_const_for_fn)]
use auxtools_impl::versioned;

use super::{misc, strings, values};

/// The index of a proc in BYOND's proc table.
///
/// Each override of a proc has its own `ProcId`, returned by
/// [`Proc::id`](crate::Proc::id). A `ProcId` holds no BYOND reference and is
/// valid only within the world that issued it.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcId(pub(crate) u32);

impl ProcId {
	/// Creates a `ProcId` for `index` in BYOND's proc table.
	pub const fn new(index: u32) -> Self {
		Self(index)
	}

	/// Returns this ID's index in BYOND's proc table.
	pub const fn index(self) -> u32 {
		self.0
	}
}

#[doc(hidden)]
#[repr(C)]
pub struct ProcEntry {
	pub path: strings::StringId,
	pub name: strings::StringId,
	pub desc: strings::StringId,
	pub category: strings::StringId,
	path_basename: strings::StringId,
	pub flags: u32,
	pub metadata: ProcMetadata
}

#[doc(hidden)]
#[repr(C)]
pub struct ProcMetadata {
	byte_24: i8,
	byte_25: u8,
	byte_26: i8,
	pub bytecode: misc::BytecodeId,
	pub locals: misc::LocalsId,
	pub parameters: misc::ParametersId,
	pub(crate) next_override: ProcId
}

#[doc(hidden)]
#[repr(C)]
pub struct ProcInstance {
	pub proc: ProcId,
	/// The `proc_type` value this frame was invoked with, read back by `..()`.
	pub flags: u8,
	/// Override depth of the proc running in this frame (`0` is the most
	/// derived).
	pub override_depth: u8,
	pub mega_hack: u16,
	pub usr: values::Value,
	pub src: values::Value,
	pub context: *mut ExecutionContext,
	pub argslist_idx: values::ValueData,
	unk_1: u32,
	inner: ProcInstanceInner
}

impl ProcInstance {
	pub fn args_count(&self) -> u32 {
		*self.inner.args_count()
	}

	pub fn args(&self) -> *mut values::Value {
		*self.inner.args()
	}

	pub fn time_to_resume(&self) -> u32 {
		*self.inner.time_to_resume()
	}
}

#[versioned(
	Pre516 if crate::version::get().0 < 516,
	Post516,
)]
#[repr(C)]
struct ProcInstanceInner {
	#[only_in(Pre516)]
	unk_2: u32,
	#[only_in(Post516)]
	callback: u32,
	#[only_in(Post516)]
	callback_value: u32,
	pub args_count: u32,
	pub args: *mut values::Value,
	arg_local_store: [u8; 0x50],
	internal_arg_count: u32,
	external_arg_count: u32,
	pub time_to_resume: u32
}

/// BYOND's in-memory representation of a DM execution frame.
///
/// Because the struct layout varies across BYOND builds (for example, changing
/// on Windows at `516.1668`), read and write fields through the generated
/// `field()` and `field_mut()` accessor methods rather than direct field
/// access.
///
/// Pointers to an `ExecutionContext`
/// are valid only on BYOND's thread while the frame is alive.
#[versioned(
	Pre516 if crate::version::get().0 < 516,
	Pre1668 if cfg!(unix) || crate::version::get() <= (516, 1667),
	Post1668,
)]
#[doc(hidden)]
#[repr(C)]
pub struct ExecutionContext {
	pub proc_instance: *mut ProcInstance,
	pub next_context: *mut ExecutionContext,
	pub filename: strings::StringId,
	pub line: u32,
	pub bytecode: *mut u32,
	pub bytecode_offset: u16,
	pub test_flag: u8,
	#[only_in(Pre516, Pre1668)]
	exec_call_flags: u8,
	#[only_in(Post1668)]
	exec_call_flags: u32,
	cache: values::Value,
	cache_key: values::Value,
	scratch_ptr_a: u32,
	scratch_ptr_b: u32,
	pub dot: values::Value,
	pub locals: *mut values::Value,
	pub stack: *mut values::Value,
	pub locals_count: u16,
	pub stack_size: u16,
	iterator_stack: u32,
	pub current_iterator: *mut values::Value,
	pub iterator_allocated: u32,
	pub iterator_length: u32,
	pub iterator_index: u32,
	pub iterator_filter_type: values::Value,
	pub iterator_filter_bitflags: u32,
	#[only_in(Pre1668, Post1668)]
	pub iterator_kind: u8,
	pub infinite_loop_count: u32,
	#[only_in(Pre516)]
	pub iterator_kind: u8,
	not_suspended: u8,
	caller_chain_preserve_depth: u8,
	pub background: u8,
	exception_state: u8,
	pub throw_handler: u32,
	time_now: [u32; 2],
	cpu_clock_init: [u32; 2],
	cpu_clock_quantum: [u32; 2],
	loop_timeout: [u32; 2]
}

#[doc(hidden)]
#[repr(C)]
pub struct SuspendedProcsBuffer {
	pub buffer: *mut *mut ProcInstance
}

#[cfg(windows)]
#[doc(hidden)]
#[repr(C)]
pub struct SuspendedProcs {
	pub front: usize,
	pub back: usize,
	pub capacity: usize
}

#[cfg(unix)]
#[doc(hidden)]
#[repr(C)]
pub struct SuspendedProcs {
	pub back: usize,
	pub front: usize
}

#[cfg(test)]
mod layout_tests {
	use std::mem::{offset_of, size_of};

	#[test]
	fn execution_context_byond_515() {
		type Gen = super::ExecutionContextPre516;
		assert_eq!(size_of::<Gen>(), 0x94);
		assert_eq!(offset_of!(Gen, bytecode_offset), 0x14);
		assert_eq!(offset_of!(Gen, dot), 0x30);
		assert_eq!(offset_of!(Gen, locals), 0x38);
		assert_eq!(offset_of!(Gen, stack_size), 0x42);
		assert_eq!(offset_of!(Gen, current_iterator), 0x48);
		assert_eq!(offset_of!(Gen, infinite_loop_count), 0x64);
		assert_eq!(offset_of!(Gen, iterator_kind), 0x68);
		assert_eq!(offset_of!(Gen, background), 0x6B);
		assert_eq!(offset_of!(Gen, throw_handler), 0x70);
	}

	#[test]
	fn execution_context_linux_and_old_windows() {
		type Gen = super::ExecutionContextPre1668;
		assert_eq!(size_of::<Gen>(), 0x94);
		assert_eq!(offset_of!(Gen, bytecode_offset), 0x14);
		assert_eq!(offset_of!(Gen, dot), 0x30);
		assert_eq!(offset_of!(Gen, locals), 0x38);
		assert_eq!(offset_of!(Gen, stack_size), 0x42);
		assert_eq!(offset_of!(Gen, current_iterator), 0x48);
		assert_eq!(offset_of!(Gen, iterator_kind), 0x64);
		assert_eq!(offset_of!(Gen, infinite_loop_count), 0x68);
		assert_eq!(offset_of!(Gen, background), 0x6E);
		assert_eq!(offset_of!(Gen, throw_handler), 0x70);
	}

	#[test]
	fn execution_context_windows() {
		type Gen = super::ExecutionContextPost1668;
		assert_eq!(size_of::<Gen>(), 0x98);
		assert_eq!(offset_of!(Gen, bytecode_offset), 0x14);
		assert_eq!(offset_of!(Gen, dot), 0x34);
		assert_eq!(offset_of!(Gen, locals), 0x3C);
		assert_eq!(offset_of!(Gen, stack_size), 0x46);
		assert_eq!(offset_of!(Gen, current_iterator), 0x4C);
		assert_eq!(offset_of!(Gen, iterator_kind), 0x68);
		assert_eq!(offset_of!(Gen, infinite_loop_count), 0x6C);
		assert_eq!(offset_of!(Gen, background), 0x72);
		assert_eq!(offset_of!(Gen, throw_handler), 0x74);
	}

	#[test]
	fn proc_instance() {
		type Inner = super::ProcInstanceInnerPost516;
		let inner = offset_of!(super::ProcInstance, inner);
		assert_eq!(size_of::<super::ProcInstance>(), 0x90);
		assert_eq!(offset_of!(super::ProcInstance, override_depth), 0x05);
		assert_eq!(offset_of!(super::ProcInstance, context), 0x18);
		assert_eq!(inner + offset_of!(Inner, callback), 0x24);
		assert_eq!(inner + offset_of!(Inner, args_count), 0x2C);
		assert_eq!(inner + offset_of!(Inner, args), 0x30);
		assert_eq!(inner + offset_of!(Inner, external_arg_count), 0x88);
		assert_eq!(inner + offset_of!(Inner, time_to_resume), 0x8C);
		assert_eq!(inner + offset_of!(super::ProcInstanceInnerPre516, args_count), 0x28);
	}

	#[test]
	fn proc_entry() {
		let metadata = offset_of!(super::ProcEntry, metadata);
		assert_eq!(size_of::<super::ProcEntry>(), 44);
		assert_eq!(metadata + offset_of!(super::ProcMetadata, bytecode), 28);
		assert_eq!(metadata + offset_of!(super::ProcMetadata, next_override), 40);
	}
}

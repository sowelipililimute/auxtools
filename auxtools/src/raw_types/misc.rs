#![allow(non_camel_case_types)]
use std::ffi::c_void;

use super::strings;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct MiscId(u32);

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct BytecodeId(u32);

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct LocalsId(u32);

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct ParametersId(u32);

impl MiscId {
	pub const fn from_raw(id: u32) -> Self {
		Self(id)
	}

	pub const fn raw(self) -> u32 {
		self.0
	}
}

impl AsMiscId for MiscId {
	fn as_misc_id(&self) -> MiscId {
		*self
	}
}

pub trait AsMiscId {
	fn as_misc_id(&self) -> MiscId;
}

impl AsMiscId for BytecodeId {
	fn as_misc_id(&self) -> MiscId {
		MiscId(self.0)
	}
}

impl AsMiscId for LocalsId {
	fn as_misc_id(&self) -> MiscId {
		MiscId(self.0)
	}
}

impl AsMiscId for ParametersId {
	fn as_misc_id(&self) -> MiscId {
		MiscId(self.0)
	}
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Bytecode_V2 {
	pub count: u16,
	unk_0: u32,
	pub bytecode: *mut u32
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Locals_V2 {
	pub count: u16,
	refcount: u32,
	pub names: *const strings::VariableId
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Parameters_V2 {
	params_count_mul_4: u16,
	unk_0: u32,
	pub data: *const ParametersData
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union Misc_V2 {
	pub bytecode: Bytecode_V2,
	pub locals: Locals_V2,
	pub parameters: Parameters_V2
}

#[repr(C)]
pub struct ParametersData {
	unk_0: u32,
	unk_1: u32,
	pub name: strings::VariableId,
	unk_4: u32
}

impl Parameters_V2 {
	pub const fn count(&self) -> usize {
		(self.params_count_mul_4 / 4) as usize
	}
}

/// Points the misc bytecode entry `id` directly at `new_bytecode`
/// (`new_bytecode_count` words) for every proc sharing that entry.
///
/// Performs no copying and does not manage the buffer's lifetime. Returns
/// `false` without changing anything if BYOND has no entry `id`. Prefer
/// `Proc::set_bytecode` for managed bytecode replacement.
///
/// # Safety
///
/// The caller must ensure `new_bytecode` outlives every frame that may execute
/// it.
pub unsafe fn set_bytecode(id: BytecodeId, new_bytecode: *mut u32, new_bytecode_count: u16) -> bool {
	let misc = misc_entry(id.as_misc_id());
	if misc.is_null() {
		return false;
	}
	(*misc).bytecode.bytecode = new_bytecode;
	(*misc).bytecode.count = new_bytecode_count;
	true
}

unsafe fn misc_entry(id: MiscId) -> *mut Misc_V2 {
	let mut misc: *mut c_void = std::ptr::null_mut();
	if super::funcs::get_misc_by_id(&mut misc, id) != 1 {
		return std::ptr::null_mut();
	}
	misc as *mut Misc_V2
}

/// Increments a misc entry's reference count permanently so BYOND never frees
/// it.
///
/// Accepts any misc ID type (`MiscId`, `BytecodeId`, `LocalsId`, or
/// `ParametersId`). Returns `false` without changing anything if BYOND has no
/// entry `id`.
///
/// # Safety
///
/// Must be called on BYOND's thread.
pub unsafe fn add_ref<T: AsMiscId>(id: &T) -> bool {
	let misc = misc_entry(id.as_misc_id());
	if misc.is_null() {
		return false;
	}
	let Some(next) = (*misc).locals.refcount.checked_add(1) else {
		return false;
	};
	(*misc).locals.refcount = next;
	true
}

pub(crate) unsafe fn refcount(id: MiscId) -> Option<u32> {
	let misc = misc_entry(id);
	if misc.is_null() {
		return None;
	}
	Some((*misc).locals.refcount)
}

/// Returns the bytecode pointer and word count for misc entry `id`.
///
/// Returns a null pointer if BYOND has no entry `id`.
pub unsafe fn get_bytecode(id: BytecodeId) -> (*mut u32, u16) {
	let misc = misc_entry(id.as_misc_id());
	if misc.is_null() {
		return (std::ptr::null_mut(), 0);
	}
	((*misc).bytecode.bytecode, (*misc).bytecode.count)
}

/// Returns the local variable ID pointer and count for misc entry `id`.
///
/// Returns a null pointer if BYOND has no entry `id`.
pub unsafe fn get_locals(id: LocalsId) -> (*const strings::VariableId, usize) {
	let misc = misc_entry(id.as_misc_id());
	if misc.is_null() {
		return (std::ptr::null(), 0);
	}
	((*misc).locals.names, (*misc).locals.count as usize)
}

/// Returns the parameter data pointer and count for misc entry `id`.
///
/// Returns a null pointer if BYOND has no entry `id`.
pub unsafe fn get_parameters(id: ParametersId) -> (*const ParametersData, usize) {
	let misc = misc_entry(id.as_misc_id());
	if misc.is_null() {
		return (std::ptr::null(), 0);
	}
	((*misc).parameters.data, (*misc).parameters.count())
}

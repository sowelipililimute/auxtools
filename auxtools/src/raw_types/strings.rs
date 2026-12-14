//! Raw table identifiers for BYOND's string and variable-name tables.
//!
//! Contains `StringId` for the string table and `VariableId` for the
//! variable-name table.

use std::os::raw::c_char;

/// The index of a string in BYOND's string table.
///
/// A `StringId` holds no BYOND reference. When the last reference to a string
/// is released, BYOND frees it and the ID may later refer to a different
/// string or nothing. Hold a [`StringRef`](crate::StringRef) to keep the
/// string alive.
///
/// [`StringRef::id`](crate::StringRef::id) returns a string's `StringId`, and
/// [`StringRef::from_id`](crate::StringRef::from_id) converts a live ID back
/// into a `StringRef`. This type is also stored in the `string` field of
/// [`ValueData`](crate::raw_types::values::ValueData).
#[repr(C)]
#[derive(Copy, Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct StringId(pub(crate) u32);

impl StringId {
	/// Creates a `StringId` for `index` in BYOND's string table.
	pub const fn new(index: u32) -> Self {
		Self(index)
	}

	/// Returns this ID's index in BYOND's string table.
	pub const fn index(self) -> u32 {
		self.0
	}

	/// Returns `true` if this ID is not BYOND's sentinel for "no string".
	///
	/// Does not check whether a live entry exists in BYOND's string table for
	/// this ID.
	pub const fn is_valid(&self) -> bool {
		self.0 != 0xFFFF
	}
}

/// An index identifying a variable name in BYOND's variable-name table.
///
/// This indexes a separate table from BYOND's string table (`StringId`). Use
/// [`variable_name`] to resolve the ID to a `StringRef`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct VariableId(pub u32);

/// Returns the name of the variable `id` in the current world's variable-name
/// table.
///
/// Returns `None` when no world is initialized or `id` is past the table's end.
pub fn variable_name(_: crate::Byond, id: VariableId) -> Option<crate::StringRef> {
	unsafe {
		if super::funcs::VARIABLE_NAME_ENTRIES.is_null() || super::funcs::VARIABLE_NAME_COUNT.is_null() {
			return None;
		}
		if id.0 >= *super::funcs::VARIABLE_NAME_COUNT {
			return None;
		}
		let string_id = *(*super::funcs::VARIABLE_NAME_ENTRIES).add(id.0 as usize);
		Some(crate::StringRef::from_id(string_id))
	}
}

#[doc(hidden)]
#[repr(C)]
#[derive(Debug)]
pub struct StringEntry {
	pub data: *mut c_char,
	pub this: StringId,
	pub left: *mut StringEntry,
	pub right: *mut StringEntry,
	pub ref_count: u32,
	pub unk_1: u32,
	pub unk_2: u32,
	pub encoding: u8,
	/// Non-zero for proc path strings, preventing BYOND from freeing the entry.
	pub is_proc_name: u8
}

use std::cmp::Ordering;

use super::values::{self, ValueTag};

pub use super::values::ListId;

/// Returns the node in the tree under `root` whose key equals `key`, or null if
/// there is none.
///
/// Orders keys the way BYOND does: by tag byte first, then by `f32` value for
/// numbers (NaN compares equal to everything) and by the raw payload dword for
/// every other tag. Gives up after 128 levels, far deeper than any balanced
/// tree BYOND can hold, so a damaged tree cannot loop forever.
///
/// # Safety
///
/// `root` must be null or the root of a live associative tree, and the caller
/// must be on BYOND's thread.
pub unsafe fn find_key(root: *mut AssociativeListEntry, key: values::Value) -> *mut AssociativeListEntry {
	const MAX_DEPTH: usize = 128;
	let mut node = root;
	for _ in 0..MAX_DEPTH {
		if node.is_null() {
			break;
		}
		node = match compare(key, (*node).key) {
			Ordering::Equal => return node,
			Ordering::Less => (*node).left,
			Ordering::Greater => (*node).right
		};
	}
	std::ptr::null_mut()
}

fn compare(a: values::Value, b: values::Value) -> Ordering {
	if a.tag != b.tag {
		return a.tag.0.cmp(&b.tag.0);
	}
	if a.tag == ValueTag::Number {
		return unsafe { a.data.number.partial_cmp(&b.data.number) }.unwrap_or(Ordering::Equal);
	}
	unsafe { a.data.id.cmp(&b.data.id) }
}

/// A 32-byte red-black tree node in a DM list's associative map or `/alist`.
///
/// BYOND reads the key at offset `+0` and the child pointers at `+16` and
/// `+20`.
#[doc(hidden)]
#[repr(C)]
pub struct AssociativeListEntry {
	/// Entry key, holding no BYOND reference (the same value is also stored in
	/// a `vector_part` slot).
	pub key: values::Value,
	/// Associated value, holding a BYOND reference that is released when the
	/// tree is freed.
	pub value: values::Value,
	pub left: *mut AssociativeListEntry,
	pub right: *mut AssociativeListEntry,
	pub parent: *mut AssociativeListEntry,
	/// Red-black tree node color (`0` for red, `1` for black).
	pub color: u8
}

/// An 8-byte `/alist` record in BYOND's alist table (BYOND 516 and later).
///
/// Indexed by an `/alist` value's ID. A null `root` indicates an empty
/// `/alist`.
#[doc(hidden)]
#[repr(C)]
pub struct Alist {
	pub root: *mut AssociativeListEntry,
	/// Reference count for this `/alist`, starting at `1`.
	pub refcount: u32
}

#[doc(hidden)]
#[repr(C)]
pub struct List {
	pub vector_part: *mut values::Value,
	pub assoc_part: *mut AssociativeListEntry,
	pub allocated: u32,
	pub length: u32,
	pub refcount: u32,
	unknown: u32
}

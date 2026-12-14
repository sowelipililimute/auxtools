use crate::*;
use std::{ffi::CStr, fmt};

pub(crate) unsafe fn table_bytes<'a>(id: StringId) -> Option<&'a [u8]> {
	let mut entry: *mut raw_types::strings::StringEntry = std::ptr::null_mut();
	if unsafe { raw_types::funcs::get_string_table_entry(&mut entry, id) } != 1 || entry.is_null() {
		return None;
	}
	Some(unsafe { CStr::from_ptr((*entry).data) }.to_bytes())
}

pub(crate) fn text_of(bytes: &[u8]) -> String {
	if !bytes.contains(&0xFF) {
		return String::from_utf8_lossy(bytes).into_owned();
	}
	let mut text = Vec::with_capacity(bytes.len());
	let mut at = 0;
	while let Some(&byte) = bytes.get(at) {
		match (byte, bytes.get(at + 1)) {
			(crate::text_macros::MACRO, Some(&crate::text_macros::MACRO)) => at += 1,
			(crate::text_macros::MACRO, _) => at += 2,
			_ => {
				text.push(byte);
				at += 1;
			}
		}
	}
	String::from_utf8_lossy(&text).into_owned()
}

/// A DM string that holds one BYOND reference.
///
/// Like [`Value`], a `StringRef` exists only on BYOND's thread and is neither
/// `Send` nor `Sync`. Create one with [`Byond::string_ref`].
///
/// `String::from` strips BYOND's text macros and replaces invalid UTF-8 bytes.
/// `Display` and `Debug` format the string as a quoted DM string literal. Text
/// macros that DreamMaker produces from DM source compile back to the same
/// bytes, except that embedded expressions are not stored in the string and
/// appear as `[]`. Macro code 26 renders as `\strike` (which DreamMaker
/// 515.1637 and 516.1689 reject), and other codes that DreamMaker does not
/// produce from DM source appear as `{macro N}`. [`StringRef::to_bytes`]
/// returns a copy of the raw bytes, while the unsafe [`StringRef::as_bytes`]
/// borrows them from BYOND's string table.
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// fn greeting(byond: Byond) -> DMResult<StringRef> {
/// 	let name = byond.world().get_string(byond_string!("name"))?;
/// 	byond.string_ref(format!("Welcome to {name}"))
/// }
/// ```
pub struct StringRef {
	pub(crate) value: Value
}

impl StringRef {
	/// Converts `value` into a `StringRef` if it is a string, transferring its
	/// BYOND reference.
	///
	/// Drops `value` and returns `None` for any other value kind.
	pub fn from_value(value: Value) -> Option<Self> {
		if value.raw.tag != raw_types::values::ValueTag::String {
			return None;
		}

		Some(StringRef { value })
	}

	/// Creates a `StringRef` from a BYOND string ID, taking a new reference.
	///
	/// # Safety
	///
	/// Must be called on BYOND's thread after auxtools' first initialization,
	/// and `id` must name a string that exists in BYOND's string table.
	pub unsafe fn from_id(id: StringId) -> Self {
		StringRef {
			value: Value::from_raw_borrowed(raw_types::values::Value {
				tag: raw_types::values::ValueTag::String,
				data: raw_types::values::ValueData { string: id }
			})
		}
	}

	/// Returns this string's ID in BYOND's string table.
	///
	/// The ID stays valid only while this `StringRef`, or another reference,
	/// keeps the string alive.
	pub const fn id(&self) -> StringId {
		unsafe { self.value.raw.data.string }
	}

	/// Returns a [`Byond`] token, since a `StringRef` exists only on BYOND's
	/// thread.
	pub const fn byond(&self) -> Byond {
		self.value.byond()
	}

	/// Returns a copy of the string's raw bytes as stored by BYOND, without the
	/// trailing NUL.
	///
	/// The bytes are not guaranteed to be valid UTF-8 and retain BYOND's `0xFF`
	/// text macro sequences. Use `String::from` to get decoded text. Returns an
	/// empty `Vec` if BYOND has no entry for the string.
	pub fn to_bytes(&self) -> Vec<u8> {
		unsafe { self.as_bytes() }.to_vec()
	}

	/// Returns the same raw bytes as `to_bytes`, borrowed from BYOND's string
	/// table without copying.
	///
	/// # Safety
	///
	/// The returned slice points into BYOND's memory, so the string must not be
	/// freed or modified while the slice is live. Nothing may run DM code, end
	/// the world, or release a reference to the string during that lifetime,
	/// and this `StringRef` must hold a reference in the current world (one
	/// kept from an earlier world holds none).
	pub unsafe fn as_bytes(&self) -> &[u8] {
		unsafe { table_bytes(self.id()) }.unwrap_or(&[])
	}
}

impl Clone for StringRef {
	fn clone(&self) -> Self {
		StringRef { value: self.value.clone() }
	}
}

impl fmt::Display for StringRef {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{:?}", self)
	}
}

impl fmt::Debug for StringRef {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "\"{}\"", crate::text_macros::dm_source(unsafe { self.as_bytes() }))
	}
}

impl From<&StringRef> for String {
	fn from(string: &StringRef) -> String {
		text_of(unsafe { string.as_bytes() })
	}
}

impl From<StringRef> for String {
	fn from(string: StringRef) -> String {
		String::from(&string)
	}
}

impl From<StringRef> for Value {
	fn from(string: StringRef) -> Self {
		string.value
	}
}

impl From<&StringRef> for Value {
	fn from(string: &StringRef) -> Self {
		string.value.clone()
	}
}

#[cfg(test)]
mod tests {
	use super::text_of;

	#[test]
	fn text_of_drops_every_macro() {
		assert_eq!(text_of(b"a \xFF\x08\xFF\x03 b"), "a  b");
		assert_eq!(text_of(b"\xFF\xFF\x1F["), "[");
		assert_eq!(text_of(b"a\xFF"), "a");
	}
}

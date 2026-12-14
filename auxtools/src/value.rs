use std::{ffi::CStr, fmt, marker::PhantomData};

use crate::{
	raw_types::{
		funcs,
		strings::StringEntry,
		values::{Value as RawValue, ValueData, ValueTag}
	},
	string, Byond, DMResult, Error, ErrorKind, IntoArgs, IntoValue, List, StringId, StringRef
};

/// A DM value holding one BYOND reference.
///
/// A `Value` holds a reference from creation until it is dropped, and `Clone`
/// acquires another reference. Values are created only through a [`Byond`]
/// token (for example, [`Byond::number`] or [`Byond::string`]) or passed to a
/// hook by auxtools. Because `Value` exists only on BYOND's thread and is
/// neither `Send` nor `Sync`, its methods require no token and [`Value::byond`]
/// returns one.
///
/// A `Value` may be stored anywhere on BYOND's thread, including past the end
/// of its world. After its world ends, it may refer to nothing or to another
/// object that reused its ID, though using it remains memory-safe. Dropping
/// `null` or a number never calls into BYOND.
///
/// `PartialEq` and `Hash` compare the raw tag and data (identity), not DM's
/// `==`. `Display` formats `null`, numbers, and strings readably, and formats
/// other values as `Value(TAG, DATA)`. Use [`Value::format`] for BYOND's own
/// text representation.
///
/// Methods taking a variable name accept any
/// [`IntoVarName`](crate::IntoVarName), such as a
/// [`byond_string!`](crate::byond_string), a `&str`, or a [`StringRef`].
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// fn bump(counter: &Value, amount: f32) -> DMResult {
/// 	let count = counter.get_number(byond_string!("count"))? + amount;
/// 	counter.set(byond_string!("count"), count)?;
/// 	counter.call("on_bumped", (count,))?;
/// 	Ok(counter.byond().number(count))
/// }
/// ```
pub struct Value {
	pub(crate) raw: RawValue,
	phantom: PhantomData<*mut ()>
}

pub(crate) const fn counts_references(tag: ValueTag) -> bool {
	!matches!(tag, ValueTag::Null | ValueTag::Number)
}

impl PartialEq for Value {
	fn eq(&self, other: &Self) -> bool {
		unsafe { self.raw.tag == other.raw.tag && self.raw.data.id == other.raw.data.id }
	}
}

impl Eq for Value {}

impl std::hash::Hash for Value {
	fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
		unsafe {
			self.raw.tag.hash(state);
			self.raw.data.id.hash(state);
		}
	}
}

impl Drop for Value {
	fn drop(&mut self) {
		if counts_references(self.raw.tag) && !crate::held_releases::deferred(self.raw) {
			unsafe {
				funcs::dec_ref_count(self.raw);
			}
		}
	}
}

impl Value {
	pub(crate) const fn uncounted(raw: RawValue) -> Value {
		Value { raw, phantom: PhantomData }
	}

	/// Creates a `Value` from a raw `tag` and `data`, acquiring a new
	/// reference.
	///
	/// # Safety
	///
	/// Must be called on BYOND's thread after auxtools' first initialization,
	/// and `(tag, data)` must refer to an existing value in BYOND.
	pub unsafe fn new(tag: ValueTag, data: ValueData) -> Value {
		Self::from_raw_borrowed(RawValue { tag, data })
	}

	/// Wraps a raw value and acquires a new reference to it.
	///
	/// Use this for a raw value already referenced by something else, such as a
	/// stack frame variable.
	///
	/// If BYOND refuses the new reference (after `auxtools_full_shutdown` or
	/// when BYOND raises a runtime error), this returns `null` instead of a
	/// value that would release a reference it never acquired. Cloning a
	/// `Value` goes through this method, producing `null` in the same cases.
	///
	/// # Safety
	///
	/// Must be called on BYOND's thread after auxtools' first initialization,
	/// and `raw` must refer to an existing value in BYOND.
	pub unsafe fn from_raw_borrowed(raw: RawValue) -> Self {
		if counts_references(raw.tag) && funcs::inc_ref_count(raw) != 1 {
			return Self::uncounted(RawValue {
				tag: ValueTag::Null,
				data: ValueData { id: 0 }
			});
		}
		Self::uncounted(raw)
	}

	/// Wraps a raw value, taking ownership of a reference held by the caller.
	///
	/// Does not acquire a new reference. Dropping the returned `Value` releases
	/// the transferred reference.
	///
	/// # Safety
	///
	/// Must be called on BYOND's thread after auxtools' first initialization,
	/// and the caller must hold one reference to `raw` to transfer (for
	/// example, a value returned by BYOND).
	pub const unsafe fn from_raw_owned(raw: RawValue) -> Value {
		Self::uncounted(raw)
	}

	/// Returns this value's raw tag and data without acquiring a reference.
	///
	/// The returned raw value remains valid only while this `Value` or another
	/// reference keeps the object alive.
	pub const fn raw(&self) -> RawValue {
		self.raw
	}

	/// Returns a [`Byond`] token, since a `Value` exists only on BYOND's
	/// thread.
	pub const fn byond(&self) -> Byond {
		unsafe { Byond::new_unchecked() }
	}

	fn var_text(&self, name: StringId) -> String {
		String::from(unsafe { StringRef::from_id(name) })
	}

	/// Reads the variable `name` on this value.
	///
	/// Works on [`Byond::global`] for global variables and on [`Byond::world`]
	/// for `world` variables.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::VarRead`] if BYOND raises a runtime error while
	/// reading the variable (for example, on `null`), or any error from
	/// [`IntoVarName`](crate::IntoVarName).
	pub fn get(&self, name: impl crate::IntoVarName) -> DMResult {
		let (id, _held) = name.__var_name(self.byond())?;
		let mut out = RawValue {
			tag: ValueTag::Null,
			data: ValueData { id: 0 }
		};
		unsafe {
			if funcs::get_variable(&mut out, self.raw, id) != 1 {
				return Err(Error::new(ErrorKind::VarRead, format!("could not read {}.{}", self, self.var_text(id))));
			}
			Ok(Self::from_raw_borrowed(out))
		}
	}

	/// Reads the variable `name` on this value as a number.
	///
	/// # Errors
	///
	/// Returns any error from [`Value::get`], or [`ErrorKind::Type`] if the
	/// variable does not hold a number (a numeric string is an error).
	pub fn get_number(&self, name: impl crate::IntoVarName) -> DMResult<f32> {
		self.get(name)?.as_number()
	}

	/// Reads the variable `name` on this value as text.
	///
	/// BYOND's text macros are stripped, and invalid UTF-8 bytes are replaced.
	///
	/// # Errors
	///
	/// Returns any error from [`Value::get`], or [`ErrorKind::Type`] if the
	/// variable does not hold a string.
	pub fn get_string(&self, name: impl crate::IntoVarName) -> DMResult<String> {
		self.get(name)?.to_string_lossy()
	}

	/// Reads the variable `name` on this value as a [`List`].
	///
	/// # Errors
	///
	/// Returns any error from [`Value::get`], or [`ErrorKind::Type`] if the
	/// variable does not hold a list.
	pub fn get_list(&self, name: impl crate::IntoVarName) -> DMResult<List> {
		self.get(name)?.as_list()
	}

	/// Writes `value` to the variable `name` on this value.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::VarWrite`] if BYOND raises a runtime error while
	/// writing the variable (for example, on `null`), or any error from
	/// [`IntoVarName`](crate::IntoVarName) or from converting `value`.
	pub fn set(&self, name: impl crate::IntoVarName, value: impl IntoValue) -> DMResult<()> {
		let byond = self.byond();
		let (id, _held) = name.__var_name(byond)?;
		let value = value.into_value(byond)?;
		if unsafe { funcs::set_variable(self.raw, id, value.raw) } != 1 {
			return Err(Error::new(
				ErrorKind::VarWrite,
				format!("could not write to {}.{}", self, self.var_text(id))
			));
		}
		Ok(())
	}

	/// Returns the number this value holds.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if this value is not a number.
	pub fn as_number(&self) -> DMResult<f32> {
		match self.raw.tag {
			ValueTag::Number => Ok(unsafe { self.raw.data.number }),
			_ => Err(Error::new(ErrorKind::Type, format!("expected a number, got {}", self)))
		}
	}

	/// Returns the text of a string value.
	///
	/// BYOND's text macros are stripped, and invalid UTF-8 bytes are replaced.
	/// Use [`Value::format`] to format any value as text.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if this value is not a string, or
	/// [`ErrorKind::Other`] if BYOND's string table has no entry for it (which
	/// happens after `auxtools_full_shutdown`).
	pub fn to_string_lossy(&self) -> DMResult<String> {
		match self.raw.tag {
			ValueTag::String => match unsafe { string::table_bytes(self.raw.data.string) } {
				Some(bytes) => Ok(string::text_of(bytes)),
				None => Err(Error::new(ErrorKind::Other, "could not read string from BYOND's string table"))
			},
			_ => Err(Error::new(ErrorKind::Type, format!("expected a string, got {}", self)))
		}
	}

	/// Returns this value as a [`List`] that refers to the same DM list.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if DM's `islist()` refuses this value.
	pub fn as_list(&self) -> DMResult<List> {
		List::from_value(self)
	}

	/// Calls the proc `proc_name` on this value with `null` as `usr` and
	/// returns its result.
	///
	/// Underscores in `proc_name` are replaced with spaces. A DM runtime error
	/// in the called proc does not produce an `Err`: BYOND reports it as usual,
	/// and this method returns whatever the proc returned.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::NulInString`] if `proc_name` contains a NUL byte,
	/// [`ErrorKind::CallFailed`] if BYOND refuses the call (for example, for an
	/// unknown proc or a `null` receiver), or any error from converting `args`.
	pub fn call(&self, proc_name: impl AsRef<str>, args: impl IntoArgs) -> DMResult {
		let byond = self.byond();
		let name = byond.string_ref(proc_name.as_ref().replace('_', " "))?;
		let args = args.into_args(byond)?;
		let mut raw_args: Vec<RawValue> = args.into_iter().map(|arg| std::mem::ManuallyDrop::new(arg).raw).collect();
		let mut ret = RawValue {
			tag: ValueTag::Null,
			data: ValueData { id: 0 }
		};
		unsafe {
			if funcs::call_datum_proc_by_name(
				&mut ret,
				byond.null().raw,
				funcs::PROC_TYPE_DIRECT_CALL,
				name.id(),
				self.raw,
				raw_args.as_mut_ptr(),
				raw_args.len(),
				0,
				0
			) == 1
			{
				return Ok(Value::from_raw_owned(ret));
			}
		}
		Err(Error::new(
			ErrorKind::CallFailed,
			format!("could not call {} on {}", proc_name.as_ref(), self)
		))
	}

	/// Returns BYOND's text representation of this value as a [`StringRef`],
	/// using the same formatting rules as [`Value::format`].
	///
	/// # Errors
	///
	/// Returns an error if BYOND's text conversion fails.
	pub fn to_dmstring(&self) -> DMResult<StringRef> {
		match self.raw.tag {
			ValueTag::Null | ValueTag::Number | ValueTag::String => self.byond().string_ref(self.to_string()),
			_ => {
				let mut id = StringId::new(0);
				unsafe {
					if funcs::to_string(&mut id, self.raw) != 1 {
						return Err(Error::new(ErrorKind::Other, format!("could not convert {} to text", self)));
					}
					Ok(StringRef::from_id(id))
				}
			}
		}
	}

	/// Formats this value as text, using BYOND's text conversion for values
	/// other than `null`, numbers, and strings.
	///
	/// Formats `null` as `null`, numbers using Rust's `f32` formatting, and
	/// strings as quoted Rust string literals with BYOND's text macros
	/// stripped. Use [`Value::to_string_lossy`] to read a string value's text
	/// directly.
	///
	/// # Errors
	///
	/// Returns an error if BYOND's text conversion fails.
	pub fn format(&self) -> DMResult<String> {
		match self.raw.tag {
			ValueTag::Null | ValueTag::Number | ValueTag::String => Ok(self.to_string()),
			_ => Ok(String::from(self.to_dmstring()?))
		}
	}

	/// Returns this value's type path as text (for example, `"/datum/foo"`).
	///
	/// # Errors
	///
	/// Returns an error if the value has no `type` variable or BYOND cannot
	/// convert it to text.
	pub fn type_path(&self) -> DMResult<String> {
		self.get(crate::byond_string!("type"))?.format()
	}

	/// Returns `true` if this value's type path is exactly `type_path`.
	///
	/// Subtypes do not match. Returns `false` if the type cannot be read.
	pub fn is_exact_type(&self, type_path: impl AsRef<str>) -> bool {
		self.type_path().is_ok_and(|my_type| my_type == type_path.as_ref())
	}

	/// Returns whether this value is truthy in DM.
	///
	/// Returns `false` for `null`, the number `0`, and the empty string, and
	/// `true` for every other value.
	pub fn is_truthy(&self) -> bool {
		match self.raw.tag {
			ValueTag::Null => false,
			ValueTag::Number => unsafe { self.raw.data.number != 0.0 },
			ValueTag::String => unsafe { string::table_bytes(self.raw.data.string) }.is_some_and(|bytes| !bytes.is_empty()),
			_ => true
		}
	}
}

impl Clone for Value {
	fn clone(&self) -> Value {
		unsafe { Value::from_raw_borrowed(self.raw) }
	}
}

impl fmt::Display for Value {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self.raw.tag {
			ValueTag::String => {
				let mut entry: *mut StringEntry = std::ptr::null_mut();
				unsafe {
					if funcs::get_string_table_entry(&mut entry, self.raw.data.string) != 1 || entry.is_null() {
						return write!(f, "{}", self.raw);
					}
					write!(f, "{:?}", string::text_of(CStr::from_ptr((*entry).data).to_bytes()))
				}
			}
			_ => write!(f, "{}", self.raw)
		}
	}
}

impl fmt::Debug for Value {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self.raw.tag {
			ValueTag::Number => write!(f, "{:?}", unsafe { self.raw.data.number }),
			_ => fmt::Display::fmt(self, f)
		}
	}
}

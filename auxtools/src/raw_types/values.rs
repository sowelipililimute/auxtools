//! BYOND's uncounted raw value layout.
//!
//! Contains `Value` (a tag and 4-byte payload), its `ValueTag` byte, and its
//! `ValueData` union. Raw values hold no BYOND reference. Use `crate::Value`
//! for reference-counted access.

use super::strings;
use std::fmt;

macro_rules! value_tags {
	(
		$($variant:ident = $val:expr),* $(,)?
	) => {
		/// Type tag byte identifying the kind of a `raw_types::values::Value`.
		///
		/// Any byte is valid because newer BYOND builds may introduce tags beyond the
		/// named associated constants. `from_u8` and `name` return `None` for unnamed
		/// tags, and `Debug` and `Display` format them as `Unknown(0x..)`.
		#[repr(transparent)]
		#[derive(PartialEq, Eq, Copy, Clone, Hash)]
		pub struct ValueTag(pub u8);

		#[allow(non_upper_case_globals)]
		impl ValueTag {
			$(pub const $variant: ValueTag = ValueTag($val);)*

			/// Returns `Some(ValueTag(value))` if `value` matches a named tag constant, or
			/// `None` otherwise.
			///
			/// Construct `ValueTag(value)` directly to represent an unnamed tag byte.
			pub const fn from_u8(value: u8) -> Option<Self> {
				match value {
					$($val => Some(ValueTag($val)),)*
					_ => None,
				}
			}

			/// Returns the name of the associated constant equal to this tag (for example,
			/// `"Number"`), or `None` for an unnamed tag byte.
			pub const fn name(self) -> Option<&'static str> {
				match self.0 {
					$($val => Some(stringify!($variant)),)*
					_ => None,
				}
			}
		}
	};
}

value_tags! {
	Null = 0x00,
	Turf = 0x01,
	Obj = 0x02,
	Mob = 0x03,
	Area = 0x04,
	Client = 0x05,
	String = 0x06,

	MobTypepath = 0x08,
	ObjTypepath = 0x09,
	TurfTypepath = 0x0A,
	AreaTypepath = 0x0B,
	Resource = 0x0C,
	Image = 0x0D,
	World = 0x0E,

	List = 0x0F,
	ArgList = 0x10,
	MobVerbs = 0x11,
	ObjVerbs = 0x12,
	TurfVerbs = 0x13,
	AreaVerbs = 0x14,
	ClientVerbs = 0x15,
	SaveFileDir = 0x16,
	MobContents = 0x17,
	TurfContents = 0x18,
	AreaContents = 0x19,
	WorldContents = 0x1A,
	MobGroup = 0x1B,
	ObjContents = 0x1C,

	DatumTypepath = 0x20,
	Datum = 0x21,
	ErasedDatum = 0x22,
	SaveFile = 0x23,
	SaveFileTypepath = 0x24,
	ProcRef = 0x26,
	File = 0x27,
	ListTypepath = 0x28,
	Prefab = 0x29,
	Number = 0x2A,
	SaveFileEntry = 0x2B,
	MobVars = 0x2C,
	ObjVars = 0x2D,
	TurfVars = 0x2E,
	AreaVars = 0x2F,
	ClientVars = 0x30,
	Vars = 0x31,
	MobOverlays = 0x32,
	MobUnderlays = 0x33,
	ObjOverlays = 0x34,
	ObjUnderlays = 0x35,
	TurfOverlays = 0x36,
	TurfUnderlays = 0x37,
	AreaOverlays = 0x38,
	AreaUnderlays = 0x39,
	Appearance = 0x3A,
	ClientTypepath = 0x3B,
	Pointer = 0x3C,
	InitVarRecorder = 0x3D,
	CompilerNameConstant = 0x3E,
	ImageTypepath = 0x3F,
	ImageOverlays = 0x40,
	ImageUnderlays = 0x41,
	ImageVars = 0x42,
	ImageVerbs = 0x43,
	ImageContents = 0x44,
	ExtFunc = 0x45,
	ClientImages = 0x46,
	ClientScreen = 0x47,
	SaveFileVars = 0x48,
	ListVars = 0x49,
	Unnamed4A = 0x4A,
	TurfVisContents = 0x4B,
	ObjVisContents = 0x4C,
	MobVisContents = 0x4D,
	TurfVisLocs = 0x4E,
	ObjVisLocs = 0x4F,
	MobVisLocs = 0x50,
	WorldVars = 0x51,
	GlobalVars = 0x52,
	Filters = 0x53,
	ImageVisContents = 0x54,
	Alist = 0x55,
	PixLoc = 0x56,
	Vector = 0x57,
	Callee = 0x58,
	BuiltinTypepath = 0x59
}

#[cfg(feature = "internals")]
macro_rules! tag_eq_int {
	($($int:ty),*) => {$(
		/// Compares the whole integer, so mask a tag read from a dword with `& 0xFF` first.
		impl PartialEq<ValueTag> for $int {
			fn eq(&self, other: &ValueTag) -> bool {
				*self == other.0 as $int
			}
		}

		/// Compares the whole integer, so mask a tag read from a dword with `& 0xFF` first.
		impl PartialEq<$int> for ValueTag {
			fn eq(&self, other: &$int) -> bool {
				self.0 as $int == *other
			}
		}
	)*};
}

#[cfg(feature = "internals")]
tag_eq_int!(u8, u32);

impl fmt::Display for Value {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self.tag {
			ValueTag::Null => write!(f, "null"),
			ValueTag::Number => write!(f, "{}", unsafe { self.data.number }),
			_ => write!(f, "Value({}, {})", self.tag.0, unsafe { self.data.id })
		}
	}
}

impl fmt::Debug for Value {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self.tag {
			ValueTag::Number => write!(f, "{:?}", unsafe { self.data.number }),
			_ => fmt::Display::fmt(self, f)
		}
	}
}

impl fmt::Debug for ValueTag {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self.name() {
			Some(name) => f.write_str(name),
			None => write!(f, "Unknown({:#04x})", self.0)
		}
	}
}

impl fmt::Display for ValueTag {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		fmt::Debug::fmt(self, f)
	}
}

/// An ID identifying a DM list in BYOND's list table.
///
/// Stored in the `list` field of [`ValueData`] when a value's tag is
/// [`ValueTag::List`].
///
/// This type holds no BYOND reference, so it does not keep the list alive, and
/// is valid only for the world that issued it.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ListId(pub u32);

/// The 4-byte data payload of a raw BYOND value.
///
/// Which field is meaningful depends on the accompanying `ValueTag`:
///
/// - `number` (`f32`) for `ValueTag::Number` (and `0.0` for `null`)
/// - `string` (`StringId`) for `ValueTag::String`
/// - `list` for `ValueTag::List`
/// - `id` (`u32`) for all other value kinds, giving the index in BYOND's table
///   for that kind or reading any value's raw payload bits as an integer
#[repr(C)]
#[derive(Copy, Clone)]
pub union ValueData {
	pub string: strings::StringId,
	pub number: f32,
	pub id: u32,
	pub list: ListId
}

/// BYOND's uncounted 8-byte raw value representation (tag and 4-byte data).
///
/// Copying or dropping this type does not update BYOND's reference counts, so
/// a raw value can outlive the object it names. Use [`crate::Value`] for
/// reference-counted access.
///
/// `Display` and `Debug` format `null` and numbers directly and every other
/// value (including strings) as `Value(TAG, DATA)`, without calling BYOND.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct Value {
	/// The value's type tag.
	pub tag: ValueTag,
	/// The value's 4-byte data payload.
	///
	/// Which field of `ValueData` is valid depends on `tag`.
	pub data: ValueData
}

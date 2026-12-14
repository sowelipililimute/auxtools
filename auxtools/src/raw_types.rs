//! BYOND's raw value layout.
//!
//! [`values::Value`] pairs a [`values::ValueTag`] with a 4-byte
//! [`values::ValueData`] payload. Because it is `Copy` and holds no BYOND
//! reference, a raw value can outlive the object it names and is meaningful
//! only within the world that produced it. Raw values are passed to the
//! `unsafe` constructors on [`Value`](crate::Value) and received by
//! [`RawProcHook`](crate::RawProcHook)s.

#[cfg_attr(not(feature = "internals"), allow(dead_code))]
pub(crate) mod funcs;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
pub(crate) mod lists;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
pub(crate) mod misc;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
pub(crate) mod procs;
#[cfg_attr(not(feature = "internals"), allow(dead_code))]
pub(crate) mod strings;
pub mod values;

pub(crate) const unsafe fn slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
	if ptr.is_null() || len == 0 {
		return &[];
	}
	unsafe { std::slice::from_raw_parts(ptr, len) }
}

pub(crate) const unsafe fn slice_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
	if ptr.is_null() || len == 0 {
		return &mut [];
	}
	unsafe { std::slice::from_raw_parts_mut(ptr, len) }
}

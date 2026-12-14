use crate::{raw_types::values::ValueTag, Byond, DMResult, Error, ErrorKind, List, StringRef, Value, WeakValue};

/// A Rust value that can be converted into a DM [`Value`].
///
/// Implemented for [`Value`] and `&Value`, `()` (`null`), `f32`, `i32`, `u32`,
/// and `bool` (numbers, with `true` as `1`), `&str`, `&String`, and `String`
/// (DM strings), [`List`] and `&List`, [`StringRef`] and `&StringRef`,
/// `Option<T>` (`null` for `None`), and `Vec<T>` (a new DM list). Because DM
/// numbers are `f32`, an `i32` or `u32` past 2<sup>24</sup> loses precision.
///
/// Use [`Byond::value`] to perform a conversion directly. Methods that store
/// or pass values, such as [`Value::set`], [`List::append`], and
/// [`Value::call`], accept any `IntoValue`.
pub trait IntoValue {
	/// Converts `self` into a [`Value`].
	///
	/// # Errors
	///
	/// Returns an error if BYOND cannot create the value (for example, when a
	/// string contains a NUL byte).
	fn into_value(self, byond: Byond) -> DMResult<Value>;
}

impl IntoValue for Value {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self)
	}
}

impl IntoValue for &Value {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self.clone())
	}
}

impl IntoValue for () {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		Ok(byond.null())
	}
}

impl IntoValue for f32 {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		Ok(byond.number(self))
	}
}

impl IntoValue for i32 {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		Ok(byond.number(self as f32))
	}
}

impl IntoValue for u32 {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		Ok(byond.number(self as f32))
	}
}

impl IntoValue for bool {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		Ok(byond.number(if self { 1.0 } else { 0.0 }))
	}
}

impl IntoValue for &str {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		byond.string(self)
	}
}

impl IntoValue for &String {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		byond.string(self)
	}
}

impl IntoValue for String {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		byond.string(self)
	}
}

impl IntoValue for List {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self.into())
	}
}

impl IntoValue for &List {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self.into())
	}
}

impl IntoValue for StringRef {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self.into())
	}
}

impl IntoValue for &StringRef {
	fn into_value(self, _: Byond) -> DMResult<Value> {
		Ok(self.into())
	}
}

impl<T: IntoValue> IntoValue for Option<T> {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		match self {
			Some(value) => value.into_value(byond),
			None => Ok(byond.null())
		}
	}
}

impl<T: IntoValue> IntoValue for Vec<T> {
	fn into_value(self, byond: Byond) -> DMResult<Value> {
		let list = byond.new_list_with_len(0)?;
		for item in self {
			list.append(item)?;
		}
		Ok(list.into())
	}
}

/// Arguments passed to a DM proc call.
///
/// Implemented for `()` (no arguments), tuples of up to eight [`IntoValue`]s,
/// arrays and array references of `IntoValue`s, and slices and `Vec`s of
/// `IntoValue`s for argument lists whose length is determined at run time.
///
/// # Examples
///
/// ```no_run
/// # use auxtools::*;
/// # fn example(proc: Proc, target: Value) -> DMResult {
/// proc.call(())?;
/// proc.call((1.0, "two", &target))?;
/// proc.call([&target, &target])?;
/// # Ok(target)
/// # }
/// ```
pub trait IntoArgs {
	/// Converts `self` into a list of argument values.
	///
	/// # Errors
	///
	/// Returns an error if any argument cannot be converted into a [`Value`].
	fn into_args(self, byond: Byond) -> DMResult<Vec<Value>>;
}

impl IntoArgs for () {
	fn into_args(self, _: Byond) -> DMResult<Vec<Value>> {
		Ok(Vec::new())
	}
}

macro_rules! tuple_args {
	($($name:ident)+) => {
		impl<$($name: IntoValue),+> IntoArgs for ($($name,)+) {
			#[allow(non_snake_case)]
			fn into_args(self, byond: Byond) -> DMResult<Vec<Value>> {
				let ($($name,)+) = self;
				Ok(vec![$($name.into_value(byond)?),+])
			}
		}
	};
}

tuple_args!(A);
tuple_args!(A B);
tuple_args!(A B C);
tuple_args!(A B C D);
tuple_args!(A B C D E);
tuple_args!(A B C D E F);
tuple_args!(A B C D E F G);
tuple_args!(A B C D E F G H);

impl<T: IntoValue, const N: usize> IntoArgs for [T; N] {
	fn into_args(self, byond: Byond) -> DMResult<Vec<Value>> {
		self.into_iter().map(|arg| arg.into_value(byond)).collect()
	}
}

impl<T: IntoValue + Clone, const N: usize> IntoArgs for &[T; N] {
	fn into_args(self, byond: Byond) -> DMResult<Vec<Value>> {
		self.as_slice().into_args(byond)
	}
}

impl<T: IntoValue + Clone> IntoArgs for &[T] {
	fn into_args(self, byond: Byond) -> DMResult<Vec<Value>> {
		self.iter().map(|arg| arg.clone().into_value(byond)).collect()
	}
}

impl<T: IntoValue> IntoArgs for Vec<T> {
	fn into_args(self, byond: Byond) -> DMResult<Vec<Value>> {
		self.into_iter().map(|arg| arg.into_value(byond)).collect()
	}
}

/// A Rust value that can be extracted from a DM [`Value`].
///
/// Used by [`#[hook]`](macro@crate::hook) to convert hook arguments.
/// Implemented for [`Value`] and `&Value`, `f32`, `i32`, and `u32` (`i32` and
/// `u32` require a whole number in range), `bool` (using DM truthiness, where
/// `null`, `0`, and `""` are `false`), `String`, [`StringRef`], [`List`],
/// [`WeakValue`] (created with [`Value::downgrade`]), and `Option<T>` (`None`
/// for `null`).
pub trait FromValue<'a>: Sized {
	/// Reads `value` as `Self`.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`](crate::ErrorKind::Type) if `value` does not
	/// match the expected type, with a message such as
	/// `expected a number, got "abc"`. Converting to [`WeakValue`] propagates
	/// any error from [`Value::downgrade`] instead.
	fn from_value(value: &'a Value) -> DMResult<Self>;
}

fn mismatch(expected: &str, value: &Value) -> Error {
	Error::new(ErrorKind::Type, format!("expected {}, got {}", expected, value))
}

impl<'a> FromValue<'a> for Value {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		Ok(value.clone())
	}
}

impl<'a> FromValue<'a> for &'a Value {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		Ok(value)
	}
}

impl<'a> FromValue<'a> for f32 {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		value.as_number().map_err(|_| mismatch("a number", value))
	}
}

impl<'a> FromValue<'a> for i32 {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		match value.as_number() {
			Ok(n) if n.fract() == 0.0 && n >= i32::MIN as f32 && n < i32::MAX as f32 => Ok(n as i32),
			_ => Err(mismatch("a whole number that fits an i32", value))
		}
	}
}

impl<'a> FromValue<'a> for u32 {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		match value.as_number() {
			Ok(n) if n.fract() == 0.0 && n >= 0.0 && n < u32::MAX as f32 => Ok(n as u32),
			_ => Err(mismatch("a whole number that fits a u32", value))
		}
	}
}

impl<'a> FromValue<'a> for bool {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		Ok(value.is_truthy())
	}
}

impl<'a> FromValue<'a> for String {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		value.to_string_lossy().map_err(|_| mismatch("a string", value))
	}
}

impl<'a> FromValue<'a> for StringRef {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		StringRef::from_value(value.clone()).ok_or_else(|| mismatch("a string", value))
	}
}

impl<'a> FromValue<'a> for List {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		value.as_list()
	}
}

impl<'a> FromValue<'a> for WeakValue {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		value.downgrade()
	}
}

impl<'a, T: FromValue<'a>> FromValue<'a> for Option<T> {
	fn from_value(value: &'a Value) -> DMResult<Self> {
		if value.raw.tag == ValueTag::Null {
			return Ok(None);
		}
		T::from_value(value).map(Some)
	}
}

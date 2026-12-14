use std::cell::{Cell, RefCell};

use crate::{Byond, ByondStatic, DMResult, Error, ErrorKind, StringId, StringRef};

/// A DM variable name created by [`byond_string!`](crate::byond_string).
///
/// A `VarName` holds no BYOND data. When a world initializes, auxtools interns
/// its string into a lookup table, so passing one to
/// [`Value::get`](crate::Value::get) or [`Value::set`](crate::Value::set) is
/// as fast as passing a [`StringRef`]. Using a `VarName` when no world is
/// initialized fails with [`ErrorKind::NoWorld`].
pub struct VarName {
	name: &'static str,
	id: ByondStatic<Cell<Option<StringId>>>
}

impl VarName {
	#[doc(hidden)]
	pub const fn __new(name: &'static str) -> Self {
		Self {
			name,
			id: ByondStatic::new(Cell::new(None))
		}
	}

	/// Returns the variable's name.
	pub const fn name(&self) -> &'static str {
		self.name
	}
}

inventory::collect!(&'static VarName);

static HELD: ByondStatic<RefCell<Vec<StringRef>>> = ByondStatic::new(RefCell::new(Vec::new()));

pub(crate) fn intern_all(byond: Byond) -> Result<(), String> {
	let mut held = HELD.get(byond).try_borrow_mut().map_err(|_| "the interned strings are busy".to_owned())?;
	for name in inventory::iter::<&'static VarName> {
		let string = byond
			.string_ref(name.name)
			.map_err(|e| format!("could not intern byond_string!({:?}): {}", name.name, e))?;
		name.id.get(byond).set(Some(string.id()));
		held.push(string);
	}
	Ok(())
}

pub(crate) fn forget_all(byond: Byond) {
	for name in inventory::iter::<&'static VarName> {
		name.id.get(byond).set(None);
	}
	let dropped = HELD.get(byond).try_borrow_mut().map(|mut held| std::mem::take(&mut *held));
	drop(dropped);
}

/// Creates a `&'static` [`VarName`] from a string literal.
///
/// Every `byond_string!` literal is interned when a world initializes and
/// released when the world shuts down. A literal containing a NUL byte causes
/// initialization to fail.
///
/// # Examples
///
/// ```no_run
/// # use auxtools::*;
/// # fn example(mob: Value) -> DMResult {
/// let health = mob.get_number(byond_string!("health"))?;
/// # Ok(mob)
/// # }
/// ```
#[macro_export]
macro_rules! byond_string {
	($s:literal) => {{
		static NAME: $crate::VarName = $crate::VarName::__new($s);
		$crate::__macro_support::inventory::submit!(&NAME);
		&NAME
	}};
}

mod sealed {
	pub trait Sealed {}
}

/// A DM variable name accepted by variable-access methods.
///
/// Implemented for `&VarName` (from [`byond_string!`](crate::byond_string)),
/// `&str`, `&String`, [`StringRef`], and `&StringRef`. Passing a `&VarName`
/// costs the same as a `StringRef`, whereas a `&str` is interned on each call.
pub trait IntoVarName: sealed::Sealed {
	#[doc(hidden)]
	fn __var_name(self, byond: Byond) -> DMResult<(StringId, Option<StringRef>)>;
}

impl sealed::Sealed for &VarName {}
impl IntoVarName for &VarName {
	fn __var_name(self, byond: Byond) -> DMResult<(StringId, Option<StringRef>)> {
		match self.id.get(byond).get() {
			Some(id) => Ok((id, None)),
			None => Err(Error::new(
				ErrorKind::NoWorld,
				format!("cannot use byond_string!({:?}) while no world is initialized", self.name)
			))
		}
	}
}

impl sealed::Sealed for &str {}
impl IntoVarName for &str {
	fn __var_name(self, byond: Byond) -> DMResult<(StringId, Option<StringRef>)> {
		let string = byond.string_ref(self)?;
		Ok((string.id(), Some(string)))
	}
}

impl sealed::Sealed for &String {}
impl IntoVarName for &String {
	fn __var_name(self, byond: Byond) -> DMResult<(StringId, Option<StringRef>)> {
		self.as_str().__var_name(byond)
	}
}

impl sealed::Sealed for &StringRef {}
impl IntoVarName for &StringRef {
	fn __var_name(self, _: Byond) -> DMResult<(StringId, Option<StringRef>)> {
		Ok((self.id(), None))
	}
}

impl sealed::Sealed for StringRef {}
impl IntoVarName for StringRef {
	fn __var_name(self, _: Byond) -> DMResult<(StringId, Option<StringRef>)> {
		Ok((self.id(), Some(self)))
	}
}

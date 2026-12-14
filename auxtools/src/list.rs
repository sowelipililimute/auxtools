use std::num::NonZeroU32;

use crate::{
	raw_types::{
		funcs, lists,
		values::{Value as RawValue, ValueData, ValueTag}
	},
	Byond, DMResult, Error, ErrorKind, IntoValue, Value
};

/// A 1-based position in a DM list.
///
/// Positions start at 1, as in DM, so `ListIndex` cannot be 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListIndex(NonZeroU32);

impl ListIndex {
	/// Returns the position `index`, or `None` for 0.
	pub const fn new(index: u32) -> Option<Self> {
		match NonZeroU32::new(index) {
			Some(index) => Some(Self(index)),
			None => None
		}
	}

	/// Returns the 1-based position.
	pub const fn get(self) -> u32 {
		self.0.get()
	}
}

impl From<NonZeroU32> for ListIndex {
	fn from(index: NonZeroU32) -> Self {
		Self(index)
	}
}

/// A DM list that holds one BYOND reference.
///
/// Like [`Value`], a `List` exists only on BYOND's thread and is neither `Send`
/// nor `Sync`. Create one with [`Byond::new_list`], or convert a value with
/// [`Value::as_list`], which accepts anything DM's `islist()` accepts
/// (including `/alist`). `Value::from` converts a `List` back into a [`Value`].
///
/// Positional and associative access use separate methods: [`List::get`] and
/// [`List::set`] take a 1-based [`ListIndex`], while [`List::get_key`] and
/// [`List::set_key`] take a key. [`List::iter`] yields entries in order.
///
/// # Examples
///
/// ```no_run
/// use auxtools::*;
///
/// fn sum(values: &List) -> DMResult<f32> {
/// 	let mut total = 0.0;
/// 	for value in values.iter() {
/// 		total += value.as_number()?;
/// 	}
/// 	values.append(total)?;
/// 	Ok(total)
/// }
/// ```
pub struct List {
	value: Value
}

impl List {
	/// Converts `value` into a `List` if DM's `islist()` accepts it.
	///
	/// The returned `List` holds its own BYOND reference.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if DM's `islist()` rejects `value`.
	pub fn from_value(value: &Value) -> DMResult<Self> {
		if !Self::is_list(value) {
			return Err(Error::new(ErrorKind::Type, format!("expected a list, got {}", value)));
		}

		Ok(Self { value: value.clone() })
	}

	pub(crate) fn create(_: Byond, len: u32) -> DMResult<Self> {
		let mut id = lists::ListId(0);
		if unsafe { funcs::create_list(&mut id, len) } != 1 {
			return Err(Error::new(ErrorKind::Other, format!("BYOND could not make a list of {} entries", len)));
		}
		let raw = RawValue {
			tag: ValueTag::List,
			data: ValueData { id: id.0 }
		};
		Ok(Self {
			value: unsafe { Value::from_raw_owned(raw) }
		})
	}

	/// Returns a [`Byond`] token, since a `List` exists only on BYOND's thread.
	pub const fn byond(&self) -> Byond {
		self.value.byond()
	}

	pub(crate) fn read(&self, index: &Value) -> DMResult {
		let mut out = RawValue {
			tag: ValueTag::Null,
			data: ValueData { id: 0 }
		};
		unsafe {
			if funcs::get_assoc_element(&mut out, self.value.raw, index.raw) == 1 {
				return Ok(Value::from_raw_owned(out));
			}
		}
		Err(Error::new(ErrorKind::Other, format!("could not read entry {} of the list", index)))
	}

	pub(crate) fn write(&self, index: &Value, value: impl IntoValue) -> DMResult<()> {
		let value = value.into_value(self.byond())?;
		if unsafe { funcs::set_assoc_element(self.value.raw, index.raw, value.raw) } == 1 {
			return Ok(());
		}
		Err(Error::new(ErrorKind::Other, format!("could not write entry {} of the list", index)))
	}

	fn positions(&self) -> DMResult<()> {
		if self.is_alist() {
			return Err(Error::new(ErrorKind::Type, "an alist has keys, not positions: use get_key or set_key"));
		}
		Ok(())
	}

	fn key(&self, key: impl IntoValue) -> DMResult {
		let key = key.into_value(self.byond())?;
		if key.raw.tag == ValueTag::Number && !self.is_alist() {
			return Err(Error::new(
				ErrorKind::Type,
				format!(
					"a number reads a position of a list, not a key: use get or set with ListIndex for {}",
					key
				)
			));
		}
		Ok(key)
	}

	/// Returns the entry at the 1-based position `index`.
	///
	/// For an entry with an associated value, this returns its key, matching
	/// `L[index]` in DM.
	///
	/// # Errors
	///
	/// Returns an error if `index` is past the end of the list, or
	/// [`ErrorKind::Type`] if this list is an `/alist` (which has no positional
	/// entries).
	pub fn get(&self, index: ListIndex) -> DMResult {
		self.positions()?;
		self.read(&self.byond().number(index.get() as f32))
	}

	/// Sets the entry at the 1-based position `index` to `value`.
	///
	/// # Errors
	///
	/// Returns an error if `index` is past the end of the list, or
	/// [`ErrorKind::Type`] if this list is an `/alist` (which has no positional
	/// entries).
	pub fn set(&self, index: ListIndex, value: impl IntoValue) -> DMResult<()> {
		self.positions()?;
		self.write(&self.byond().number(index.get() as f32), value)
	}

	/// Returns the value associated with `key`, matching `L[key]` in DM.
	///
	/// Returns `null` if `key` is not present.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if `key` is a number and this list is not an
	/// `/alist` (use [`List::get`] for numeric positions), or an error if BYOND
	/// raises a runtime error.
	pub fn get_key(&self, key: impl IntoValue) -> DMResult {
		let key = self.key(key)?;
		self.read(&key)
	}

	/// Associates `value` with `key`, matching `L[key] = value` in DM.
	///
	/// Appends `key` to the list if it is not already present.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if `key` is a number and this list is not an
	/// `/alist` (use [`List::set`] for numeric positions), or an error if BYOND
	/// raises a runtime error.
	pub fn set_key(&self, key: impl IntoValue, value: impl IntoValue) -> DMResult<()> {
		let key = self.key(key)?;
		self.write(&key, value)
	}

	/// Appends `value` to the end of the list.
	///
	/// # Errors
	///
	/// Returns an error if converting `value` fails or if BYOND raises a
	/// runtime error.
	pub fn append(&self, value: impl IntoValue) -> DMResult<()> {
		let value = value.into_value(self.byond())?;
		if unsafe { funcs::append_to_list(self.value.raw, value.raw) } != 1 {
			return Err(Error::new(ErrorKind::Other, format!("could not append {} to the list", value)));
		}
		Ok(())
	}

	/// Removes the first entry equal to `value`, if present.
	///
	/// # Errors
	///
	/// Returns an error if converting `value` fails or if BYOND raises a
	/// runtime error.
	pub fn remove(&self, value: impl IntoValue) -> DMResult<()> {
		let value = value.into_value(self.byond())?;
		if unsafe { funcs::remove_from_list(self.value.raw, value.raw) } != 1 {
			return Err(Error::new(ErrorKind::Other, format!("could not remove {} from the list", value)));
		}
		Ok(())
	}

	/// Returns the number of entries in the list, matching DM's `length()`.
	///
	/// An entry with an associated value counts once. Returns 0 if BYOND cannot
	/// read the length.
	pub fn len(&self) -> u32 {
		let mut length: u32 = 0;
		if unsafe { funcs::get_length(&mut length, self.value.raw) } != 1 {
			return 0;
		}
		length
	}

	/// Returns `true` if the list has no entries.
	pub fn is_empty(&self) -> bool {
		self.len() == 0
	}

	/// Returns an iterator over the list's entries in order, matching
	/// `for (var/x in L)` in DM.
	///
	/// For an `/alist`, the yielded entries are its keys, and the list is never
	/// read by position. If its pairs cannot be read (see `alist_pairs`), the
	/// iterator yields nothing.
	pub fn iter(&self) -> ListIter {
		ListIter {
			alist: self.is_alist().then(|| self.alist_pairs().unwrap_or_default().into_iter()),
			list: List { value: self.value.clone() },
			next: 1
		}
	}

	/// Returns `true` if this list is an `/alist` (BYOND 516 and later).
	pub fn is_alist(&self) -> bool {
		self.value.raw.tag == ValueTag::Alist
	}

	/// Returns every `(key, value)` pair of an `/alist`, in the order of
	/// `for (var/k in A)`.
	///
	/// # Errors
	///
	/// Returns [`ErrorKind::Type`] if this list is not an `/alist`. Returns
	/// `ErrorKind::Other` after `auxtools_full_shutdown` or if BYOND's alist
	/// table has no record for this list.
	pub fn alist_pairs(&self) -> DMResult<Vec<(Value, Value)>> {
		if !self.is_alist() {
			return Err(Error::new(ErrorKind::Type, "expected an alist, got a list"));
		}

		let id = unsafe { self.value.raw.data.id } as usize;
		let record = unsafe {
			if !crate::hooks::intercepts_runtimes() {
				return Err(Error::new(ErrorKind::Other, "auxtools has been shut down"));
			}
			if funcs::ALIST_TABLE.is_null()
				|| (*funcs::ALIST_TABLE).is_null()
				|| funcs::ALIST_TABLE_COUNT.is_null()
				|| id >= *funcs::ALIST_TABLE_COUNT as usize
			{
				return Err(Error::new(ErrorKind::Other, format!("alist ID {} is outside the alist table", id)));
			}
			*(*funcs::ALIST_TABLE).add(id)
		};
		if record.is_null() {
			return Err(Error::new(ErrorKind::Other, format!("alist ID {} has no record", id)));
		}

		let mut pairs = vec![];
		let mut node = unsafe { (*record).root };
		let mut pending = vec![];
		loop {
			while !node.is_null() {
				pending.push(node);
				node = unsafe { (*node).left };
			}
			let Some(entry) = pending.pop() else {
				break;
			};
			unsafe {
				pairs.push((Value::from_raw_borrowed((*entry).key), Value::from_raw_borrowed((*entry).value)));
				node = (*entry).right;
			}
		}

		Ok(pairs)
	}

	/// Returns `true` if DM's `islist()` accepts `value`.
	///
	/// A pointer to a list is not a list.
	pub fn is_list(value: &Value) -> bool {
		let mut is_list: u8 = 0;
		unsafe { funcs::value_is_list(&mut is_list, value.raw) == 1 && is_list != 0 }
	}
}

/// An iterator over the entries of a [`List`], created by [`List::iter`].
pub struct ListIter {
	list: List,
	alist: Option<std::vec::IntoIter<(Value, Value)>>,
	next: u32
}

impl Iterator for ListIter {
	type Item = Value;

	fn next(&mut self) -> Option<Value> {
		if let Some(pairs) = &mut self.alist {
			return pairs.next().map(|(key, _)| key);
		}
		if self.next > self.list.len() {
			return None;
		}
		let entry = self.list.read(&self.list.byond().number(self.next as f32)).ok()?;
		self.next += 1;
		Some(entry)
	}
}

impl IntoIterator for &List {
	type IntoIter = ListIter;
	type Item = Value;

	fn into_iter(self) -> ListIter {
		self.iter()
	}
}

impl Clone for List {
	fn clone(&self) -> Self {
		Self { value: self.value.clone() }
	}
}

impl std::fmt::Debug for List {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "List({})", self.value)
	}
}

impl From<List> for Value {
	fn from(list: List) -> Self {
		list.value
	}
}

impl From<&List> for Value {
	fn from(list: &List) -> Self {
		list.value.clone()
	}
}

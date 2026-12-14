use crate::{byond_string, raw_types, Byond, DMResult, StringRef, Value};
use std::{
	collections::hash_map::RandomState,
	hash::BuildHasher,
	sync::{
		atomic::{AtomicU64, Ordering::Relaxed},
		LazyLock
	}
};

type Id = (u64, u64);

struct Issuer {
	namespace: u64,
	next: AtomicU64
}

impl Issuer {
	fn new() -> Self {
		Self {
			namespace: RandomState::new().hash_one(std::process::id()),
			next: AtomicU64::new(1)
		}
	}

	fn issue(&self) -> Id {
		(self.namespace, self.next.fetch_add(1, Relaxed))
	}
}

static ISSUER: LazyLock<Issuer> = LazyLock::new(Issuer::new);

fn id_text((namespace, serial): Id) -> String {
	format!("{:x}-{}", namespace, serial)
}

fn parse_id(text: &[u8]) -> Option<Id> {
	let (namespace, serial) = std::str::from_utf8(text).ok()?.split_once('-')?;
	Some((u64::from_str_radix(namespace, 16).ok()?, serial.parse().ok()?))
}

fn id_of(val: &Value) -> Option<Id> {
	let text = StringRef::from_value(val.get(byond_string!("__auxtools_weakref_id")).ok()?)?;
	parse_id(&text.to_bytes())
}

/// A weak reference to a DM datum that does not keep it alive.
///
/// Because a `WeakValue` holds no BYOND reference, it is `Copy`, `Send`, and
/// `Sync`, and can be stored in a `static` or sent across threads. Create one
/// with [`Value::downgrade`] and resolve it on BYOND's thread with
/// [`WeakValue::upgrade`].
///
/// The datum's type must declare `var/__auxtools_weakref_id` in DM, where
/// auxtools stores an ID for it. Other auxtools libraries in the same world
/// share that ID.
///
/// # Examples
///
/// ```no_run
/// use std::sync::Mutex;
///
/// use auxtools::*;
///
/// static WATCHED: Mutex<Option<WeakValue>> = Mutex::new(None);
///
/// fn watch(datum: &Value) -> DMResult<()> {
/// 	*WATCHED.lock().unwrap() = Some(datum.downgrade()?);
/// 	Ok(())
/// }
///
/// fn watched(byond: Byond) -> Value {
/// 	let weak = *WATCHED.lock().unwrap();
/// 	weak.map_or(byond.null(), |weak| weak.upgrade_or_null(byond))
/// }
/// ```
#[derive(Copy, Clone)]
pub struct WeakValue {
	inner: raw_types::values::Value,
	id: Id
}

impl WeakValue {
	pub(crate) fn new(val: &Value) -> DMResult<Self> {
		if let Some(id) = id_of(val) {
			return Ok(Self { inner: val.raw, id });
		}

		let id = ISSUER.issue();
		val.set(byond_string!("__auxtools_weakref_id"), id_text(id))?;
		Ok(Self { inner: val.raw, id })
	}

	/// Returns the referenced datum, or `None` if it is no longer alive.
	///
	/// Returns `None` if the datum was deleted (even if another datum took its
	/// place), if DM code modified its `__auxtools_weakref_id`, or if no world
	/// is initialized.
	pub fn upgrade(&self, _byond: Byond) -> Option<Value> {
		let unowned = std::mem::ManuallyDrop::new(Value::uncounted(self.inner));
		if id_of(&unowned) != Some(self.id) {
			return None;
		}

		Some(unsafe { Value::from_raw_borrowed(self.inner) })
	}

	/// Returns the referenced datum, or `null` if it is no longer alive.
	///
	/// Behaves like [`WeakValue::upgrade`], returning `null` instead of `None`.
	pub fn upgrade_or_null(&self, byond: Byond) -> Value {
		self.upgrade(byond).unwrap_or_else(|| byond.null())
	}
}

impl Value {
	/// Creates a [`WeakValue`] referencing this datum.
	///
	/// Reads `__auxtools_weakref_id` on the datum and reuses its ID if it
	/// already holds one in auxtools' format (from this or another auxtools
	/// library), writing a new ID otherwise.
	///
	/// # Errors
	///
	/// Returns an error if `__auxtools_weakref_id` cannot be read or written,
	/// such as when the type does not declare that variable or this value is
	/// neither a datum nor an atom.
	pub fn downgrade(&self) -> DMResult<WeakValue> {
		WeakValue::new(self)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ids_past_f32_precision_stay_distinct() {
		let namespace = Issuer::new().namespace;
		let ids = [1 << 24, (1 << 24) + 1, u32::MAX as u64 + 1].map(|serial| (namespace, serial));
		for id in ids {
			assert_eq!(
				parse_id(id_text(id).as_bytes()),
				Some(id),
				"parsing {:?} did not give back id {:?}",
				id_text(id),
				id
			);
		}
		assert_ne!(id_text(ids[0]), id_text(ids[1]));
	}

	#[test]
	fn a_second_library_never_reissues_an_adopted_id() {
		let (first, second) = (Issuer::new(), Issuer::new());
		let adopted = parse_id(id_text(first.issue()).as_bytes());
		let reissued = parse_id(id_text(second.issue()).as_bytes());
		assert_ne!(
			adopted, reissued,
			"the second library adopted the first library's id for a datum, then issued the same id to a new datum, which can reuse the slot"
		);
	}
}

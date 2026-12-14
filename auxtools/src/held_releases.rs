use std::{
	marker::PhantomData,
	sync::{
		atomic::{AtomicBool, AtomicU32, Ordering},
		Mutex, PoisonError
	}
};

use crate::{
	raw_types::{
		funcs,
		values::{Value as RawValue, ValueTag}
	},
	Byond
};

static HOLDS: AtomicU32 = AtomicU32::new(0);

static HELD: Mutex<Vec<RawValue>> = Mutex::new(Vec::new());

static WORLD_ENDED_WHILE_HELD: AtomicBool = AtomicBool::new(false);

static WORLD_ENDS: AtomicU32 = AtomicU32::new(0);

pub struct HeldReleases {
	byond_thread_only: PhantomData<*const ()>
}

impl Drop for HeldReleases {
	fn drop(&mut self) {
		HOLDS.fetch_sub(1, Ordering::Relaxed);
	}
}

pub fn hold(_byond: Byond) -> HeldReleases {
	if HOLDS.fetch_add(1, Ordering::Relaxed) == 0 && WORLD_ENDED_WHILE_HELD.swap(false, Ordering::Relaxed) {
		HELD.lock().unwrap_or_else(PoisonError::into_inner).clear();
	}
	HeldReleases {
		byond_thread_only: PhantomData
	}
}

pub fn release_held(_byond: Byond) {
	if HOLDS.load(Ordering::Relaxed) != 0 {
		return;
	}
	let held = std::mem::take(&mut *HELD.lock().unwrap_or_else(PoisonError::into_inner));
	if WORLD_ENDED_WHILE_HELD.swap(false, Ordering::Relaxed) {
		return;
	}
	let ends = WORLD_ENDS.load(Ordering::Relaxed);
	for raw in held {
		if WORLD_ENDS.load(Ordering::Relaxed) != ends {
			return;
		}
		unsafe { funcs::dec_ref_count(raw) };
	}
}

#[inline]
pub(crate) fn deferred(raw: RawValue) -> bool {
	if HOLDS.load(Ordering::Relaxed) == 0 {
		return false;
	}
	if raw.tag == ValueTag::String && !WORLD_ENDED_WHILE_HELD.load(Ordering::Relaxed) {
		return false;
	}
	HELD.lock().unwrap_or_else(PoisonError::into_inner).push(raw);
	true
}

pub(crate) fn world_ended() {
	WORLD_ENDS.fetch_add(1, Ordering::Relaxed);
	HELD.lock().unwrap_or_else(PoisonError::into_inner).clear();
	if HOLDS.load(Ordering::Relaxed) != 0 {
		WORLD_ENDED_WHILE_HELD.store(true, Ordering::Relaxed);
	}
}

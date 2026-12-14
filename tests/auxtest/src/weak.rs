use std::sync::Mutex;

use auxtools::*;

static REMEMBERED: Mutex<Option<WeakValue>> = Mutex::new(None);

#[hook("/proc/auxtest_weak_remember")]
fn test_weak_remember(byond: Byond, someval: Value) {
	let weak = someval.downgrade()?;

	if weak.upgrade(byond).is_none() {
		return Err(runtime!("test_weak_remember: Failed to upgrade weak reference to existing value"));
	}

	*REMEMBERED.lock().unwrap() = Some(weak);
	byond.value(true)
}

#[hook("/proc/auxtest_weak_upgrades")]
fn test_weak_upgrades(byond: Byond) {
	let weak = REMEMBERED
		.lock()
		.unwrap()
		.take()
		.ok_or_else(|| runtime!("test_weak_upgrades: nothing remembered"))?;
	byond.value(weak.upgrade(byond).is_some())
}

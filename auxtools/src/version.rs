use std::sync::{
	atomic::{AtomicU32, Ordering},
	Once
};

static BYOND_VERSION_MAJOR: AtomicU32 = AtomicU32::new(0);
static BYOND_VERSION_MINOR: AtomicU32 = AtomicU32::new(0);

pub(crate) struct VersionedInit(pub(crate) fn());

inventory::collect!(VersionedInit);

pub(crate) fn init() -> Result<(), String> {
	let (major, minor) = byond_scan::version().map_err(|err| format!("could not read the BYOND version ({err})"))?;
	crate::registry::check_supported(major, minor)?;

	BYOND_VERSION_MAJOR.store(major, Ordering::Relaxed);
	BYOND_VERSION_MINOR.store(minor, Ordering::Relaxed);

	Ok(())
}

pub(crate) fn select_layouts() {
	static SELECTED: Once = Once::new();
	SELECTED.call_once(|| {
		for versioned in inventory::iter::<VersionedInit> {
			versioned.0();
		}
	});
}

/// Returns the running BYOND `(version, build)` pair, such as `(516, 1689)`.
///
/// Returns `(0, 0)` until the library's first initialization has read them.
pub fn get() -> (u32, u32) {
	(BYOND_VERSION_MAJOR.load(Ordering::Relaxed), BYOND_VERSION_MINOR.load(Ordering::Relaxed))
}

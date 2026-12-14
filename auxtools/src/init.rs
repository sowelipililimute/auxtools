use std::sync::atomic::{AtomicU8, Ordering};

use crate::Byond;

#[derive(PartialEq, Clone, Copy)]
#[repr(u8)]
pub enum InitLevel {
	Full,
	Partial,
	None
}

static REQUIRED_INIT: AtomicU8 = AtomicU8::new(InitLevel::Full as u8);

pub fn get_init_level() -> InitLevel {
	match REQUIRED_INIT.load(Ordering::Relaxed) {
		0 => InitLevel::Full,
		1 => InitLevel::Partial,
		_ => InitLevel::None
	}
}

pub fn set_init_level(level: InitLevel) {
	REQUIRED_INIT.store(level as u8, Ordering::Relaxed);
}

pub struct LibraryInitFunc(pub fn(Byond) -> Result<(), String>);

pub struct WorldInitFunc(pub fn(Byond) -> Result<(), String>);

pub struct WorldShutdownFunc(pub fn(Byond));

pub struct LibraryShutdownFunc(pub fn(Byond));

inventory::collect!(LibraryInitFunc);
inventory::collect!(WorldInitFunc);
inventory::collect!(WorldShutdownFunc);
inventory::collect!(LibraryShutdownFunc);

pub fn run_library_init(byond: Byond) -> Result<(), String> {
	for func in inventory::iter::<LibraryInitFunc> {
		func.0(byond)?;
	}

	Ok(())
}

pub fn run_world_init(byond: Byond) -> Result<(), String> {
	for func in inventory::iter::<WorldInitFunc> {
		func.0(byond)?;
	}

	Ok(())
}

pub fn run_world_shutdown(byond: Byond) {
	for func in inventory::iter::<WorldShutdownFunc> {
		let _ = crate::catch_panic(|| func.0(byond));
	}
}

pub fn run_library_shutdown(byond: Byond) {
	for func in inventory::iter::<LibraryShutdownFunc> {
		let _ = crate::catch_panic(|| func.0(byond));
	}
}

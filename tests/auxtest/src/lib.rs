use std::{
	cell::Cell,
	sync::{
		atomic::{AtomicBool, Ordering},
		Mutex
	}
};

use auxtools::*;

mod bytecode;
mod erased;
mod header;
mod hooks;
mod lists;
mod observers;
mod procs;
mod raw_hooks;
mod strings;
mod tables;
mod turfs;
mod typed;
mod value_from;
mod weak;

fn ref_count(string: &StringRef) -> u32 {
	unsafe {
		let mut entry: *mut internals::raw_types::strings::StringEntry = std::ptr::null_mut();
		if internals::raw_types::funcs::get_string_table_entry(&mut entry, string.id()) != 1 {
			return u32::MAX;
		}
		(*entry).ref_count
	}
}

static COUNTER: ByondCell<Cell<u32>> = ByondCell::new(|| Cell::new(0));

#[hook("/proc/auxtest_inc_counter")]
fn inc_counter(byond: Byond) {
	let counter = COUNTER.get(byond)?;
	counter.set(counter.get() + 1);
	byond.value(counter.get())
}

byond_ffi_fn! {
	fn auxtest_out(msg: &str) {
		eprintln!("\n{}", msg);
	}
}

static FAIL_NEXT_INIT: AtomicBool = AtomicBool::new(false);

byond_ffi_fn! {
	fn auxtest_fail_next_init() {
		FAIL_NEXT_INIT.store(true, Ordering::Relaxed);
	}
}

byond_ffi_fn! {
	fn auxtest_names_cleared_by_failed_init(byond: Byond) -> String {
		match byond.world().get(byond_string!("name")) {
			Err(e) if e.kind() == ErrorKind::NoWorld => "SUCCESS".to_owned(),
			Err(e) => format!("reading with a byond_string! name after a failed init returned unexpected error: {}", e),
			Ok(_) => "a byond_string! name outlived a failed init".to_owned()
		}
	}
}

static FAIL_NEXT_LIBRARY_INIT: AtomicBool = AtomicBool::new(false);
static LIBRARY_INITS: Mutex<u32> = Mutex::new(0);
static FAILING_LIBRARY_INITS: Mutex<u32> = Mutex::new(0);

byond_ffi_fn! {
	fn auxtest_fail_next_library_init() {
		FAIL_NEXT_LIBRARY_INIT.store(true, Ordering::Relaxed);
	}
}

#[init(library)]
fn count_library_init(_: Byond) -> Result<(), String> {
	*LIBRARY_INITS.lock().unwrap() += 1;
	Ok(())
}

#[init(library)]
fn fail_library_init_on_request(_: Byond) -> Result<(), String> {
	if FAIL_NEXT_LIBRARY_INIT.swap(false, Ordering::Relaxed) {
		return Err("auxtest asked for this library init to fail".to_owned());
	}
	*FAILING_LIBRARY_INITS.lock().unwrap() += 1;
	Ok(())
}

byond_ffi_fn! {
	fn auxtest_library_inits() -> String {
		LIBRARY_INITS.lock().unwrap().to_string()
	}
}

byond_ffi_fn! {
	fn auxtest_failing_library_inits() -> String {
		FAILING_LIBRARY_INITS.lock().unwrap().to_string()
	}
}

byond_ffi_fn! {
	fn auxtest_fail_next_process_init() {
		auxtools::internals::testing::fail_next_process_init();
	}
}

extern "C" {
	fn auxtools_init(argc: std::os::raw::c_int, argv: *const *const std::os::raw::c_char) -> *const std::os::raw::c_char;
}

#[hook("/proc/auxtest_init_off_thread")]
fn init_off_thread(byond: Byond) {
	let returned = std::thread::spawn(|| {
		unsafe { std::ffi::CStr::from_ptr(auxtools_init(0, std::ptr::null())) }
			.to_string_lossy()
			.into_owned()
	})
	.join()
	.map_err(|_| runtime!("auxtest_init_off_thread: the thread panicked"))?;
	byond.value(returned)
}

byond_ffi_fn! {
	fn auxtest_init_from_rust() -> String {
		match unsafe { internals::init_auxtools() } {
			Ok(()) => "SUCCESS".to_owned(),
			Err(e) => format!("FAILED ({})", e)
		}
	}
}

static LIBRARY_SHUTDOWN: Mutex<Option<String>> = Mutex::new(None);

#[shutdown(library)]
fn check_library_shutdown(byond: Byond) {
	let result = match byond.world().get("name") {
		Err(_) => "SUCCESS".to_owned(),
		Ok(_) => "variable read succeeded after auxtools_full_shutdown".to_owned()
	};
	*LIBRARY_SHUTDOWN.lock().unwrap() = Some(result);
}

byond_ffi_fn! {
	fn auxtest_library_shutdown() -> String {
		LIBRARY_SHUTDOWN.lock().unwrap().take().unwrap_or_else(|| "#[shutdown(library)] did not run".to_owned())
	}
}

static WORLD_SHUTDOWNS: Mutex<u32> = Mutex::new(0);

#[shutdown(world)]
fn count_world_shutdown(_: Byond) {
	*WORLD_SHUTDOWNS.lock().unwrap() += 1;
}

byond_ffi_fn! {
	fn auxtest_world_shutdowns() -> String {
		WORLD_SHUTDOWNS.lock().unwrap().to_string()
	}
}

#[init(world)]
fn fail_init_on_request(byond: Byond) -> Result<(), String> {
	if FAIL_NEXT_INIT.swap(false, Ordering::Relaxed) {
		raw_hooks::hook_before_failed_init(byond);
		observers::arm_before_failed_init(byond);
		return Err("auxtest asked for this init to fail".to_owned());
	}
	Ok(())
}

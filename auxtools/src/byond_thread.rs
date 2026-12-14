use std::sync::atomic::{AtomicUsize, Ordering};

static BYOND_THREAD: AtomicUsize = AtomicUsize::new(0);

#[cfg(windows)]
fn current() -> usize {
	#[link(name = "kernel32")]
	unsafe extern "system" {
		safe fn GetCurrentThreadId() -> u32;
	}
	GetCurrentThreadId() as usize
}

#[cfg(unix)]
fn current() -> usize {
	unsafe extern "C" {
		safe fn pthread_self() -> usize;
	}
	pthread_self()
}

pub(crate) fn record() -> Result<(), String> {
	let here = current();
	match BYOND_THREAD.compare_exchange(0, here, Ordering::Relaxed, Ordering::Relaxed) {
		Ok(_) => Ok(()),
		Err(recorded) if recorded == here => Ok(()),
		Err(_) => Err("initialized on a thread other than the one that initialized auxtools before".to_owned())
	}
}

pub(crate) fn recorded() -> bool {
	BYOND_THREAD.load(Ordering::Relaxed) != 0
}

pub(crate) fn on_it() -> bool {
	current() == BYOND_THREAD.load(Ordering::Relaxed)
}

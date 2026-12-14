use std::sync::Mutex;

use auxtools::{
	internals::raw_types::{funcs, values::ValueTag},
	*
};

static VERDICT: Mutex<Option<String>> = Mutex::new(None);

#[hook("/proc/auxtest_erased_check")]
fn erased_check(byond: Byond) {
	let outer = byond
		.proc("/datum/auxtest_erased/proc/outer")
		.ok_or_else(|| runtime!("auxtest_erased_check: /datum/auxtest_erased/proc/outer not defined"))?;
	let mut at = unsafe { *funcs::CURRENT_EXECUTION_CONTEXT };
	let verdict = loop {
		if at.is_null() {
			break "outer's frame is not on the stack".to_owned();
		}
		let instance = unsafe { *(*at).proc_instance() };
		if unsafe { (*instance).proc } == outer.id() {
			let tag = unsafe { (*instance).src.tag };
			if tag != ValueTag::ErasedDatum {
				break format!("outer's src has tag {}, not ErasedDatum", tag);
			}
			break "SUCCESS".to_owned();
		}
		at = unsafe { *(*at).next_context() };
	};
	*VERDICT.lock().unwrap() = Some(verdict);
	byond.value(true)
}

byond_ffi_fn! {
	fn auxtest_erased_verdict() -> String {
		VERDICT.lock().unwrap().take().unwrap_or_else(|| "auxtest_erased_check never ran".to_owned())
	}
}

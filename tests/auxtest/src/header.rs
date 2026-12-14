use std::{ffi::CString, os::raw::c_char};

use auxtools::{
	internals::raw_types::{strings::StringId, values},
	*
};

extern "C" {
	fn auxtest_header_string_id(out: *mut StringId, text: *const c_char) -> u8;
	fn auxtest_header_call(out: *mut values::Value, usr: values::Value, src: values::Value, name: StringId) -> u8;
}

fn call(byond: Byond, datum: &Value, name: &StringRef) -> Option<Value> {
	let mut out = byond.null().raw();
	let called = unsafe { auxtest_header_call(&mut out, byond.null().raw(), datum.raw(), name.id()) };
	(called == 1).then(|| unsafe { Value::from_raw_owned(out) })
}

#[hook("/proc/auxtest_header")]
fn test_header(byond: Byond, datum: Value) {
	let text = "a string a dependent's C++ asks BYOND for first";
	let c_text = CString::new(text).unwrap();
	let mut from_header = StringId::new(0);
	if unsafe { auxtest_header_string_id(&mut from_header, c_text.as_ptr()) } != 1 {
		return Err(runtime!(
			"test_header: get_string_id_byond failed when called through the published headers"
		));
	}
	let from_rust = byond.string_ref_bytes(text.as_bytes())?;
	if from_header != from_rust.id() {
		return Err(runtime!(
			"test_header: the published headers resolved the string to {:?}, auxtools to {:?}",
			from_header,
			from_rust.id()
		));
	}

	let present = byond.string_ref("present")?;
	let absent = byond.string_ref("absent")?;
	let result = call(byond, &datum, &present).ok_or_else(|| runtime!("test_header: calling a proc the datum has failed"))?;
	if result.as_number()? != 7.0 {
		return Err(runtime!("test_header: the datum's present() returned {}, not 7", result));
	}

	if call(byond, &datum, &absent).is_some() {
		return Err(runtime!("test_header: calling a proc the datum lacks reported success"));
	}

	byond.value(true)
}

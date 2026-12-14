use auxtools::*;

#[hook("/proc/auxtest_value_from")]
fn test_value_from(byond: Byond) {
	let value = byond.value(30)?;
	if value.as_number()? != 30.0 {
		return Err(runtime!("value_from: an i32 did not become the number 30"));
	}

	if byond.value(true)?.as_number()? != 1.0 || byond.value(false)?.as_number()? != 0.0 {
		return Err(runtime!("value_from: a bool did not become 1 or 0"));
	}

	if byond.value(())? != byond.null() || byond.value(None::<f32>)? != byond.null() {
		return Err(runtime!("value_from: () or None did not become null"));
	}

	let list = byond.value(vec![5])?.as_list()?;
	if list.len() != 1 {
		return Err(runtime!("value_from: Vec with one entry did not result in a list length of one"));
	}
	let value = list.get(ListIndex::new(1).unwrap())?.as_number()?;
	if value != 5.0 {
		return Err(runtime!(
			"value_from: Instead of containing 5 at index 1, list from vec contained {}",
			value
		));
	};

	if byond.value("meow")?.to_string_lossy()? != "meow" || byond.value(String::from("meow"))?.to_string_lossy()? != "meow" {
		return Err(runtime!("value_from: a &str or String did not become the string meow"));
	}

	byond.value(true)
}

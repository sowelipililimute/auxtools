use auxtools::{
	internals::raw_types::{funcs, lists},
	*
};

fn at(index: u32) -> ListIndex {
	ListIndex::new(index).unwrap()
}

#[hook("/proc/auxtest_lists")]
fn test_lists(byond: Byond) {
	if ListIndex::new(0).is_some() {
		return Err(runtime!("test_lists: ListIndex::new(0) gave a position"));
	}

	let list_a = byond.new_list()?;

	if !list_a.is_empty() {
		return Err(runtime!("test_lists: list_a's len != 0"));
	}

	list_a.append(101)?;
	list_a.append(102)?;
	list_a.append(103)?;

	if list_a.len() != 3 {
		return Err(runtime!("test_lists: list_a's len != 3"));
	}

	list_a.set_key("key", "value")?;

	if list_a.get_key("key")?.to_string_lossy()? != "value" {
		return Err(runtime!("test_lists: list_a[\"key\"] != \"value\""));
	}

	if list_a.len() != 4 {
		return Err(runtime!("test_lists: list_a's len != 4"));
	}

	if list_a.get_key(2).is_ok() {
		return Err(runtime!("test_lists: get_key read a position of a list"));
	}

	if list_a.set_key(2, "two").is_ok() || list_a.len() != 4 {
		return Err(runtime!("test_lists: set_key wrote a numeric key on a plain list"));
	}

	list_a.remove(102)?;

	if list_a.get(at(2))?.as_number()? != 103.0 {
		return Err(runtime!("test_lists: list_a[2] != 103"));
	}

	if list_a.get(at(list_a.len() + 1)).is_ok() {
		return Err(runtime!("test_lists: reading past the end of a list succeeded"));
	}

	let entries: Vec<Value> = list_a.iter().collect();
	if entries.len() != 3 || entries[0].as_number()? != 101.0 || entries[2].to_string_lossy()? != "key" {
		return Err(runtime!("test_lists: iter gave {:?}", entries));
	}

	let list_b = byond.new_list_with_len(6)?;

	if list_b.len() != 6 {
		return Err(runtime!("test_lists: list_b's len != 6"));
	}

	for n in 1..=6 {
		if list_b.get(at(n))? != byond.null() {
			return Err(runtime!("test_lists: list_b[{}] != null", n));
		}
	}

	let samples = byond.proc("/proc/auxtest_islist_samples").unwrap().call(())?.as_list()?;
	let dm_islist = byond.proc("/proc/auxtest_islist").unwrap();
	let dm_length = byond.proc("/proc/auxtest_length").unwrap();
	if samples.iter().count() != samples.len() as usize {
		return Err(runtime!("test_lists: iter() yielded fewer items than the sample list"));
	}
	for (n, sample) in samples.iter().enumerate() {
		let expected = dm_islist.call((&sample,))?.as_number()? != 0.0;
		if List::is_list(&sample) != expected {
			return Err(runtime!("test_lists: is_list disagrees with islist() on sample {}", n + 1));
		}
		if expected && sample.as_list()?.len() as f32 != dm_length.call((&sample,))?.as_number()? {
			return Err(runtime!("test_lists: len disagrees with length() on sample {}", n + 1));
		}
	}

	let Some(alist_sample) = byond.proc("/proc/auxtest_alist_sample") else {
		return byond.value(true);
	};
	let sample = alist_sample.call(())?;
	let alist = sample.as_list()?;
	if !alist.is_alist() || list_a.is_alist() {
		return Err(runtime!("test_lists: is_alist is wrong"));
	}
	if alist.get_key("a")?.as_number()? != 1.0 {
		return Err(runtime!("test_lists: alist[\"a\"] != 1"));
	}
	if alist.get_key(7)?.to_string_lossy()? != "seven" {
		return Err(runtime!("test_lists: alist[7] != \"seven\""));
	}
	if alist.get(at(1)).is_ok() {
		return Err(runtime!("test_lists: get read a position of an alist"));
	}

	let keys = byond.proc("/proc/auxtest_alist_keys").unwrap().call((&sample,))?.as_list()?;
	let pairs = alist.alist_pairs()?;
	if pairs.len() != 3 || pairs.len() != keys.len() as usize {
		return Err(runtime!("test_lists: alist_pairs found {} pairs, not 3", pairs.len()));
	}
	for (n, (key, value)) in pairs.iter().enumerate() {
		if *key != keys.get(at(n as u32 + 1))? {
			return Err(runtime!("test_lists: alist_pairs key {} is out of DM's order", n + 1));
		}
		if *value != alist.get_key(key)? {
			return Err(runtime!("test_lists: alist_pairs value {} != alist[key]", n + 1));
		}
	}
	if !alist.iter().eq(keys.iter()) {
		return Err(runtime!("test_lists: iter on an alist did not give its keys in DM's order"));
	}

	alist.set_key(8, "eight")?;
	if alist.get_key(8)?.to_string_lossy()? != "eight" || alist.len() != 4 {
		return Err(runtime!("test_lists: set_key on an alist didn't stick"));
	}

	if list_a.alist_pairs().is_ok() {
		return Err(runtime!("test_lists: alist_pairs accepted a plain list"));
	}

	find_keys(byond)?;

	byond.value(true)
}

fn find_keys(byond: Byond) -> DMResult<()> {
	let tree = byond.proc("/proc/auxtest_alist_tree").unwrap().call(())?;
	let alist = tree.as_list()?;
	let root = unsafe {
		let record = *(*funcs::ALIST_TABLE).add(tree.raw().data.id as usize);
		(*record).root
	};

	let keys: Vec<Value> = alist.iter().collect();
	if keys.len() != 14 {
		return Err(runtime!("test_lists: auxtest_alist_tree gave {} keys, not 14", keys.len()));
	}
	for key in keys {
		let node = unsafe { lists::find_key(root, key.raw()) };
		if node.is_null() {
			return Err(runtime!("test_lists: find_key missed {:?}", key));
		}
		let value = unsafe { Value::from_raw_borrowed((*node).value) };
		if value != alist.get_key(&key)? {
			return Err(runtime!("test_lists: find_key found {:?} under {:?}, not alist[key]", value, key));
		}
	}

	for absent in [byond.value(7)?, byond.value(-1)?, byond.value("zz")?] {
		if !unsafe { lists::find_key(root, absent.raw()) }.is_null() {
			return Err(runtime!("test_lists: find_key found {:?}, which is not a key", absent));
		}
	}
	Ok(())
}

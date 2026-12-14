use auxtools::*;

#[hook("/proc/auxtest_turfs")]
fn test_turfs(byond: Byond, first: Value, last: Value) {
	let world = byond.world();
	let max_x = world.get_number(byond_string!("maxx"))? as u32;
	let max_y = world.get_number(byond_string!("maxy"))? as u32;
	let max_z = world.get_number(byond_string!("maxz"))? as u32;
	let count = max_x * max_y * max_z;

	let checks = [
		("turf(1, 1, 1)", byond.turf(1, 1, 1)?, &first),
		("turf_by_id(0)", byond.turf_by_id(0)?, &first),
		("turf(maxx, maxy, maxz)", byond.turf(max_x, max_y, max_z)?, &last),
		("turf_by_id(the last id)", byond.turf_by_id(count - 1)?, &last)
	];
	for (name, got, expected) in checks {
		if got != *expected {
			return Err(runtime!("test_turfs: {} gave {}, expected {}", name, got, expected));
		}
	}

	if let Ok(past_end) = byond.turf_by_id(count) {
		return Err(runtime!("test_turfs: turf_by_id({}), one past the last turf, gave {}", count, past_end));
	}
	if let Ok(past_end) = byond.turf(max_x + 1, max_y, max_z) {
		return Err(runtime!("test_turfs: turf(maxx + 1, maxy, maxz) gave {}", past_end));
	}
	if let Ok(before_start) = byond.turf(0, 1, 1) {
		return Err(runtime!("test_turfs: turf(0, 1, 1) gave {}", before_start));
	}

	byond.value(true)
}

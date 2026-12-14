use auxtools::*;

#[hook("/proc/auxtest_typed_add")]
fn typed_add(x: f32, y: i32, label: Option<String>) -> DMResult<String> {
	Ok(format!("{} {}", x + y as f32, label.unwrap_or_default()))
}

#[hook("/proc/auxtest_typed_flags")]
fn typed_flags(a: bool, b: bool, c: bool, d: bool, count: Option<u32>) -> DMResult<Vec<bool>> {
	Ok(vec![a, b, c, d, count.is_none()])
}

#[hook("/datum/auxtest_typed/proc/describe")]
fn typed_describe(#[src] me: &Value, first: Option<&Value>, #[usr] user: Option<Value>, byond: Byond, #[args] all: &[Value]) -> DMResult<List> {
	let described = byond.new_list()?;
	described.append(me.is_exact_type("/datum/auxtest_typed"))?;
	described.append(user.is_none())?;
	described.append(all.len() as u32)?;
	described.append(first.cloned())?;
	Ok(described)
}

#[hook("/proc/auxtest_typed_nothing")]
fn typed_nothing(_: Value) -> DMResult<()> {
	Ok(())
}

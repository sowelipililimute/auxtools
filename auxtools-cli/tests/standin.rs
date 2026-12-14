mod standin {
	pub mod commands;
	pub mod ending;
	pub mod flags;
	pub mod hold;
	pub mod partial;
	pub mod repl;
	pub mod world;

	pub const SHORTLY: std::time::Duration = std::time::Duration::from_millis(300);
}

#[test]
fn world_process_entry() {
	assert_eq!(
		test_support::standin::PROCESS_TEST,
		"world_process_entry",
		"stand-in child processes re-invoke this test entry point by name"
	);
	test_support::standin::world_process();
}

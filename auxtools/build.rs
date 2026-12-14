fn main() {
	println!("cargo:rerun-if-env-changed=DOCS_RS");
	if std::env::var_os("CARGO_FEATURE_INTERNALS").is_some() {
		let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
		println!("cargo:include={manifest_dir}/src");
	}
	if std::env::var_os("DOCS_RS").is_some() {
		return;
	}
	println!("cargo:rerun-if-changed=src/hooks.cpp");
	println!("cargo:rerun-if-changed=src/hooks.h");
	println!("cargo:rerun-if-changed=src/raw_types/funcs.cpp");
	println!("cargo:rerun-if-changed=src/raw_types/funcs.h");
	println!("cargo:rerun-if-changed=src/instruction_hook");

	cc::Build::new()
		.include("src/")
		.file("src/hooks.cpp")
		.file("src/raw_types/funcs.cpp")
		.cpp(true)
		.compile("auxtools-cpp");

	let target_family = std::env::var("CARGO_CFG_TARGET_FAMILY").expect("CARGO_CFG_TARGET_FAMILY not set");
	let target_env = std::env::var("CARGO_CFG_TARGET_ENV").expect("CARGO_CFG_TARGET_ENV not set");
	let mut build = cc::Build::new();
	build.cpp(true).file("src/instruction_hook/execute_instruction_data.cpp");
	match target_family.as_str() {
		"unix" => {
			build.file("src/instruction_hook/execute_instruction_hook.unix.S");
		}
		"windows" => match target_env.as_str() {
			"gnu" => {
				build.file("src/instruction_hook/execute_instruction_hook.windows.S");
			}
			"msvc" => {
				build.file("src/instruction_hook/execute_instruction_hook.windows.asm");
			}
			other => panic!("don't know how to build the instruction hook for family=\"windows\", env={:?}", other)
		},
		other => panic!("don't know how to build the instruction hook for family={:?}", other)
	}
	build.compile("instruction-hook-asm");
}

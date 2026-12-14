fn main() {
	let include = std::env::var("DEP_AUXTOOLS_INCLUDE").expect("DEP_AUXTOOLS_INCLUDE not set");
	println!("cargo:rerun-if-changed=src/header.cpp");

	cc::Build::new()
		.include(include)
		.file("src/header.cpp")
		.cpp(true)
		.compile("auxtest-header");
}

use std::{env, path::PathBuf};

fn main() {
	let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
	let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
	if target_arch != "wasm32" || target_os != "unknown" {
		panic!("fabric-guest builds for wasm32-unknown-unknown only");
	}

	let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
	let vendor = manifest.join("vendor");
	let quickjs = vendor.join("quickjs");
	let shim = vendor.join("wasm-shim");
	let wasi_include = vendor.join("wasi-libc/include");

	println!("cargo:rerun-if-changed={}", quickjs.display());
	println!("cargo:rerun-if-changed={}", shim.display());
	println!("cargo:rerun-if-changed={}", wasi_include.display());
	println!("cargo:rerun-if-changed={}", manifest.join("src/fmt.c").display());
	println!("cargo:rerun-if-changed={}", manifest.join("src/value.c").display());

	let mut builder = cc::Build::new();
	builder
		.compiler("clang")
		.std("c11")
		.opt_level(2)
		.extra_warnings(false)
		.include(&quickjs)
		.flag("-isystem")
		.flag(wasi_include.to_str().unwrap())
		.flag("-isystem")
		.flag(shim.join("include").to_str().unwrap())
		.define("_GNU_SOURCE", None)
		.define("EMSCRIPTEN", "1")
		.define("FE_DOWNWARD", "0")
		.define("FE_UPWARD", "0")
		.file(quickjs.join("libregexp.c"))
		.file(quickjs.join("libunicode.c"))
		.file(quickjs.join("quickjs.c"))
		.file(quickjs.join("dtoa.c"))
		.file(shim.join("shim.c"))
		.file(manifest.join("src/value.c"))
		.file(manifest.join("src/fmt.c"));
	builder.compile("quickjs");

	// The host supplies linear memory and sets its maximum to this execution's
	// limit. A defined memory cannot be capped per call. wasi-libc is not linked.
	println!("cargo:rustc-link-arg=--import-memory");
}

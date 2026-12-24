//! Frames are up to half as large again on wasm64, whose pointers are 8 bytes, and the engine stops at the
//! same depth on every target (`stack` in the engine), so the stack there is 2 MiB instead of 1.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm64") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=2097152");
    }
}

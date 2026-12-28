//! The host gives the module its memory, so the module imports it.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg-cdylib=--import-memory");
}

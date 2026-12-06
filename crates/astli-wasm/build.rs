//! Gives the WebAssembly module the stack a native main thread has.
//!
//! The parser and the formatter recurse as deep as the input nests, and
//! wasm's default stack of 1 MiB overflows on input the command reads.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=8388608");
    }
}

//! Random input for the parser, the formatter, `check` and `lint`, and what
//! each is held to whatever it is given.
//!
//! [`generate`] makes the inputs, [`check()`] says what is wrong with how one
//! is taken, and [`shrink`] makes a failing one smaller. The crate's tests run
//! the same few inputs each time; its command runs new ones for as long as it
//! is told to, which a nightly workflow does.
//!
//! A failure found and not fixed yet is a file in `known/`. A run counts it
//! rather than report it, and a test fails once it is fixed, for the file to
//! become a case of the crate at fault.
//!
//! # Why not `cargo-fuzz`
//!
//! What finds bugs here is real code with a few tokens or comments changed.
//! Coverage guides a fuzzer well through a format of bytes, but most of what
//! it makes of SystemVerilog stops at the lexer.

pub mod generate;

mod check;
mod shrink;

pub use check::{Failure, check, check_parser};
pub use shrink::shrink;

use std::path::Path;

/// The files in `known/`, by name, each with what is wrong with how it is
/// taken: [`Failure::what`], or `None` once it is fixed.
pub fn known() -> Vec<(String, Option<String>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("known");
    (astli_testing::corpus::listed(&dir, &["sv"]).iter())
        .map(|path| {
            let name = path.file_name().expect("a file has a name");
            let text = std::fs::read_to_string(path).expect("a known failure is UTF-8");
            let what = check(&text).err().map(|failure| failure.what);
            (name.to_string_lossy().into_owned(), what)
        })
        .collect()
}

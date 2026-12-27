//! The benchmark designs of `rtl-bench`: each variant checked from its top,
//! over the filelist it comes with, and what that prints compared with
//! `scripts/rtl-bench/check.txt`. The `ir.txt` beside it counts what
//! `elab --ir` leaves opaque of each variant, which is only to fall.
//!
//! `rtl-bench/` is gitignored and fetched by `scripts/fetch-corpus.sh`;
//! without it the tests say so and pass. A changed file is accepted by
//! running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run --release -p astli-cli corpus_benchmarks
//! ```
//!
//! and the diff is the review. `rtl-bench` elaborates every variant with
//! `slang` in its CI, and every error `check.txt` holds is one `slang`
//! reports too, without the flags the manifest lists.

use std::path::Path;
use std::process::{Command, Output};

use astli_testing::benchmarks::{Variant, variants};
use expect_test::expect_file;

/// The line a snapshot names a run of `command` on `variant` by, and what it
/// gives.
fn run(variant: &Variant, root: &Path, command: &[&str]) -> (String, Output) {
    // Run from the design's directory, so that what it prints is short.
    let design = Path::new("designs").join(&variant.design);
    let filelist = (variant.filelist.strip_prefix(&design)).expect("a filelist is in its design");
    let mut args = vec![
        "--top",
        &variant.top,
        "-F",
        filelist.to_str().expect("UTF-8"),
    ];
    if variant.single_unit {
        args.push("--single-unit");
    }
    let line = format!(
        "$ cd {} && astli {} {}\n",
        design.display(),
        command.join(" "),
        args.join(" ")
    );
    let output = Command::new(env!("CARGO_BIN_EXE_astli"))
        .current_dir(root.join(design))
        .args(["--diag", "short"])
        .args(command)
        .args(args)
        .args((variant.parameters.iter()).map(|(name, value)| format!("-G{name}={value}")))
        .output()
        .expect("the driver runs");
    (line, output)
}

fn checked(variant: &Variant, root: &Path) -> String {
    let (mut printed, output) = run(variant, root, &["check"]);
    let prefix = format!("{}/", root.display());
    for stream in [&output.stdout, &output.stderr] {
        printed += &String::from_utf8_lossy(stream).replace(&prefix, "");
    }
    printed
}

/// How many modules it builds, how many nodes of theirs and connections
/// of their instances are opaque, and how many may use what is not known.
fn opaque(variant: &Variant, root: &Path) -> String {
    let (line, output) = run(variant, root, &["elab", "--ir"]);
    let text = String::from_utf8_lossy(&output.stdout);
    let [
        mut modules,
        mut processes,
        mut assignments,
        mut connections,
        mut others,
        mut beyond,
    ] = [0; 6];
    for line in text.lines() {
        if let Some(what) = line.strip_prefix("  opaque") {
            match what.trim_start_matches(": ") {
                what if what.starts_with("always") => processes += 1,
                what if what.starts_with("assign ") => assignments += 1,
                _ => others += 1,
            }
        } else if line.starts_with("module ") || line.starts_with("extern module ") {
            modules += 1;
        } else if line.starts_with("    ") && line.ends_with(", opaque") {
            connections += 1;
        } else if line.trim_start() == "reaches beyond the module" {
            beyond += 1;
        }
    }
    format!(
        "{line}{modules} modules; opaque: {processes} processes, {assignments} assignments, \
         {connections} connections, {others} others; {beyond} reach beyond their module\n"
    )
}

/// Holds what `print` makes of each variant to `scripts/rtl-bench/<expected>`.
fn hold(expected: &str, print: fn(&Variant, &Path) -> String) {
    if let Some((root, variants)) = variants() {
        let printed: String = variants.iter().map(|it| print(it, &root)).collect();
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/rtl-bench");
        expect_file![scripts.join(expected)].assert_eq(&printed);
    }
}

#[test]
fn corpus_benchmarks_check_as_expected() {
    hold("check.txt", checked);
}

#[test]
fn corpus_benchmarks_leave_as_much_opaque_as_expected() {
    hold("ir.txt", opaque);
}

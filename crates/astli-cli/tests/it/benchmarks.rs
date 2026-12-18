//! The benchmark designs: each variant checked from its top, over the
//! filelist it comes with, and what that prints compared with a
//! `check.txt` in `scripts/`. PULP's EDA benchmarks are held to
//! `scripts/eda-benchmarks/check.txt`, and craft-eda's `rtl-bench` to
//! `scripts/rtl-bench/check.txt`.
//!
//! `eda-benchmarks/` and `rtl-bench/` are gitignored and fetched by
//! `scripts/fetch-corpus.sh`; without one its test says so and passes. A
//! changed `check.txt` is accepted by running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run --release -p astli-cli corpus_benchmarks
//! ```
//!
//! and the diff is the review. Every error the EDA benchmarks' file holds is
//! one `slang` reports too, without the flags the benchmarks' own flow
//! passes it. `rtl-bench` elaborates every variant with `slang` in its CI,
//! so every error its file holds is a gap in astli.

use std::path::Path;
use std::process::Command;

use expect_test::expect_file;

#[test]
fn corpus_benchmarks_check_as_expected() {
    // Canonical, as the paths `astli` prints are.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    let benchmarks = workspace.join("eda-benchmarks");
    let Ok(targets) = std::fs::read_to_string(benchmarks.join("targets.mk")) else {
        eprintln!("skipping: run scripts/fetch-corpus.sh to populate eda-benchmarks/");
        return;
    };

    let root = format!("{}/", benchmarks.display());
    let mut printed = String::new();
    // `<design>.<variant>.TOP := <top>`, one line each.
    for (target, top) in targets.lines().filter_map(|line| {
        let (target, top) = line.split_once(".TOP :=")?;
        Some((target.trim(), top.trim()))
    }) {
        let (design, variant) = target.split_once('.').expect("<design>.<variant>");
        let filelist = benchmarks.join(design).join("variants").join(variant);
        let output = Command::new(env!("CARGO_BIN_EXE_astli"))
            .args(["--diag", "short", "check", "--top", top, "-F"])
            .arg(filelist.join("filelist.f"))
            .output()
            .expect("the driver runs");
        printed +=
            &format!("$ astli check --top {top} -F {design}/variants/{variant}/filelist.f\n");
        for stream in [&output.stdout, &output.stderr] {
            for line in String::from_utf8_lossy(stream).lines() {
                printed += &line.replace(&root, "");
                printed.push('\n');
            }
        }
    }
    assert!(!printed.is_empty(), "no `.TOP :=` in targets.mk");
    expect_file![workspace.join("scripts/eda-benchmarks/check.txt")].assert_eq(&printed);
}

#[test]
fn corpus_benchmarks_rtl_bench_check_as_expected() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    let package = workspace.join("rtl-bench");
    let Ok(manifest) = std::fs::read_to_string(package.join("MANIFEST.toml")) else {
        eprintln!("skipping: run scripts/fetch-corpus.sh to populate rtl-bench/");
        return;
    };
    let manifest: toml::Table = manifest.parse().expect("MANIFEST.toml parses");
    let string = |value: &toml::Value| value.as_str().expect("a string").to_owned();

    let mut printed = String::new();
    // Paths are the package root's; each variant is checked from its
    // design's directory, which its filelist's paths are relative to.
    for variant in manifest["variant"].as_array().expect("[[variant]]") {
        let language = string(&variant["language"]);
        if !(language.starts_with("sv-") || language.starts_with("verilog-")) {
            continue;
        }
        let design = format!("designs/{}", string(&variant["design"]));
        let in_design = |path: String| {
            path.strip_prefix(&format!("{design}/"))
                .expect("a path inside the design")
                .to_owned()
        };
        let top = string(&variant["top"]);
        let filelist = in_design(string(&variant["synthesis_files"]));
        let mut command = Command::new(env!("CARGO_BIN_EXE_astli"));
        command
            .current_dir(package.join(&design))
            .args(["--diag", "short", "check", "--top", &top, "-f", &filelist]);
        for dir in variant["include_dirs"].as_array().expect("include_dirs") {
            command.arg("-I").arg(in_design(string(dir)));
        }
        for (name, value) in variant
            .get("defines")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
        {
            command.arg("-D").arg(format!("{name}={}", string(value)));
        }
        let output = command.output().expect("the driver runs");
        printed += &format!("$ cd {design} && astli check --top {top} -f {filelist}\n");
        for stream in [&output.stdout, &output.stderr] {
            printed += &String::from_utf8_lossy(stream);
        }
    }
    assert!(
        !printed.is_empty(),
        "no SystemVerilog variant in MANIFEST.toml"
    );
    expect_file![workspace.join("scripts/rtl-bench/check.txt")].assert_eq(&printed);
}

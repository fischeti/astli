//! The benchmark designs: each variant checked from its top, over the
//! filelist it comes with, and what that prints compared with a
//! `check.txt` in `scripts/`. PULP's EDA benchmarks are held to
//! `scripts/eda-benchmarks/check.txt`, and craft-eda's `rtl-bench` to
//! `scripts/rtl-bench/check.txt`. An `ir.txt` beside each counts what
//! `elab --ir` leaves opaque of each variant, which is only to fall.
//!
//! `eda-benchmarks/` and `rtl-bench/` are gitignored and fetched by
//! `scripts/fetch-corpus.sh`; without one its test says so and passes. A
//! changed file is accepted by running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run --release -p astli-cli corpus_benchmarks
//! ```
//!
//! and the diff is the review. Every error the EDA benchmarks' file holds is
//! one `slang` reports too, without the flags the benchmarks' own flow
//! passes it. `rtl-bench` elaborates every variant with `slang` in its CI,
//! and the errors its file holds are likewise ones `slang` reports without
//! the flags the manifest lists.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use expect_test::expect_file;

/// A variant of a benchmark design.
struct Variant {
    /// Where its filelist's paths are relative to, from the repository's
    /// root, where that is not the root.
    directory: Option<String>,
    /// The flags naming its files and top, and those a line in a snapshot
    /// leaves out.
    shown: Vec<String>,
    unshown: Vec<String>,
}

impl Variant {
    /// The line a snapshot names a run of `command` by, and what it gives.
    fn run(&self, root: &Path, command: &[&str]) -> (String, Output) {
        let mut line = format!("$ astli {} {}\n", command.join(" "), self.shown.join(" "));
        let mut root = root.to_path_buf();
        if let Some(directory) = &self.directory {
            line = format!("$ cd {directory} && {}", &line[2..]);
            root.push(directory);
        }
        let output = Command::new(env!("CARGO_BIN_EXE_astli"))
            .current_dir(root)
            .args(["--diag", "short"])
            .args(command)
            .args(&self.shown)
            .args(&self.unshown)
            .output()
            .expect("the driver runs");
        (line, output)
    }

    fn checked(&self, root: &Path) -> String {
        let (mut printed, output) = self.run(root, &["check"]);
        let prefix = format!("{}/", root.display());
        for stream in [&output.stdout, &output.stderr] {
            printed += &String::from_utf8_lossy(stream).replace(&prefix, "");
        }
        printed
    }

    /// How many modules it builds, how many nodes of theirs and connections
    /// of their instances are opaque, and how many may use what is not known.
    fn opaque(&self, root: &Path) -> String {
        let (line, output) = self.run(root, &["elab", "--ir"]);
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
}

/// A benchmark repository in the workspace's `name`, its path canonical as
/// those `astli` prints are; `None`, saying so, where it was not fetched.
fn fetched(name: &str, manifest: &str) -> Option<(PathBuf, String)> {
    let root = workspace().join(name);
    let root = root.canonicalize().unwrap_or(root);
    let Ok(manifest) = std::fs::read_to_string(root.join(manifest)) else {
        eprintln!("skipping: run scripts/fetch-corpus.sh to populate {name}/");
        return None;
    };
    Some((root, manifest))
}

fn workspace() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    workspace.canonicalize().unwrap_or(workspace)
}

/// The EDA benchmarks and their variants.
fn eda() -> Option<(PathBuf, Vec<Variant>)> {
    let (root, targets) = fetched("eda-benchmarks", "targets.mk")?;
    // `<design>.<variant>.TOP := <top>`, one line each.
    let variants: Vec<_> = (targets.lines())
        .filter_map(|line| {
            let (target, top) = line.split_once(".TOP :=")?;
            let (design, variant) = target.trim().split_once('.').expect("<design>.<variant>");
            let filelist = format!("{design}/variants/{variant}/filelist.f");
            Some(Variant {
                directory: None,
                shown: ["--top", top.trim(), "-F", &filelist]
                    .map(str::to_owned)
                    .to_vec(),
                unshown: Vec::new(),
            })
        })
        .collect();
    assert!(!variants.is_empty(), "no `.TOP :=` in targets.mk");
    Some((root, variants))
}

/// `rtl-bench` and its variants in SystemVerilog or Verilog, each run from
/// its design's directory, which its filelist's paths are relative to, and
/// as one compilation unit where its manifest says so.
fn rtl_bench() -> Option<(PathBuf, Vec<Variant>)> {
    let (root, manifest) = fetched("rtl-bench", "MANIFEST.toml")?;
    let manifest: toml::Table = manifest.parse().expect("MANIFEST.toml parses");
    let string = |value: &toml::Value| value.as_str().expect("a string").to_owned();
    let mut variants = Vec::new();
    for variant in manifest["variant"].as_array().expect("[[variant]]") {
        let language = string(&variant["language"]);
        if !(language.starts_with("sv-") || language.starts_with("verilog-")) {
            continue;
        }
        let design = format!("designs/{}", string(&variant["design"]));
        // Paths are the package root's.
        let in_design = |path: String| {
            path.strip_prefix(&format!("{design}/"))
                .expect("a path inside the design")
                .to_owned()
        };
        let filelist = in_design(string(&variant["synthesis_files"]));
        let mut unshown = Vec::new();
        for dir in variant["include_dirs"].as_array().expect("include_dirs") {
            unshown.extend(["-I".to_owned(), in_design(string(dir))]);
        }
        for (name, value) in (variant.get("defines"))
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
        {
            unshown.extend(["-D".to_owned(), format!("{name}={}", string(value))]);
        }
        for (name, value) in (variant.get("parameters"))
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
        {
            unshown.extend(["-G".to_owned(), format!("{name}={}", string(value))]);
        }
        let mut shown = vec![
            "--top".into(),
            string(&variant["top"]),
            "-f".into(),
            filelist,
        ];
        if variant["single_unit"].as_bool().expect("a boolean") {
            shown.push("--single-unit".into());
        }
        variants.push(Variant {
            shown,
            unshown,
            directory: Some(design),
        });
    }
    assert!(
        !variants.is_empty(),
        "no SystemVerilog variant in MANIFEST.toml"
    );
    Some((root, variants))
}

/// Holds what `print` makes of each variant to `scripts/<expected>`.
fn hold(
    benchmarks: Option<(PathBuf, Vec<Variant>)>,
    expected: &str,
    print: fn(&Variant, &Path) -> String,
) {
    if let Some((root, variants)) = benchmarks {
        let printed: String = variants.iter().map(|it| print(it, &root)).collect();
        expect_file![workspace().join("scripts").join(expected)].assert_eq(&printed);
    }
}

#[test]
fn corpus_benchmarks_check_as_expected() {
    hold(eda(), "eda-benchmarks/check.txt", Variant::checked);
}

#[test]
fn corpus_benchmarks_rtl_bench_check_as_expected() {
    hold(rtl_bench(), "rtl-bench/check.txt", Variant::checked);
}

#[test]
fn corpus_benchmarks_leave_as_much_opaque_as_expected() {
    hold(eda(), "eda-benchmarks/ir.txt", Variant::opaque);
}

#[test]
fn corpus_benchmarks_rtl_bench_leave_as_much_opaque_as_expected() {
    hold(rtl_bench(), "rtl-bench/ir.txt", Variant::opaque);
}

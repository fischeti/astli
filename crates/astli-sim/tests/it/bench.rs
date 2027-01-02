//! Testbenches: what each prints is the `.out` beside it, and what Verilator
//! prints of it too.

use std::path::{Path, PathBuf};
use std::process::Command;

use astli_sim::{End, LeftOut, Testbench};
use astli_testing::{Fixture, snapshots};

use crate::Case;

/// Those that Verilator does not run as the standard says, and why.
const ALONE: [(&str, &str); 5] = [
    ("checks.sv", "its first error ends it"),
    ("lifetimes.sv", "all rounds of a loop share their variables"),
    ("random.sv", "it needs a solver"),
    ("refused.sv", "it is refused here"),
    ("unknown.sv", "it has no `x`"),
];

/// Those with a `<=` in an `initial`, which Verilator before 5.054 may run as a
/// `=`, and says so in a warning.
const NEWER: [&str; 6] = [
    "hardware.sv",
    "interfaces.sv",
    "names.sv",
    "printing.sv",
    "processes.sv",
    "subroutines.sv",
];

fn cases() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bench")
}

/// What the testbench `text` prints, and how it ends.
fn run(name: &str, text: &str) -> String {
    let case = Case::of_text(text);
    let modules = case.modules();
    let lowered = modules.each(|it| it);
    let top = lowered[0].id;
    let line = |at: usize| text[..at].lines().count().max(1);
    let bench = match Testbench::new(&case.elaboration, &modules, &lowered, top, 1) {
        Ok(bench) => bench,
        Err(refused) => {
            let lines = refused.iter().map(|it| {
                let at = it.source.expect("it is written").span.start as usize;
                format!("line {}: {it}\n", line(at))
            });
            return lines.collect();
        }
    };
    let LeftOut { assertions, bound } = bench.left_out();
    let mut out = Vec::new();
    // No case takes longer but by a fault.
    let verdict = bench.run(Some(1e-5), &mut out).expect("it is memory");
    let mut out = String::from_utf8(out).expect("text");
    if assertions + bound > 0 {
        out += &format!("left out: {assertions} assertions, {bound} bound\n");
    }
    let end = match &verdict.end {
        End::Failed { why, span, .. } => format!("line {}: {why}", line(span.start as usize)),
        end => format!("{end:?}"),
    };
    assert_ne!(verdict.end, End::Late, "{name}");
    out + &format!("{end}, {} errors\n", verdict.errors)
}

#[test]
fn testbenches_print() {
    snapshots::check(&cases(), "out", |name, text| run(name, &text));
}

#[test]
fn verilator_testbenches_agree() {
    let found = snapshots::cases(&cases(), &["out"]);
    for (name, _) in ALONE {
        assert!(found.cases.iter().any(|it| it.name == name), "{name}");
    }
    let version = Command::new("verilator").arg("--version").output();
    let version = version.expect("Verilator is on the PATH").stdout;
    let version = String::from_utf8(version).expect("text");
    let minor = (version.split_whitespace().nth(1))
        .and_then(|it| it.strip_prefix("5."))
        .and_then(|it| it.parse::<u32>().ok());
    let is_newer = minor.is_none_or(|minor| minor >= 54);
    found.run("not a case or one's snapshot", |case| {
        if !is_newer && NEWER.contains(&&*case.name) {
            println!("{}: not compared with {version}", case.name);
            return;
        }
        if ALONE.iter().any(|(name, _)| *name == case.name) {
            return;
        }
        let dir = Fixture::new(&format!("sim-bench-{}", case.name));
        let output = Command::new("verilator")
            .current_dir(dir.path())
            .args(["--binary", "--timing", "--assert", "--build-jobs", "2"])
            .args(["-Wno-fatal", "-CFLAGS", "-O0", "--top-module", "top"])
            .args(["-o", "bench"])
            .arg(&case.path)
            .output()
            .expect("Verilator is on the PATH");
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let output = Command::new(dir.path().join("obj_dir/bench"))
            .output()
            .expect("the model runs");
        let theirs = String::from_utf8(output.stdout).expect("text");
        // What Verilator says of itself.
        let theirs: Vec<&str> = theirs.lines().filter(|it| !it.starts_with("- ")).collect();
        let ours = run(&case.name, &case.text());
        let mut ours: Vec<&str> = ours.lines().collect();
        ours.pop();
        assert_eq!(ours, theirs, "{}", case.name);
    });
}

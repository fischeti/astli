//! Testbenches: what each prints is the `.out` beside it, and what Verilator
//! prints of it too.

use std::path::{Path, PathBuf};
use std::process::Command;

use astli_sim::{Change, End, Fault, LeftOut, Testbench, Verdict};
use astli_testing::{Fixture, snapshots};

use crate::Case;

/// Those that Verilator does not run as the standard says, and why.
const ALONE: [(&str, &str); 9] = [
    ("checks.sv", "its first error ends it"),
    ("cyclic.sv", "it is refused here"),
    ("lifetimes.sv", "all rounds of a loop share their variables"),
    ("null.sv", "it says so in its own words"),
    ("objects.sv", "it needs a solver"),
    ("random.sv", "it needs a solver"),
    ("refused.sv", "it is refused here"),
    ("unknown.sv", "it has no `x`"),
    ("untyped.sv", "it wants a type"),
];

/// Those that Verilator before 5.054 does not run as the standard says. Most
/// have a `<=` in an `initial`, which it may run as a `=`, and says so in a
/// warning; an image read from the last address down and much of a class are
/// errors to it.
const NEWER: [&str; 11] = [
    "associative.sv",
    "classes.sv",
    "descending.sv",
    "hardware.sv",
    "interfaces.sv",
    "mailboxes.sv",
    "names.sv",
    "printing.sv",
    "processes.sv",
    "subroutines.sv",
    "virtuals.sv",
];

fn cases() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bench")
}

/// What each case is given, which only `files.sv` asks for.
const PLUSARGS: [&str; 4] = [
    "+number=-42",
    "+hex=dead_beef_cafe",
    "+ratio=2.5",
    "+name=some text",
];

/// What the testbench `text` prints, and how it ends.
fn run(name: &str, text: &str) -> String {
    let case = Case::of_texts(&[text, astli_sim::STD]);
    let modules = case.modules();
    let lowered = modules.each(|it| it);
    let top = lowered[0].id;
    let line = |at: usize| text[..at].lines().count().max(1);
    let mut bench = match Testbench::new(&case.elaboration, &modules, &lowered, top, 1) {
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
    bench.plusargs(PLUSARGS.map(|it| it[1..].to_string()).to_vec());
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

/// What becomes of each fault in the design of the testbench `text`.
fn faults(text: &str) -> String {
    let case = Case::of_texts(&[text, astli_sim::STD]);
    let modules = case.modules();
    let lowered = modules.each(|it| it);
    let top = lowered[0].id;
    let run = |fault: Option<&Fault>, watched: &[Fault], most: u64| -> (Verdict, Vec<u8>) {
        let lowered = fault.map_or(lowered.clone(), |it| it.put_in(&lowered));
        let bench = Testbench::watching(&case.elaboration, &modules, &lowered, top, 1, watched);
        let mut bench = bench.expect("it is simulated");
        bench.at_most(most);
        bench.until_error();
        let mut out = Vec::new();
        (bench.run(None, &mut out).expect("it is memory"), out)
    };
    let found = Testbench::faults(&case.elaboration, &modules, &lowered, top, |_| true);
    let found = found.expect("it is simulated");
    let (plain, printed) = run(None, &[], u64::MAX);
    let (watched, same) = run(None, &found, u64::MAX);
    assert!(plain.is_good(), "{plain:?}");
    assert_eq!((plain.steps, &printed), (watched.steps, &same));
    let lines = found.iter().zip(&watched.met).map(|(fault, met)| {
        let at = fault.span.start as usize..fault.span.end as usize;
        let line = text[..at.start].lines().count().max(1);
        let what = match fault.change {
            Change::Swapped { from, to } => format!("{from} is {to}"),
            Change::Dropped(op) => format!("no {op}"),
            change => format!("{change:?}"),
        };
        let (verdict, out) = run(Some(fault), &[], plain.steps * 3);
        let end = match (met, verdict.end) {
            (false, _) => {
                // So that it need not be run.
                assert_eq!((verdict.steps, &out), (plain.steps, &printed), "{what}");
                "makes no difference".to_string()
            }
            (true, End::Finished) => "is missed".to_string(),
            (true, End::Failed { why, .. }) => why,
            (true, end) => format!("{end:?}"),
        };
        format!("line {line}, `{}`, {what}: {end}\n", &text[at])
    });
    lines.collect()
}

#[test]
fn faults_are_noticed_or_not() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/faults");
    snapshots::check(&cases, "out", |_, text| faults(&text));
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
            .args(PLUSARGS)
            .output()
            .expect("the model runs");
        let theirs = String::from_utf8(output.stdout).expect("text");
        // What Verilator says of itself.
        let theirs: Vec<&str> = theirs
            .lines()
            .filter(|it| !it.starts_with("- ") && !it.starts_with("%Warning"))
            .collect();
        let ours = run(&case.name, &case.text());
        let mut ours: Vec<&str> = ours.lines().collect();
        ours.pop();
        assert_eq!(ours, theirs, "{}", case.name);
    });
}

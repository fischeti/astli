//! The typed body of each frame a top builds, then of each package, as
//! `astli elab` prints the tree: each member, statement and expression with its type, its value
//! where it is a constant, and each conversion.
//!
//!     cargo run --release -p astli-sema --example typed -- -F design.f top
//!     cargo run --release -p astli-sema --example typed -- --count -F design.f top
//!     cargo run --release -p astli-sema --example typed -- --built -F design.f top
//!
//! The filelist's files are the design, with its `+incdir+` and
//! `+define+`, its paths relative to it. With `--count`, it builds every
//! frame's typed body and prints how many frames, expressions and
//! conversions there are instead, and how long each step took, to measure
//! it; with `--built`, it stops once the frames are built, to measure
//! what the typed bodies add.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::typed::{ExprKind, TypedBody};
use astli_sema::{Built, Design, Elaboration, lower};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, rest) = match args.first().map(String::as_str) {
        Some(mode @ ("--count" | "--built")) => (mode, &args[1..]),
        _ => ("", &args[..]),
    };
    let [flag, filelist, top] = rest else {
        eprintln!("usage: typed [--count | --built] -F <filelist> <top>");
        std::process::exit(1);
    };
    if flag != "-F" {
        eprintln!("usage: typed [--count | --built] -F <filelist> <top>");
        std::process::exit(1);
    }

    let start = Instant::now();
    let (build, units) = read(Path::new(filelist));
    let mut hirs = Vec::new();
    for path in &units {
        let mut session = Session::new().building(build.clone());
        let Some(file) = session.open(path) else {
            eprintln!("cannot read {}", path.display());
            continue;
        };
        let expanded = session.expand(file);
        hirs.push(Arc::new(lower(&parse_expanded(&session, &expanded.tokens))));
    }
    let elaboration = Elaboration::new(Arc::new(Design::new(hirs)));
    let Some(body) = elaboration.top(top) else {
        eprintln!("no definition `{top}`");
        std::process::exit(1);
    };
    let lowered = start.elapsed();
    let built = Built::new(&elaboration, &[body]);
    let elaborated = start.elapsed() - lowered;
    if mode == "--built" {
        eprintln!(
            "{} frames; lowered in {lowered:.2?}, built in {elaborated:.2?}",
            built.frames().len()
        );
        return;
    }

    let start = Instant::now();
    if mode == "--count" {
        let counts = TypedBody::each(&elaboration, &built, |typed, _| {
            let exprs = typed.exprs().count();
            let conversions = (typed.exprs())
                .filter(|(_, expr)| matches!(expr.kind, ExprKind::Convert { .. }))
                .count();
            (exprs, conversions)
        });
        let exprs: usize = counts.iter().map(|it| it.0).sum();
        let conversions: usize = counts.iter().map(|it| it.1).sum();
        eprintln!(
            "{} frames, {exprs} expressions, {conversions} conversions; lowered in \
             {lowered:.2?}, built in {elaborated:.2?}, typed in {:.2?}",
            built.frames().len(),
            start.elapsed()
        );
        return;
    }
    // Then the packages, which what the top builds holds none of.
    for built in [built, Built::packages(&elaboration)] {
        for dump in TypedBody::each(&elaboration, &built, |typed, walked| {
            typed.dump(walked, &built)
        }) {
            print!("{dump}");
        }
    }
}

/// How a filelist builds its files, and the files, one a line, its paths
/// relative to it.
fn read(filelist: &Path) -> (Build, Vec<std::path::PathBuf>) {
    let Ok(text) = std::fs::read_to_string(filelist) else {
        eprintln!("cannot read {}", filelist.display());
        std::process::exit(1);
    };
    let base = filelist.parent().unwrap_or(Path::new("."));
    let mut build = Build::new();
    let mut units = Vec::new();
    for line in text.lines().map(str::trim).filter(|it| !it.is_empty()) {
        if let Some(dir) = line.strip_prefix("+incdir+") {
            build = build.include_dir(base.join(dir));
        } else if let Some(define) = line.strip_prefix("+define+") {
            let (name, body) = define.split_once('=').unwrap_or((define, "1"));
            build = build.define(name, body);
        } else if !line.starts_with("//") {
            units.push(base.join(line));
        }
    }
    (build, units)
}

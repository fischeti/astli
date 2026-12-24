//! PULP's EDA benchmarks, as `scripts/fetch-corpus.sh` fetches them: real
//! modules, simulated beside their source as the cases are.

use std::path::Path;
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Built, Design, Elaboration, lower};

use crate::{Case, simulate};

/// The variant called `name` whose filelist `list` is, its paths relative to
/// it, built from `top`.
fn variant(name: &str, list: &Path, top: &str) -> Case {
    let dir = list.parent().expect("a filelist is in a directory");
    let text = std::fs::read_to_string(list).expect("a variant has a filelist");
    let (mut build, mut units, mut given) = (Build::new(), Vec::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if let Some(path) = line.strip_prefix("+incdir+") {
            build = build.include_dir(dir.join(path));
            given.push(format!("+incdir+{}", dir.join(path).display()));
        } else if let Some(define) = line.strip_prefix("+define+") {
            let (name, body) = define.split_once('=').unwrap_or((define, "1"));
            build = build.define(name, body);
            given.push(line.to_string());
        } else if !line.is_empty() && !line.starts_with("//") {
            units.push(dir.join(line));
            given.push(dir.join(line).display().to_string());
        }
    }
    let hirs = units.iter().map(|path| {
        let mut session = Session::new().building(build.clone());
        let file = session.open(path).expect("a filelist's file is there");
        let expanded = session.expand(file);
        Arc::new(lower(&parse_expanded(&session, &expanded.tokens)))
    });
    let elaboration = Elaboration::new(Arc::new(Design::new(hirs.collect())));
    let top = elaboration.top(top).expect("a variant has its top");
    let built = Built::new(&elaboration, &[top]);
    Case {
        name: name.to_string(),
        text: String::new(),
        given,
        session: Session::new(),
        elaboration,
        built,
    }
}

/// Compares each module of the variant `<design>.<variant>` that is lowered
/// whole; fails where none is.
fn agrees(target: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eda-benchmarks");
    let Ok(targets) = std::fs::read_to_string(root.join("targets.mk")) else {
        eprintln!("skipping: run scripts/fetch-corpus.sh to populate eda-benchmarks/");
        return;
    };
    let root = root.canonicalize().expect("it was just read from");
    // `<design>.<variant>.TOP := <top>`, one line each.
    let top = (targets.lines())
        .find_map(|line| line.strip_prefix(target)?.strip_prefix(".TOP :="))
        .expect("the variant is one of `targets.mk`");
    let (design, name) = target.split_once('.').expect("<design>.<variant>");
    let list = format!("{design}/variants/{name}/filelist.f");
    let mut case = variant(target, &root.join(list), top.trim());
    if design == "redmule" {
        // Verilator 5.032 ends in an internal error where it puts a FIFO's
        // wide words, which an index picks, into the slices taken of them.
        case.given.push("-fno-gate".to_string());
    }
    let graph = case.modules();
    let modules = graph.each(|module| module);
    let mut compared = 0;
    for (path, outputs) in simulate::compare(&case, &graph, &modules) {
        for output in outputs.into_iter().flatten() {
            assert_eq!(output.difference, None, "{target}: {path}");
            compared += output.compared;
        }
    }
    assert!(compared > 0, "{target}: nothing was compared");
}

// Designs that the Verilator of a Linux distribution reads and that take a
// minute or two. Each of the larger ones takes many.

#[test]
fn verilator_ara_agrees_with_its_source() {
    agrees("ara.default");
}

#[test]
fn verilator_cv32e40p_agrees_with_its_source() {
    agrees("cv32e40p.default");
}

#[test]
fn verilator_cva6_agrees_with_its_source() {
    agrees("cva6.default");
}

#[test]
fn verilator_cvfpu_agrees_with_its_source() {
    agrees("cvfpu.full");
}

#[test]
fn verilator_ita_agrees_with_its_source() {
    agrees("ita.default");
}

#[test]
fn verilator_opope_agrees_with_its_source() {
    agrees("opope.default");
}

#[test]
fn verilator_redmule_agrees_with_its_source() {
    agrees("redmule.default");
}

#[test]
fn verilator_serial_link_agrees_with_its_source() {
    agrees("serial_link.default");
}

#[test]
fn verilator_spi_host_agrees_with_its_source() {
    agrees("spi_host.default");
}

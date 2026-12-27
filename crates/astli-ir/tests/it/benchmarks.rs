//! Designs of `rtl-bench`, as `scripts/fetch-corpus.sh` fetches it: real
//! modules, simulated beside their source as the cases are.

use std::path::Path;
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Built, Design, Elaboration, lower};
use astli_testing::benchmarks::{Variant, variants};

use crate::{Case, simulate};

/// `variant`, of the package at `root`, built from its top.
fn case(variant: &Variant, root: &Path) -> Case {
    let listed = variant.listed(root);
    let (mut build, mut given) = (Build::new(), Vec::new());
    for dir in listed.include_dirs {
        given.push(format!("+incdir+{}", dir.display()));
        build = build.include_dir(dir);
    }
    for (name, body) in listed.defines {
        given.push(format!("+define+{name}={body}"));
        build = build.define(name, body);
    }
    given.extend(listed.files.iter().map(|it| it.display().to_string()));
    let hirs = listed.files.iter().map(|path| {
        let mut session = Session::new().building(build.clone());
        let file = session.open(path).expect("a filelist's file is there");
        let expanded = session.expand(file);
        Arc::new(lower(&parse_expanded(&session, &expanded.tokens)))
    });
    let elaboration = Elaboration::new(Arc::new(Design::new(hirs.collect())));
    let top = elaboration
        .top(&variant.top)
        .expect("a variant has its top");
    let built = Built::new(&elaboration, &[top]);
    Case {
        name: variant.id.clone(),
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
    let Some((root, variants)) = variants() else {
        return;
    };
    let variant = (variants.iter().find(|it| it.id == target)).expect("the package has it");
    let mut case = case(variant, &root);
    if variant.design == "redmule" {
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

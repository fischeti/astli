//! Every case under `tests/data/ir/`, built from the definition called
//! `top`: each module's graph compared with the `.ir` beside it, and the
//! Verilog it prints as, or why it does not, with the `.v`. What a check of
//! each case under `tests/data/check/` reports, its top synthesized, is
//! compared with the `.check` beside it. The tests whose
//! names begin with `verilator_` simulate that Verilog beside its source,
//! and need Verilator.
//!
//! A case is a file, and the reason it exists is a comment inside it. Adding
//! one means writing the `.sv` and running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run -p astli-ir
//! ```

mod assertions;
mod benchmarks;
mod bind;
mod by_hand;
mod clocks;
mod diff;
mod random;
mod simulate;
mod state;

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_ir::{INITIAL_VALUE_ONLY, Link, Modules, NodeKind, Printer, Source};
use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::{Built, Design, Elaboration, FileId, check, check_built, lower};
use astli_testing::snapshots;
use astli_text::Diagnostic;

/// A design elaborated from its top.
struct Case {
    name: String,
    text: String,
    /// What else Verilator reads it from: files, and the `+incdir+` and
    /// `+define+` they are read with.
    given: Vec<String>,
    session: Session<'static>,
    elaboration: Elaboration,
    built: Built,
}

impl Case {
    fn new(name: &str, text: String) -> Case {
        let mut session = Session::new();
        let file = session.add(name, text.clone());
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        assert!(
            expanded.diagnostics.is_empty() && parsed.diagnostics.is_empty(),
            "{name}: {:?}",
            (expanded.diagnostics.iter().chain(&parsed.diagnostics)).collect::<Vec<_>>()
        );
        let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
        let top = elaboration.top("top").expect("a case has a `top`");
        let built = Built::new(&elaboration, &[top]);
        Case {
            name: name.to_string(),
            text,
            given: Vec::new(),
            session,
            elaboration,
            built,
        }
    }

    fn modules(&self) -> Modules<'_> {
        Modules::new(&self.elaboration, &self.built)
    }

    fn place(&self, span: astli_text::Span) -> String {
        let origins = self.session.origins();
        let at = origins.reported_at(span);
        origins.line_col(at.src_id, at.start).to_string()
    }

    /// What printing a module said, as comments.
    fn said(&self, found: &[(FileId, Diagnostic)]) -> String {
        (found.iter())
            .map(|(_, it)| format!("// {}: {}\n", self.place(it.at), it.message))
            .collect()
    }
}

fn cases() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ir")
}

#[test]
fn snapshots_ir() {
    snapshots::check_with(&cases(), "ir", &["v"], |name, text| {
        let case = Case::new(name, text);
        let modules = case.modules();
        let place = |source: &Source| case.place(source.span);
        (modules.ids())
            .map(|id| modules.lower(id).dump(&modules, &place))
            .collect()
    });
}

#[test]
fn snapshots_verilog() {
    snapshots::check_with(&cases(), "v", &["ir"], |name, text| {
        let case = Case::new(name, text);
        let modules = case.modules();
        let printer = Printer::new(&modules);
        let printed =
            modules
                .ids()
                .map(|id| modules.lower(id))
                .map(|module| match printer.print(&module) {
                    Ok(printed) => printed.text + &case.said(&printed.left_out),
                    Err(refused) => {
                        format!("// no {}\n{}", printer.name(module.id), case.said(&refused))
                    }
                });
        printed.collect::<Vec<_>>().join("\n")
    });
}

/// What sema and then the hardware of a synthesized top say; if nothing but
/// what relies on an initial value, each of its modules is lowered whole, its
/// asynchronous resets to constants.
#[test]
fn snapshots_check() {
    snapshots_checked("check", |case, found, hardware| {
        let modules = case.modules();
        let opaque = |mut module: astli_ir::Module| {
            modules.settle_resets(&mut module);
            let links = module.instances.iter().flat_map(|it| &it.connections);
            (module.nodes.iter()).any(|it| match it.kind {
                NodeKind::Opaque(_) => true,
                NodeKind::Reg { reset, .. } => {
                    reset.is_some_and(|reset| !module.is_constant(reset.value))
                }
                _ => false,
            }) || links
                .into_iter()
                .any(|it| matches!(it.link, Link::Opaque(_)))
        };
        let whole = !modules.each(opaque).contains(&true);
        let mut hardware = hardware.iter();
        let silent = found.is_empty() && hardware.all(|it| it.code == INITIAL_VALUE_ONLY);
        assert_eq!(silent, whole, "{}: errors, or no opaque node", case.name);
    });
}

/// Which variables more than one thing drives, in a top that is not
/// synthesized.
#[test]
fn snapshots_drivers() {
    snapshots_checked("drivers", |_, _, _| {});
}

/// What a check of each case in `dir` reports, by sema and by the hardware.
fn snapshots_checked(dir: &str, holds: impl Fn(&Case, &[Diagnostic], &[Diagnostic])) {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(dir);
    snapshots::check_with(&cases, "check", &[], |name, text| {
        let case = Case::new(name, text);
        let (elaboration, built) = (&case.elaboration, &case.built);
        let (file, _) = elaboration.design().files().next().expect("a case");
        let mut found = check(elaboration, file, Some(built));
        found.extend(check_built(elaboration, built).into_iter().map(|it| it.1));
        let synthesized = match dir {
            "check" => built.tops(),
            _ => &[],
        };
        let mut hardware: Vec<_> = (astli_ir::check(elaboration, built, synthesized).into_iter())
            .map(|it| it.1)
            .collect();
        hardware.sort_by_key(|it| it.at.start);
        holds(&case, &found, &hardware);
        let mut out = String::new();
        let mut say = |found: &[Diagnostic]| {
            for it in found {
                let (at, code) = (case.place(it.at), it.code);
                write!(out, "{at}: {}[{code}] {}", it.severity, it.message).unwrap();
                for label in &it.labels {
                    write!(out, ", {} {}", label.message, case.place(label.at)).unwrap();
                }
                out.push('\n');
            }
        };
        say(&found);
        say(&hardware);
        out
    });
}

/// Simulates each module of a case that is lowered whole, with everything
/// below it, beside its source. The rest is not compared, and the output
/// says so.
#[test]
fn verilator_cases_agree_with_their_source() {
    snapshots::cases(&cases(), &["ir", "v"]).run("not a case or one's snapshot", |found| {
        let case = Case::new(&found.name, found.text());
        let graph = case.modules();
        let modules = graph.each(|module| module);
        for (path, compared) in simulate::compare(&case, &graph, &modules) {
            match compared {
                Err(why) => println!("{}: {path} is not compared: {why}", case.name),
                Ok(outputs) => {
                    for output in outputs {
                        assert_eq!(output.difference, None, "{}: {path}", case.name);
                    }
                }
            }
        }
    });
}

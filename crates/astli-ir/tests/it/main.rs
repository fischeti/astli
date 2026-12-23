//! Every case under `tests/data/ir/`, built from the definition called
//! `top`: each module's graph compared with the `.ir` beside it, and the
//! Verilog it prints as, or why it does not, with the `.v`. The tests whose
//! names begin with `verilator_` simulate that Verilog beside its source,
//! and need Verilator.
//!
//! A case is a file, and the reason it exists is a comment inside it. Adding
//! one means writing the `.sv` and running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run -p astli-ir
//! ```

mod benchmarks;
mod by_hand;
mod domains;
mod simulate;

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_ir::{Modules, Printer, Refusal, Source};
use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::{Built, Design, Elaboration, lower};
use astli_testing::snapshots;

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

    fn refusals(&self, refused: &[Refusal]) -> String {
        (refused.iter())
            .map(|it| format!("// {}: {}\n", self.place(it.span), it.message))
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
                    Ok(printed) => {
                        let mut text = printed.text;
                        for node in printed.left_out {
                            let at = case.place(module.nodes[node].source.span);
                            writeln!(text, "// {at}: left out").unwrap();
                        }
                        text
                    }
                    Err(refused) => format!(
                        "// no {}\n{}",
                        printer.name(module.id),
                        case.refusals(&refused)
                    ),
                });
        printed.collect::<Vec<_>>().join("\n")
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

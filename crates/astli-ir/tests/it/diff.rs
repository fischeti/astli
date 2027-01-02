//! Every case under `tests/data/diff/`, two versions of a design with a line
//! between them: what differs in their hardware, compared with the `.diff`
//! beside it. And random modules, against the Verilog they print as and with
//! a fault in each.

use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

use astli_ir::{Compared, Kind, Module, Modules, Of, Printer, Source, Version, diff};
use astli_testing::random::{self, Rng};
use astli_testing::snapshots;

use crate::{Case, simulate};

const BETWEEN: &str = "// The new version.\n";

/// What differs between the hardware of two cases.
fn compared([old, new]: [(&Case, &Modules); 2]) -> Vec<Compared> {
    let (a, b) = (old.0.session.origins(), new.0.session.origins());
    let (a, b) = (
        |it: &Source| a.slice(it.span).to_string(),
        |it: &Source| b.slice(it.span).to_string(),
    );
    diff(
        &Version::new(old.1, &a),
        &Version::new(new.1, &b),
        old.1.tops().into_iter().zip(new.1.tops()).collect(),
    )
}

#[test]
fn snapshots_diff() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/diff");
    snapshots::check_with(&cases, "diff", &[], |name, text| {
        let (old, new) = text.split_once(BETWEEN).expect("two versions");
        let [old, new] = [old, new].map(|it| Case::new(name, it.to_string()));
        let modules = [old.modules(), new.modules()];
        let mut out = String::new();
        for it in compared([(&old, &modules[0]), (&new, &modules[1])]) {
            writeln!(out, "{}:", modules[1].path(it.new)).unwrap();
            for it in it.changes {
                let place = |case: &Case, it: Option<Source>| {
                    it.map_or("none".into(), |it| case.place(it.span))
                };
                let places = (place(&old, it.old), place(&new, it.new));
                writeln!(out, "  {:?} {} {} at {places:?}", it.kind, it.what, it.name).unwrap();
                for note in it.notes {
                    writeln!(out, "    {note}").unwrap();
                }
            }
        }
        out
    });
}

/// `modules`, each its name and its text, with a `top` that has one of each
/// that is `compared`.
fn with_top(modules: &[(String, String)], compared: impl Fn(&str) -> bool) -> Case {
    let (mut text, mut top) = (String::new(), String::from("module top;\n"));
    for (name, module) in modules {
        text += module;
        if compared(name) {
            writeln!(top, "  {name} u_{name} ();").unwrap();
        }
    }
    Case::new("faults.sv", text + &top + "endmodule\n")
}

fn random_modules(seed: u64, count: usize) -> Vec<(String, String)> {
    let made = random::modules(seed, count).into_iter();
    made.map(|it| (it.name, it.text)).collect()
}

/// The Verilog a module prints as has its registers and its logic under other
/// names, and its conditions in another form.
#[test]
fn random_modules_are_the_same_as_what_they_print_as() {
    for seed in 0..3 {
        let old = with_top(&random_modules(seed, 40), |_| true);
        let modules = old.modules();
        let printer = Printer::new(&modules);
        let printed = modules.each(|it| printer.print(&it).expect("it is whole").text);
        let new = Case::new("printed.v", printed.concat());
        let again = new.modules();
        for it in compared([(&old, &modules), (&new, &again)]) {
            let mut changes = it.changes.iter();
            let wrong = changes.find(|it| it.kind != Kind::Rewritten);
            assert_eq!(wrong, None, "seed {seed}: {}", modules.path(it.old));
        }
    }
}

/// What one operator is taken for another.
const FAULTS: [(&str, &str); 12] = [
    (" + ", " - "),
    (" - ", " + "),
    (" & ", " | "),
    (" | ", " ^ "),
    (" ^ ", " & "),
    (" == ", " != "),
    (" < ", " <= "),
    (" > ", " >= "),
    (" && ", " || "),
    (" || ", " && "),
    ("if (", "if (!"),
    (" = ", " = ~"),
];

/// `text` with one of [`FAULTS`] in some place.
fn with_fault(rng: &mut Rng, text: &str) -> String {
    let places: Vec<_> = (FAULTS.iter())
        .flat_map(|(was, now)| text.match_indices(was).map(move |it| (it.0, was, now)))
        .filter(|(at, ..)| {
            let line = text[..*at].rsplit('\n').next().unwrap_or_default();
            !["for", "localparam", "parameter", "typedef"]
                .iter()
                .any(|it| line.contains(it))
        })
        .collect();
    let Some(&(at, was, now)) = (!places.is_empty()).then(|| &places[rng.below(places.len())])
    else {
        return text.to_string();
    };
    format!("{}{now}{}", &text[..at], &text[at + was.len()..])
}

/// A module with a fault in it that is called the same simulates the same.
#[test]
fn verilator_random_faults_are_found() {
    let seed = std::env::var("SEED").map_or(0, |it| it.parse().expect("`SEED` is a number"));
    let mut rng = Rng::new(seed);
    let made = random_modules(seed, 100);
    let faulty: Vec<_> = (made.iter())
        .map(|(name, text)| (name.clone(), with_fault(&mut rng, text)))
        .collect();
    let same = the_same(&made, &faulty);
    assert!(same.len() < 50, "seed {seed}: {same:?}");

    let old = with_top(&made, |it| same.contains(it));
    let new = with_top(&faulty, |it| same.contains(it));
    let modules = new.modules();
    let graph = modules.each(|module| module);
    for (path, found) in simulate::compare(&old, &modules, &graph) {
        if let Ok(outputs) = found {
            for it in outputs {
                assert_eq!(it.difference, None, "seed {seed}: {path}");
            }
        }
    }
}

/// The names of the modules that do not differ, nor what is below them.
fn the_same(old: &[(String, String)], new: &[(String, String)]) -> HashSet<String> {
    let (old, new) = (with_top(old, |_| true), with_top(new, |_| true));
    let modules = [old.modules(), new.modules()];
    let mut same = vec![false; modules[1].len()];
    for it in compared([(&old, &modules[0]), (&new, &modules[1])]) {
        same[it.new.index()] = it.changes.is_empty();
    }
    let graph = modules[1].each(|module| module);
    let design = new.elaboration.design();
    (graph.iter())
        .filter(|it| all_same(&graph, it, &same))
        .map(|it| design.symbol(it.definition).name.text.to_string())
        .filter(|it| it != "top")
        .collect()
}

/// Whether `same` holds for `module` and for each below it.
fn all_same(modules: &[Module], module: &Module, same: &[bool]) -> bool {
    same[module.id.index()]
        && module.instances.iter().all(|it| match it.of {
            Of::Module(id) => all_same(modules, &modules[id.index()], same),
            Of::Unknown(_) => false,
        })
}

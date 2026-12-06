//! The stages that read the design the page's files make: what `astli
//! check` finds in it, and the instance tree `astli elab` prints.
//!
//! The design is every unit, a file with a unit's extension that no other
//! file includes, each expanded with the build every file shares, as the
//! command reads a package's. What the command adds for a package is not
//! here: dependencies, features, a test's points, `-G`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_index::{Index, Summary};
use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::{Built, Design, Elaboration, FileId, Hir, check, check_built, lower};
use astli_text::{Diagnostic, Origins};
use serde::Serialize;

use crate::Files;
use crate::position::{Found, diagnostics, place_of};

/// One unit, expanded, parsed and lowered.
struct Unit {
    hir: Arc<Hir>,
    origins: Origins,
    summary: Summary,
    /// What its expansion and its parser reported.
    found: Vec<Diagnostic>,
}

/// The units `files` hold, in their order, and an index of what each
/// declares and uses.
fn units(files: &Files) -> (Vec<Unit>, Index) {
    let mut units = Vec::new();
    let mut included = Vec::new();
    for path in &files.paths {
        let unit_like = matches!(
            path.extension().and_then(|it| it.to_str()),
            Some("sv" | "v")
        );
        if !unit_like {
            continue;
        }
        let unit = lowered(files, path);
        included.extend(
            (unit.origins.files())
                .filter(|&file| unit.origins.included_from(file).is_some())
                .filter_map(|file| unit.origins.path(file).map(Path::to_path_buf)),
        );
        units.push((path, unit));
    }
    // A file another includes is a header, whatever its extension.
    let units: Vec<Unit> = (units.into_iter())
        .filter(|(path, _)| !included.contains(path))
        .map(|(_, unit)| unit)
        .collect();
    let index = Index::new(units.iter().map(|unit| unit.summary.clone()).collect());
    (units, index)
}

fn lowered(files: &Files, path: &PathBuf) -> Unit {
    let mut session = Session::reading(&files.texts).building(files.build());
    let file = session.add(path, files.texts[path].clone());
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    let mut found = expanded.diagnostics;
    found.extend(parsed.diagnostics.iter().cloned());
    let summary = Summary::new(session.origins(), file, &parsed);
    Unit {
        hir: Arc::new(lower(&parsed)),
        origins: session.into_origins(),
        summary,
        found,
    }
}

/// The modules and programs no unit uses, which could be tops, in the
/// order declared.
fn candidates(index: &Index) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (_, declaration) in index.tops() {
        if !names.contains(&declaration.name) {
            names.push(declaration.name.clone());
        }
    }
    names
}

fn design(units: &[Unit]) -> Arc<Design> {
    Arc::new(Design::new(
        units.iter().map(|unit| unit.hir.clone()).collect(),
    ))
}

/// Why `top` cannot be elaborated from, if it cannot.
fn refused(index: &Index, elaboration: &Elaboration, top: &str) -> Option<String> {
    if let Err(unknown) = index.reachable(&[top]) {
        return Some(unknown.to_string());
    }
    match elaboration.top(top) {
        Some(_) => None,
        None => Some(format!("no module, interface or program is called `{top}`")),
    }
}

#[derive(Serialize)]
pub(crate) struct Checked {
    /// The modules and programs no unit uses, which could be tops.
    tops: Vec<String>,
    /// The top elaborated from, if one was asked for.
    top: Option<String>,
    /// Why it could not be, in which case nothing was checked.
    refused: Option<String>,
    /// What the expansion, the parser and the check found, each unit's in
    /// turn, after a name declared more than once.
    diagnostics: Vec<Found>,
}

/// What `astli check` finds in the units of `files`, from `top` if it
/// names one: then what only its build can get wrong is checked too, and
/// only the units it reaches are reported.
pub(crate) fn checked(files: &Files, top: &str) -> Checked {
    let (units, index) = units(files);
    let tops: Vec<&str> = [top].into_iter().filter(|it| !it.is_empty()).collect();
    let elaboration = match tops.is_empty() {
        true => Elaboration::new(design(&units)),
        false => Elaboration::with_tops(design(&units), &tops),
    };
    let mut checked = Checked {
        tops: candidates(&index),
        top: tops.first().map(|it| it.to_string()),
        refused: tops
            .first()
            .and_then(|top| refused(&index, &elaboration, top)),
        diagnostics: Vec::new(),
    };
    if checked.refused.is_some() {
        return checked;
    }
    let ids: Vec<FileId> = elaboration.design().files().map(|(file, _)| file).collect();
    let (built, mut of_built) = match tops.first() {
        Some(top) => {
            let body = elaboration.top(top).expect("a top not refused has a body");
            let built = Built::new(&elaboration, &[body]);
            let found = check_built(&elaboration, &built);
            (Some(built), found)
        }
        None => (None, Vec::new()),
    };
    let shown = match tops.is_empty() {
        true => (0..units.len()).collect(),
        false => index
            .reachable(&tops)
            .expect("a top not refused is declared"),
    };
    checked.diagnostics = redeclared(files, &index, &shown, &tops);
    for &unit in &shown {
        let mut found = check(&elaboration, ids[unit], built.as_ref());
        found.extend(
            (of_built.extract_if(.., |(file, _)| *file == ids[unit])).map(|(_, found)| found),
        );
        found.sort_by_key(|diagnostic| (diagnostic.at.src_id, diagnostic.at.start));
        // What the expansion and the parser said comes first, as found.
        let mut all = units[unit].found.clone();
        all.extend(found);
        checked
            .diagnostics
            .extend(diagnostics(&units[unit].origins, &all));
    }
    checked
}

/// Each name more than one of the units `shown` declares: an error if one
/// of them uses it or it is the top, since which declaration is meant is
/// then unclear, and a warning if nothing does.
fn redeclared(files: &Files, index: &Index, shown: &[usize], tops: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for redeclared in index.redeclared(shown) {
        let [first, rest @ ..] = redeclared.declarations.as_slice() else {
            continue;
        };
        let used = redeclared.referenced || tops.contains(&redeclared.name);
        let how = match used {
            true => "used, so which one it means is unclear",
            false => "used nowhere",
        };
        let message = format!(
            "`{}` is declared {} times and {how}",
            redeclared.name,
            redeclared.declarations.len()
        );
        let notes = (rest.iter())
            .map(|declaration| format!("also declared at {}", declaration.location))
            .collect();
        let at = place_of(files, &first.location, &first.name);
        let severity = if used { "error" } else { "warning" };
        found.push(Found::new(
            severity,
            "declared-twice",
            message,
            at,
            "declared here",
            notes,
        ));
    }
    found
}

#[derive(Serialize)]
pub(crate) struct Elaborated {
    /// The modules and programs no unit uses, which could be tops.
    tops: Vec<String>,
    /// The top elaborated from: the one asked for, or the first candidate.
    top: Option<String>,
    /// Why there is no tree.
    refused: Option<String>,
    /// The instance tree, an indented line for each instance and generate
    /// block, as `astli elab` prints it.
    tree: String,
    /// What the expansion and the parser found in each unit.
    diagnostics: Vec<Found>,
}

/// The instance tree `astli elab` prints for the units of `files` from
/// `top`, or from the first unit's first candidate if `top` is empty.
pub(crate) fn elaborated(files: &Files, top: &str) -> Elaborated {
    let (units, index) = units(files);
    let tops = candidates(&index);
    let top = match top.is_empty() {
        true => tops.first().cloned(),
        false => Some(top.to_string()),
    };
    let diagnostics = (units.iter())
        .flat_map(|unit| diagnostics(&unit.origins, &unit.found))
        .collect();
    let Some(name) = top.clone() else {
        return Elaborated {
            tops,
            top,
            refused: Some("every module is instantiated, so name the top to elaborate from".into()),
            tree: String::new(),
            diagnostics,
        };
    };
    let elaboration = Elaboration::with_tops(design(&units), &[&name]);
    let refused = refused(&index, &elaboration, &name);
    let tree = match refused {
        Some(_) => String::new(),
        None => elaboration.dump(
            elaboration
                .top(&name)
                .expect("a top not refused has a body"),
        ),
    };
    Elaborated {
        tops,
        top,
        refused,
        tree,
        diagnostics,
    }
}

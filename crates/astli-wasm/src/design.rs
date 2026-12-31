//! The stages that read the design the page's files make: what `astli
//! check` finds in it, and the instance tree `astli elab` prints, with
//! each body's parameters and ports as `--json` writes them.
//!
//! The design is every unit, a file with a unit's extension that no other
//! file includes, each expanded with the build every file shares, as the
//! command reads a package's. What the command adds for a package is not
//! here: dependencies, features, a test's points, `-G`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_index::{Index, Summary};
use astli_lint::{Config, Linter, Waivers};
use astli_parse::{NOT_PARSED, parse_expanded};
use astli_preproc::Session;
use astli_sema::{
    BodyEntry, Built, ChildEntry, Connected, Design, Elaboration, EntryKind, FileId, Hierarchy,
    Hir, ParameterEntry, ParameterValue, PortEntry, Value, check, check_built, lower,
};
use astli_text::{Diagnostic, Origins, Span};
use serde::Serialize;

use crate::Files;
use crate::position::{Found, Place, Places, diagnostics, place_of};

/// One unit, expanded, parsed and lowered.
struct Unit {
    path: PathBuf,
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
        path: path.clone(),
        hir: Arc::new(lower(&parsed)),
        origins: session.into_origins(),
        summary,
        found,
    }
}

/// What a stage that may elaborate from a top says of it.
#[derive(Serialize)]
pub(crate) struct FromTop {
    /// The modules and programs no unit uses, which could be tops.
    tops: Vec<String>,
    /// The top elaborated from, if one was asked for.
    top: Option<String>,
    /// Why it could not be, in which case nothing that reads the design
    /// ran.
    refused: Option<String>,
}

/// What the rules that read the design find in the unit at `path`, at
/// their default levels, as `astli lint` does: from `top` if it names one,
/// which judges only the units it reaches and runs the width rules over
/// what it builds. Before them, what its expansion left a compiler unable
/// to read, which the file as written only warns of. None for a file that
/// is no unit, as a header is not.
pub(crate) fn linted(
    files: &Files,
    path: &Path,
    waivers: &Waivers,
    top: &str,
) -> (FromTop, Vec<Found>) {
    let (units, index) = units(files);
    let tops: Vec<&str> = [top].into_iter().filter(|it| !it.is_empty()).collect();
    let elaboration = match tops.is_empty() {
        true => Elaboration::new(design(&units)),
        false => Elaboration::with_tops(design(&units), &tops),
    };
    let from = FromTop {
        tops: candidates(&index),
        top: tops.first().map(|it| it.to_string()),
        refused: (tops.first()).and_then(|top| refused(&index, &elaboration, top)),
    };
    let Some(at) = units.iter().position(|unit| unit.path == path) else {
        return (from, Vec::new());
    };
    if from.refused.is_some() {
        return (from, Vec::new());
    }
    let built = match tops.first() {
        Some(top) => {
            let reached = index
                .reachable(&tops)
                .expect("a top not refused is declared");
            if !reached.contains(&at) {
                return (from, Vec::new());
            }
            let body = elaboration.top(top).expect("a top not refused has a body");
            Some(Built::new(&elaboration, &[body]))
        }
        None => None,
    };
    let file = elaboration.design().files().nth(at).map(|(file, _)| file);
    let file = file.expect("each unit is a file of the design");
    let config = Config::default();
    let linter = Linter::new(&elaboration, built.as_ref(), &[], &[], [&config]);
    let unit = &units[at];
    let mut found: Vec<Diagnostic> = (unit.found.iter())
        .filter(|it| it.code == NOT_PARSED)
        .cloned()
        .collect();
    found.extend(linter.lint(file, &unit.origins, waivers, &config));
    (from, diagnostics(&unit.origins, &found))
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
        None => Some(format!(
            "no module, interface, program or package is called `{top}`"
        )),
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
            let mut found = check_built(&elaboration, &built);
            found.extend(astli_ir::check(&elaboration, &built, &[]));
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
    /// The bodies the tree builds, with their parameters and ports, as
    /// `astli elab --json` writes them.
    design: Option<Outline>,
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
            design: None,
            diagnostics,
        };
    };
    let elaboration = Elaboration::with_tops(design(&units), &[&name]);
    let refused = refused(&index, &elaboration, &name);
    let (tree, design) = match refused {
        Some(_) => (String::new(), None),
        None => {
            let body = elaboration
                .top(&name)
                .expect("a top not refused has a body");
            let hierarchy = Hierarchy::new(&elaboration, &[body]);
            (
                elaboration.dump(body),
                Some(outline(&elaboration, &units, &hierarchy)),
            )
        }
    };
    Elaborated {
        tops,
        top,
        refused,
        tree,
        design,
        diagnostics,
    }
}

/// The design a top builds: each body once, which an instance names by its
/// place in `bodies`.
#[derive(Serialize)]
pub(crate) struct Outline {
    tops: Vec<usize>,
    bodies: Vec<Body>,
}

#[derive(Serialize)]
struct Body {
    /// The definition built, null for a body that is no definition's.
    definition: Option<Definition>,
    children: Vec<Child>,
}

#[derive(Serialize)]
struct Definition {
    name: String,
    keyword: &'static str,
    /// Where its name is declared.
    at: Option<Place>,
    #[serde(rename = "extern")]
    prototype: bool,
    parameters: Vec<Parameter>,
    ports: Vec<Port>,
}

#[derive(Serialize)]
struct Parameter {
    name: String,
    local: bool,
    /// `type` or `value`.
    kind: &'static str,
    /// A value's type; null for a type parameter.
    #[serde(rename = "type")]
    ty: Option<String>,
    /// The value, or the type a type parameter names; null where sema
    /// cannot evaluate it.
    value: Option<String>,
    /// Whether it is the value the definition's defaults give it.
    default: bool,
}

#[derive(Serialize)]
struct Port {
    name: String,
    /// Null for an interface port, and for a port nothing declares.
    direction: Option<&'static str>,
    /// The type, or for an interface port the interface as written.
    #[serde(rename = "type")]
    ty: Option<String>,
    width: Option<u32>,
    interface: bool,
}

#[derive(Serialize)]
struct Child {
    name: String,
    #[serde(flatten)]
    kind: ChildKind,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ChildKind {
    Instance {
        definition: String,
        /// Its body's place in `bodies`; null past the depth sema walks.
        body: Option<usize>,
        dims: Option<Vec<(i64, i64)>>,
        at: Option<Place>,
        connections: Vec<Connection>,
    },
    Missing {
        definition: String,
        at: Option<Place>,
    },
    Gate {
        gate: String,
        at: Option<Place>,
    },
    Block {
        children: Vec<Child>,
    },
    Undecided,
}

#[derive(Serialize)]
struct Connection {
    port: String,
    /// The expression's text, the port's name for `.name` and `.*`, or
    /// null where nothing is declared by that name.
    text: Option<String>,
}

/// `hierarchy` as the page reads it, its spans placed in the units'
/// files.
fn outline(elaboration: &Elaboration, units: &[Unit], hierarchy: &Hierarchy) -> Outline {
    let files = elaboration.design().files().map(|(file, _)| file);
    let mut placer = Placer {
        units: files.zip(units).collect(),
        places: HashMap::new(),
    };
    Outline {
        tops: hierarchy.tops.clone(),
        bodies: (hierarchy.bodies.iter())
            .map(|body| placer.body(body))
            .collect(),
    }
}

struct Placer<'a> {
    units: HashMap<FileId, &'a Unit>,
    places: HashMap<FileId, Places<'a>>,
}

impl Placer<'_> {
    fn body(&mut self, body: &BodyEntry) -> Body {
        let definition = body.definition.as_ref().map(|it| Definition {
            name: it.name.to_string(),
            keyword: it.keyword,
            at: self.place(it.at),
            prototype: it.prototype,
            parameters: it.parameters.iter().map(parameter).collect(),
            ports: (it.ports.iter()).map(|port| self.port(port)).collect(),
        });
        Body {
            definition,
            children: self.children(&body.children),
        }
    }

    fn port(&self, port: &PortEntry) -> Port {
        match port {
            PortEntry::Interface { name, ty } => Port {
                name: name.to_string(),
                direction: None,
                ty: self.text(*ty),
                width: None,
                interface: true,
            },
            PortEntry::Data {
                name,
                direction,
                ty,
            } => Port {
                name: name.to_string(),
                direction: *direction,
                ty: Some(ty.to_string()),
                width: ty.width(),
                interface: false,
            },
        }
    }

    fn children(&mut self, children: &[ChildEntry]) -> Vec<Child> {
        let children = children.iter().map(|child| {
            let kind = match &child.kind {
                EntryKind::Instance {
                    definition,
                    body,
                    dims,
                    at,
                    connections,
                } => ChildKind::Instance {
                    definition: definition.to_string(),
                    body: *body,
                    dims: dims.clone(),
                    at: self.place(*at),
                    connections: (connections.iter())
                        .map(|connection| Connection {
                            port: connection.port.to_string(),
                            text: match connection.to {
                                Connected::Expr(at) => self.text(at),
                                Connected::Name => Some(connection.port.to_string()),
                                Connected::Undeclared => None,
                            },
                        })
                        .collect(),
                },
                EntryKind::Missing { definition, at } => ChildKind::Missing {
                    definition: definition.to_string(),
                    at: self.place(*at),
                },
                EntryKind::Gate { gate, at } => ChildKind::Gate {
                    gate: gate.to_string(),
                    at: self.place(*at),
                },
                EntryKind::Block { children } => ChildKind::Block {
                    children: self.children(children),
                },
                EntryKind::Undecided => ChildKind::Undecided,
            };
            Child {
                name: child.name.to_string(),
                kind,
            }
        });
        children.collect()
    }

    /// Where the user wrote `span`, of `file`: a macro's call, for what a
    /// macro expands to.
    fn place(&mut self, (file, span): (FileId, Span)) -> Option<Place> {
        let unit = *self.units.get(&file)?;
        let places = (self.places.entry(file)).or_insert_with(|| Places::new(&unit.origins));
        Some(places.of(unit.origins.reported_at(span)))
    }

    fn text(&self, (file, span): (FileId, Span)) -> Option<String> {
        let unit = self.units.get(&file)?;
        Some(unit.origins.slice(span).to_string())
    }
}

fn parameter(parameter: &ParameterEntry) -> Parameter {
    let (kind, ty, value) = match &parameter.value {
        ParameterValue::Type(ty) => ("type", None, Some(ty.to_string())),
        ParameterValue::Value { ty, value } => (
            "value",
            Some(ty.to_string()),
            match value {
                Value::Unknown(_) => None,
                known => Some(known.to_string()),
            },
        ),
    };
    Parameter {
        name: parameter.name.to_string(),
        local: parameter.local,
        kind,
        ty,
        value,
        default: parameter.default,
    }
}

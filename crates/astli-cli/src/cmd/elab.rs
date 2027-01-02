//! `astli elab` subcommand.
//!
//! Lowers every file of the design as `check` does, then elaborates it from
//! each top and prints the instance tree: each instance with its definition
//! and the values of its parameter port list, each generate block built,
//! and what sema cannot decide or find. With `--json` it writes the design
//! instead: each body the tops build once, with its parameters and ports,
//! and the tree as instances pointing at bodies. With `--ir` it writes the
//! word IR of each module the tops build, as text or with `--json` too as
//! JSON, and with `--verilog` that as plain Verilog, for a tool that reads
//! less SystemVerilog. With `--stats` it counts the flip-flops and latches
//! of each instance.
//!
//! With no file named, the design is the package the current directory is
//! in and its dependencies, as `check` reads it, and the tops are those
//! `--top` names or the manifest's `[top]` tables give.
//!
//! What it writes is a preview, and may change in any release.

mod ir;
mod stats;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;

use astli_ir::{Modules, Printer, Source};
use astli_sema::{
    BodyEntry, Built, ChildEntry, Connected, Connection, EntryKind, FileId, Hierarchy,
    ParameterEntry, ParameterValue, Parts, PortEntry, Ty, Value,
};
use astli_text::{Diagnostic, Origins, Span};
use usage_rs::{Args, RunWith};

use crate::analysis::{self, Analysis, Elaborated};
use crate::cli::{BuildArgs, FeatureArgs, PackageArg, Sources, UnitArgs};
use crate::cmd::{self, Ctx, Outcome};
use crate::discovery::{Plan, Whose};
use crate::error::{Error, Result};
use crate::json::Json;
use crate::render::{self, Out, Report, have, plural};
use crate::term;
use crate::tops::{Chosen, Flags};

/// What the help and the run say of the command's output.
const PREVIEW: &str = "`astli elab` is a preview: what it writes may change in any release";

/// Inspect the elaborated instance hierarchy for a top-level module (preview)
#[derive(Args)]
#[usage(
    after_help = "A preview: what it writes, the tree, the JSON, the IR, the Verilog and the counts alike, may change in any release."
)]
pub struct Elab {
    #[usage(flatten)]
    pub sources: Sources,
    #[usage(flatten)]
    pub unit: UnitArgs,
    #[usage(flatten)]
    pub package: PackageArg,
    #[usage(flatten)]
    pub features: FeatureArgs,
    /// Elaborate from the specified root module, package or [top.NAME] table (can be repeated)
    #[usage(long)]
    pub top: Vec<String>,
    /// Set a parameter as NAME=VALUE in each top that declares it, over what its [top.NAME] table sets (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
    /// Write the elaborated design as JSON: each body built, with its parameters and ports, and the instance tree; with --ir, the hardware
    #[usage(long)]
    pub json: bool,
    /// Write the hardware each module built describes: its signals, what drives them, and its instances
    #[usage(long)]
    pub ir: bool,
    /// Write the hardware each module built describes as plain Verilog, for tools that read less SystemVerilog
    #[usage(long, conflicts("--json", "--ir"))]
    pub verilog: bool,
    /// Count the flip-flops and latches of each instance that hardware reads, those below it included
    #[usage(long, conflicts("--json", "--ir", "--verilog"))]
    pub stats: bool,
    /// Show the counts of only so many levels below each top
    #[usage(long, value_name = "LEVELS", requires = "--stats")]
    pub depth: Option<usize>,
    #[usage(flatten)]
    pub build: BuildArgs,
}

impl RunWith<Ctx<'_>> for Elab {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        let one_unit = self.unit.one(&self.sources)?;
        let target = cmd::choose(self.package.package.as_deref(), self.sources.named())?;
        let mut plan = Plan::new(&target, &self.sources, &self.features, &self.build, run)?;
        plan.one_unit = one_unit;
        let tops = Chosen::of(&plan, &self.top)?;
        if tops.tops.is_empty() {
            return Err(Error::failed("name a top to elaborate from with --top"));
        }
        let mut flags = Flags::new(&self.param, std::slice::from_ref(&tops), true)?;
        plan = plan.for_tops(&tops, run)?;
        plan.define(&tops);
        term::note(PREVIEW).report(run);
        let mut analysis = Analysis::new(out, &mut plan, &tops, &flags, run, false)?;
        flags.check(&analysis)?;
        // What the files reported is printed, and the tree is still built
        // from what they hold.
        let (origins, parsed) = (&analysis.origins, &mut analysis.parsed);
        let reported = (plan.shown(None, Whose::Own).into_iter())
            .map(|unit| (&*origins[unit], std::mem::take(&mut parsed[unit])))
            .collect();
        let rendered = render::reports(reported, |(origins, found)| Report::of(origins, &found))?;
        let reported = analysis::write(out, rendered)?;
        let mut refused = None;
        let written = if self.ir && self.json {
            ir::json(&analysis).to_string()
        } else if self.ir {
            ir(&analysis)
        } else if self.json {
            design(&analysis).to_string()
        } else if self.verilog {
            let (text, tally) = verilog(out, &analysis)?;
            refused = tally;
            text
        } else if self.stats {
            stats::stats(&analysis, self.depth.unwrap_or(usize::MAX), run)
        } else {
            (analysis.tops.iter())
                .map(|top| analysis.elaboration.dump(top.body))
                .collect()
        };
        out.write_all(written.as_bytes()).map_err(Error::Output)?;
        // An error a file holds still leaves a tree to print, but a file
        // that could not be read leaves it short of what that file holds.
        let finished = Outcome {
            wrong: 0,
            ..reported
        }
        .finish_with(analysis.unread);
        analysis.leak();
        finished.and(refused.map_or(Ok(()), Err))
    }
}

/// The Verilog of each module the tops build, less those that hold what does
/// not lower, each reported, and an error counting them if there are any.
fn verilog(out: &mut Out, analysis: &Analysis) -> Result<(String, Option<Error>)> {
    let built = Built::new(&analysis.elaboration, &analysis.bodies());
    let modules = Modules::new(&analysis.elaboration, &built);
    let printer = Printer::new(&modules);
    let printed = modules.each(|module| (module.id, printer.print(&module)));
    let (mut texts, mut refused) = (Vec::with_capacity(printed.len()), 0);
    let mut found: Vec<Vec<Diagnostic>> = vec![Vec::new(); analysis.files.len()];
    // One place is in each module its definition is built as.
    let mut told = HashSet::new();
    for (id, printed) in printed {
        let name = printer.name(id).trim_end();
        let (said, note) = match printed {
            Ok(verilog) => {
                // An `extern` module has no text.
                texts.extend(Some(verilog.text).filter(|text| !text.is_empty()));
                (verilog.left_out, None)
            }
            Err(said) => {
                refused += 1;
                (said, Some(format!("so `{name}` is not written")))
            }
        };
        for (file, mut diagnostic) in said {
            if told.insert((diagnostic.at, diagnostic.message.clone())) {
                diagnostic.notes.extend(note.clone());
                found[file.index()].push(diagnostic);
            }
        }
    }
    let found = (analysis.origins.iter().zip(found))
        .map(|(origins, mut found)| {
            found.sort_by_key(|it| (it.at.src_id, it.at.start));
            (&**origins, found)
        })
        .collect();
    let rendered = render::reports(found, |(origins, found)| Report::of(origins, &found))?;
    analysis::write(out, rendered)?;
    let count = texts.len() + refused;
    let tally = (refused > 0).then(|| {
        Error::tally(format!(
            "{refused} of {} {} what cannot be written as Verilog",
            plural(count, "module"),
            have(refused),
        ))
    });
    Ok((texts.join("\n"), tally))
}

/// The word IR of each module the tops build.
fn ir(analysis: &Analysis) -> String {
    let built = Built::new(&analysis.elaboration, &analysis.bodies());
    let modules = Modules::new(&analysis.elaboration, &built);
    let origins: HashMap<FileId, &Origins> = (analysis.files.iter().copied())
        .zip(analysis.origins.iter().map(|it| &**it))
        .collect();
    let place = |source: &Source| {
        let origins = origins[&source.file];
        let at = origins.reported_at(source.span);
        let line = origins.line_col(at.src_id, at.start);
        match origins.path(at.src_id) {
            Some(path) => format!("{}:{line}", path.display()),
            None => line.to_string(),
        }
    };
    modules
        .each(|module| module.dump(&modules, &place))
        .concat()
}

/// The design the tops build, as `--json` writes it:
///
/// ```json
/// {"tops": [{"name": "soc", "definition": "soc", "body": 0}],
///  "bodies": [{"id": 0, "definition": "soc", "keyword": "module",
///              "path": "rtl/soc.sv", "line": 3, "extern": false,
///              "parameters": [...], "ports": [...], "children": [...]}]}
/// ```
///
/// A body is a definition with its parameters decided, which every instance
/// that decides them alike shares, so each is written once and an instance
/// names its body by `id`. A generate block's children are written in it,
/// a block belonging to the body it is built in.
fn design(analysis: &Analysis) -> Json {
    let bodies: Vec<_> = analysis.tops.iter().map(|top| top.body).collect();
    let hierarchy = Hierarchy::new(&analysis.elaboration, &bodies);
    let written = Written::new(analysis);
    let tops = (analysis.tops.iter().zip(&hierarchy.tops))
        .map(|(Elaborated { top, .. }, &body)| {
            Json::object([
                ("name", Json::str(&top.name)),
                ("definition", Json::str(&top.module)),
                ("body", Json::int(body as u64)),
            ])
        })
        .collect();
    let bodies = (hierarchy.bodies.iter().enumerate())
        .map(|(id, body)| written.body(id, body))
        .collect();
    Json::object([("tops", Json::Array(tops)), ("bodies", Json::Array(bodies))])
}

/// The design as JSON, its places resolved against the files' origins.
struct Written {
    origins: HashMap<FileId, Arc<Origins>>,
}

impl Written {
    fn new(analysis: &Analysis) -> Written {
        Written {
            origins: (analysis.files.iter().copied())
                .zip(analysis.origins.iter().cloned())
                .collect(),
        }
    }

    /// The body numbered `id`: its definition, where that is declared, its
    /// parameters and ports, and what it holds.
    fn body(&self, id: usize, body: &BodyEntry) -> Json {
        let mut fields = vec![("id", Json::int(id as u64))];
        match &body.definition {
            Some(definition) => {
                let (path, line) = self.place(definition.at);
                fields.extend([
                    ("definition", Json::str(&*definition.name)),
                    ("keyword", Json::str(definition.keyword)),
                    ("path", path),
                    ("line", line),
                    ("extern", Json::Bool(definition.prototype)),
                    (
                        "parameters",
                        Json::Array(definition.parameters.iter().map(parameter).collect()),
                    ),
                    (
                        "ports",
                        Json::Array(definition.ports.iter().map(|it| self.port(it)).collect()),
                    ),
                ]);
            }
            None => fields.push(("definition", Json::Null)),
        }
        fields.push(("children", self.children(&body.children)));
        Json::object(fields)
    }

    /// A port with its direction and its type. An interface port has no
    /// direction, and its type is the interface as written.
    fn port(&self, port: &PortEntry) -> Json {
        match port {
            PortEntry::Interface { name, ty } => Json::object([
                ("name", Json::str(&**name)),
                ("interface", Json::Bool(true)),
                ("direction", Json::Null),
                ("type", self.text(*ty)),
                ("width", Json::Null),
            ]),
            PortEntry::Data {
                name,
                direction,
                ty,
            } => Json::object([
                ("name", Json::str(&**name)),
                ("interface", Json::Bool(false)),
                ("direction", Json::or_null(*direction, Json::str)),
                ("type", Json::str(ty.to_string())),
                ("width", Json::or_null(ty.width(), Json::int)),
            ]),
        }
    }

    fn children(&self, children: &[ChildEntry]) -> Json {
        let children = children.iter().map(|child| {
            let name = ("name", Json::str(&*child.name));
            let fields = match &child.kind {
                EntryKind::Instance {
                    definition,
                    body,
                    dims,
                    at,
                    connections,
                } => {
                    let (path, line) = self.place(*at);
                    vec![
                        ("kind", Json::str("instance")),
                        name,
                        ("definition", Json::str(&**definition)),
                        ("body", Json::or_null(*body, |it| Json::int(it as u64))),
                        ("dims", dimensions(dims.as_deref())),
                        ("path", path),
                        ("line", line),
                        ("connections", self.connections(connections)),
                    ]
                }
                EntryKind::Missing { definition, at } => {
                    let (path, line) = self.place(*at);
                    vec![
                        ("kind", Json::str("missing")),
                        name,
                        ("definition", Json::str(&**definition)),
                        ("path", path),
                        ("line", line),
                    ]
                }
                EntryKind::Gate { gate, at } => {
                    let (path, line) = self.place(*at);
                    vec![
                        ("kind", Json::str("gate")),
                        name,
                        ("gate", Json::str(&**gate)),
                        ("path", path),
                        ("line", line),
                    ]
                }
                EntryKind::Block { children } => vec![
                    ("kind", Json::str("block")),
                    name,
                    ("children", self.children(children)),
                ],
                EntryKind::Undecided => vec![("kind", Json::str("undecided")), name],
            };
            Json::object(fields)
        });
        Json::Array(children.collect())
    }

    /// What each port is connected to: the expression's text, or the
    /// port's name for `.name` and `.*`, which connect what that names, and
    /// null where nothing is declared by that name.
    fn connections(&self, connections: &[Connection]) -> Json {
        let connections = connections.iter().map(|connection| {
            let text = match connection.to {
                Connected::Expr(at) => self.text(at),
                Connected::Undeclared => Json::Null,
                Connected::Name => Json::str(&*connection.port),
            };
            Json::object([("port", Json::str(&*connection.port)), ("text", text)])
        });
        Json::Array(connections.collect())
    }

    /// The path and the line where the user wrote `span`, of `file`: a
    /// macro's call, for what a macro expands to.
    fn place(&self, (file, span): (FileId, Span)) -> (Json, Json) {
        let Some(origins) = self.origins.get(&file) else {
            return (Json::Null, Json::Null);
        };
        let at = origins.reported_at(span);
        let path = origins
            .path(at.src_id)
            .map(|path| path.display().to_string());
        let line = origins.line_col(at.src_id, at.start).line;
        (Json::or_null(path, Json::str), Json::int(line))
    }

    /// The text of `span`, of `file`.
    fn text(&self, (file, span): (FileId, Span)) -> Json {
        let text = self.origins.get(&file).map(|origins| origins.slice(span));
        Json::or_null(text, Json::str)
    }
}

/// An instance array's dimensions, null if one is not known.
fn dimensions(dims: Option<&[(i64, i64)]>) -> Json {
    let bounds = |&(left, right): &(i64, i64)| Json::Array(vec![Json::int(left), Json::int(right)]);
    Json::or_null(dims, |dims| Json::Array(dims.iter().map(bounds).collect()))
}

/// A parameter with its value, and whether that is the value its
/// definition's defaults give it.
fn parameter(parameter: &ParameterEntry) -> Json {
    let mut fields = vec![
        ("name", Json::str(&*parameter.name)),
        ("local", Json::Bool(parameter.local)),
    ];
    match &parameter.value {
        ParameterValue::Type(ty) => fields.extend([
            ("kind", Json::str("type")),
            ("type", Json::Null),
            ("value", Json::str(ty.to_string())),
            ("integer", Json::Null),
            ("parts", Json::Null),
        ]),
        ParameterValue::Value { ty, value } => fields.extend([
            ("kind", Json::str("value")),
            ("type", Json::str(ty.to_string())),
            ("value", literal(value)),
            ("integer", Json::or_null(integer(value), Json::Int)),
            ("parts", Json::or_null(value.parts(ty), parts)),
        ]),
    }
    fields.push(("default", Json::Bool(parameter.default)));
    Json::object(fields)
}

/// A struct as an object of its members, an array as a list. What is
/// neither is a number if it is one of 64 bits at most, else its literal.
fn parts(of: Parts) -> Json {
    let part = |ty: &Ty, value: &Value| match value.parts(ty) {
        Some(of) => parts(of),
        None => integer(value).map_or_else(|| literal(value), Json::Int),
    };
    match of {
        Parts::Members(members) => Json::object(
            (members.iter()).map(|(name, ty, value)| (name.to_string(), part(ty, value))),
        ),
        Parts::Elements(ty, values) => {
            Json::Array(values.iter().map(|value| part(&ty, value)).collect())
        }
    }
}

/// `value` as a SystemVerilog literal, null where sema cannot evaluate it.
fn literal(value: &Value) -> Json {
    match value {
        Value::Unknown(_) => Json::Null,
        known => Json::str(known.to_string()),
    }
}

/// `value` as a number, if it is one that 64 bits hold.
fn integer(value: &Value) -> Option<i128> {
    let bits = value.bits()?;
    (bits.to_i64().map(i128::from)).or_else(|| bits.to_u64().map(i128::from))
}

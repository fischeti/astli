//! The design the tops build, as data: each body once, with its
//! parameters' values and its ports' types, and the tree as instances
//! naming the body they build. What `astli elab --json` writes, and what
//! a reader with no terminal shows of an elaboration.
//!
//! Places are spans of the design's files, which the caller resolves
//! against the origins it holds; sema keeps none.

use std::collections::HashMap;

use astli_text::Span;

use crate::bind::Bound;
use crate::design::{FileId, SymbolRef};
use crate::elab::{Blocks, BodyId, ChildKind, Elaboration};
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::Ty;
use crate::value::Value;

/// The bodies the tops build and the tree they make.
///
/// A body is a definition with its parameters decided, which every
/// instance that decides them alike shares, so each is here once and an
/// instance names its body by its place in `bodies`. A generate block's
/// children are held in it, a block belonging to the body it is built in.
#[derive(Debug)]
pub struct Hierarchy {
    /// Each top's body, a place in `bodies`.
    pub tops: Vec<usize>,
    /// Each body, in the order a walk from the tops first finds it.
    pub bodies: Vec<BodyEntry>,
}

#[derive(Debug)]
pub struct BodyEntry {
    pub body: BodyId,
    /// The definition built; `None` for a body that is no definition's.
    pub definition: Option<DefinitionEntry>,
    pub children: Vec<ChildEntry>,
}

#[derive(Debug)]
pub struct DefinitionEntry {
    pub name: Box<str>,
    /// `module`, `interface` or `program`.
    pub keyword: &'static str,
    /// Where its name is declared.
    pub at: (FileId, Span),
    /// Whether it is an `extern` prototype, its body compiled apart.
    pub prototype: bool,
    /// Each parameter it declares, in its parameter port list or its body,
    /// but its `specparam`s.
    pub parameters: Vec<ParameterEntry>,
    pub ports: Vec<PortEntry>,
}

#[derive(Debug)]
pub struct ParameterEntry {
    pub name: Box<str>,
    pub local: bool,
    pub value: ParameterValue,
    /// Whether the value is the one its definition's defaults give it, as
    /// a `localparam` computed from an overridden parameter's is not.
    pub default: bool,
}

#[derive(Debug)]
pub enum ParameterValue {
    /// A type parameter's type.
    Type(Ty),
    Value {
        ty: Ty,
        value: Value,
    },
}

#[derive(Debug)]
pub enum PortEntry {
    /// An interface port, which has no direction: its type is the
    /// interface as written, with its modport.
    Interface { name: Box<str>, ty: (FileId, Span) },
    Data {
        name: Box<str>,
        /// `None` in a non-ANSI port list the body declares nothing for.
        direction: Option<&'static str>,
        ty: Ty,
    },
}

#[derive(Debug)]
pub struct ChildEntry {
    /// As [`Child::name`](crate::Child::name).
    pub name: Box<str>,
    pub kind: EntryKind,
}

#[derive(Debug)]
pub enum EntryKind {
    Instance {
        definition: Box<str>,
        /// Its body, a place in [`Hierarchy::bodies`]; `None` past
        /// [`Elaboration::DEPTH`].
        body: Option<usize>,
        /// An array's dimensions; `None` if one cannot be evaluated.
        dims: Option<Vec<(i64, i64)>>,
        /// Where its name is declared.
        at: (FileId, Span),
        connections: Vec<Connection>,
    },
    /// An instance of a definition no file declares.
    Missing {
        definition: Box<str>,
        at: (FileId, Span),
    },
    /// An instance of a gate or a switch.
    Gate { gate: Box<str>, at: (FileId, Span) },
    /// A generate block built.
    Block { children: Vec<ChildEntry> },
    /// A generate construct sema cannot decide, or a block past
    /// [`Elaboration::BLOCKS`].
    Undecided,
}

/// What a port of an instance is connected to.
#[derive(Debug)]
pub struct Connection {
    pub port: Box<str>,
    pub to: Connected,
}

#[derive(Debug)]
pub enum Connected {
    /// An expression, written there.
    Expr((FileId, Span)),
    /// What the port's name names, for `.name` and `.*`.
    Name,
    /// Nothing, as nothing is declared by the port's name.
    Undeclared,
}

impl Hierarchy {
    /// The bodies `tops` build, each numbered as a walk from them first
    /// finds it.
    pub fn new(elaboration: &Elaboration, tops: &[BodyId]) -> Hierarchy {
        let mut walk = Walk {
            elaboration,
            ids: HashMap::new(),
            found: Vec::new(),
            blocks: Blocks::default(),
        };
        let tops = (tops.iter())
            .map(|&body| walk.id(body, 0).expect("a top is within the depth"))
            .collect();
        // Walking a body finds those of its instances, so the list grows as
        // it is walked.
        let mut bodies = Vec::new();
        while let Some(&(body, depth)) = walk.found.get(bodies.len()) {
            bodies.push(walk.body(body, depth));
        }
        Hierarchy { tops, bodies }
    }
}

/// A walk of the tree from the tops, numbering each body as it is found.
struct Walk<'a> {
    elaboration: &'a Elaboration,
    ids: HashMap<BodyId, usize>,
    /// Each body numbered, by its number, and how deep in the tree it was
    /// first found.
    found: Vec<(BodyId, usize)>,
    /// The generate blocks walked, past which one is undecided.
    blocks: Blocks,
}

impl Walk<'_> {
    /// The number of `body`, found `depth` deep, numbering it if it is new;
    /// `None` past [`Elaboration::DEPTH`].
    fn id(&mut self, body: BodyId, depth: usize) -> Option<usize> {
        if let Some(&id) = self.ids.get(&body) {
            return Some(id);
        }
        if depth > Elaboration::DEPTH {
            return None;
        }
        let id = self.found.len();
        self.ids.insert(body, id);
        self.found.push((body, depth));
        Some(id)
    }

    fn body(&mut self, body: BodyId, depth: usize) -> BodyEntry {
        let design = self.elaboration.design();
        let (file, scope) = self.elaboration.scope(body);
        let definition = (design[file][scope].owner).map(|symbol| SymbolRef { file, symbol });
        let definition = match definition.map(|at| (at, &design.symbol(at).kind)) {
            Some((
                at,
                SymbolKind::Definition {
                    keyword,
                    ports,
                    prototype,
                    ..
                },
            )) => {
                let name = &design.symbol(at).name;
                Some(DefinitionEntry {
                    name: name.text.clone(),
                    keyword: keyword.keyword_text().unwrap_or_default(),
                    at: (file, name.span),
                    prototype: *prototype,
                    parameters: self.parameters(at, body),
                    ports: self.ports(file, body, ports),
                })
            }
            _ => None,
        };
        BodyEntry {
            body,
            definition,
            children: self.children(body, depth + 1),
        }
    }

    /// Each parameter `definition` declares, with its value in `body`.
    fn parameters(&self, definition: SymbolRef, body: BodyId) -> Vec<ParameterEntry> {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let hir = &design[definition.file];
        let SymbolKind::Definition { scope, .. } = design.symbol(definition).kind else {
            return Vec::new();
        };
        let defaults = elaboration.body(definition);
        let mut parameters = Vec::new();
        for member in &hir[scope].members {
            let &Member::Declare(symbol) = member else {
                continue;
            };
            let SymbolKind::Parameter(parameter) = &hir[symbol].kind else {
                continue;
            };
            if parameter.kind == ParameterKind::Specparam {
                continue;
            }
            let ty = elaboration.type_of(body, symbol);
            let (value, default) = match parameter.is_type {
                true => {
                    let default = defaults.is_none_or(|at| elaboration.type_of(at, symbol) == ty);
                    (ParameterValue::Type(ty), default)
                }
                false => {
                    let value = elaboration.value(body, symbol);
                    let default = defaults.is_none_or(|at| elaboration.value(at, symbol) == value);
                    (ParameterValue::Value { ty, value }, default)
                }
            };
            parameters.push(ParameterEntry {
                name: hir[symbol].name.text.clone(),
                local: parameter.is_local(),
                value,
                default,
            });
        }
        parameters
    }

    /// Each of `ports`, of a definition in `file`, with its type in `body`.
    fn ports(&self, file: FileId, body: BodyId, ports: &[SymbolId]) -> Vec<PortEntry> {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[file];
        let ports = ports.iter().map(|&symbol| {
            let at = SymbolRef { file, symbol };
            let (direction, named) = match &hir[symbol].kind {
                SymbolKind::Port(Port { direction, ty, .. }) => (
                    direction.and_then(|it| it.keyword_text()),
                    match ty.kind {
                        TypeKind::Named(named) => Some(named),
                        _ => None,
                    },
                ),
                _ => (None, None),
            };
            let name = hir[symbol].name.text.clone();
            if let (Some(_), Some(named)) = (elaboration.interface_port(at), named) {
                return PortEntry::Interface {
                    name,
                    ty: (file, hir[named].span),
                };
            }
            PortEntry::Data {
                name,
                direction,
                ty: elaboration.symbol_type(body, at),
            }
        });
        ports.collect()
    }

    /// What `body` holds once built, found `depth` deep.
    fn children(&mut self, body: BodyId, depth: usize) -> Vec<ChildEntry> {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let mut children = Vec::new();
        for child in elaboration.children(body).iter() {
            let kind = match &child.kind {
                ChildKind::Instance {
                    symbol,
                    definition,
                    body,
                    dims,
                    ..
                } => EntryKind::Instance {
                    definition: design.symbol(*definition).name.text.clone(),
                    body: self.id(*body, depth),
                    dims: dims.clone(),
                    at: (symbol.file, design.symbol(*symbol).name.span),
                    connections: self.connections(*symbol, *definition),
                },
                ChildKind::Missing { symbol } | ChildKind::Gate { symbol } => {
                    let SymbolKind::Instance(instance) = &design.symbol(*symbol).kind else {
                        continue;
                    };
                    let named = instance.definition.text.clone();
                    let at = (symbol.file, design.symbol(*symbol).name.span);
                    match child.kind {
                        ChildKind::Missing { .. } => EntryKind::Missing {
                            definition: named,
                            at,
                        },
                        _ => EntryKind::Gate { gate: named, at },
                    }
                }
                ChildKind::Block { body } if self.blocks.enter(*body) => EntryKind::Block {
                    children: self.children(*body, depth + 1),
                },
                ChildKind::Block { .. } | ChildKind::Undecided { .. } => EntryKind::Undecided,
            };
            children.push(ChildEntry {
                name: child.name.clone(),
                kind,
            });
        }
        children
    }

    /// What each port of `definition` the instance `at` connects is
    /// connected to.
    fn connections(&self, at: SymbolRef, definition: SymbolRef) -> Vec<Connection> {
        let design = self.elaboration.design();
        let declared = &design[definition.file];
        let connections = (self.elaboration.connections(at).into_iter()).map(|(port, found)| {
            let to = match found {
                Bound::Expr(expr) => Connected::Expr((at.file, design[at.file][expr].span)),
                Bound::Name(Resolution::Undeclared(_), _) => Connected::Undeclared,
                Bound::Name(..) => Connected::Name,
            };
            Connection {
                port: declared[port].name.text.clone(),
                to,
            }
        });
        connections.collect()
    }
}

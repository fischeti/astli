//! Lowers the bodies a design builds to modules.

use std::sync::OnceLock;

use astli_sema::{
    Arg, Bound, Built, ChildKind, Driver, Elaboration, ExprId, FileId, Hir, Holds, Member,
    Resolution, ScopeId, SymbolKind, SymbolRef, Ty,
};
use astli_syntax::SyntaxKind::*;
use astli_syntax::spelled_name;
use astli_text::Span;
use rayon::prelude::*;
use rustc_hash::FxHashSet;

use crate::scopes::{At, Named, PortOf, Scopes, direction};
use crate::uses::{Accesses, Gathered, names_below};
use crate::{
    Bits, Connection, Direction, Instance, Link, Module, ModuleId, Node, NodeKind, Of, Source,
    What, Why,
};

/// The modules the tops of a [`Built`] build: one for each body, in the
/// order of [`Built::frames`]. None is made before it is asked for, so that
/// a large design need not be held whole.
pub struct Modules<'a> {
    pub(crate) elaboration: &'a Elaboration,
    pub(crate) built: &'a Built,
    /// Each module's frame.
    frames: Vec<usize>,
    /// Each frame's module, if it is the body of one.
    of_frame: Vec<Option<ModuleId>>,
    /// The generate blocks each frame holds.
    pub(crate) blocks: Vec<Vec<usize>>,
    accesses: Vec<OnceLock<Accesses>>,
    ports: Vec<OnceLock<Vec<PortEntry>>>,
}

/// A port of a module, as its instances see it.
struct PortEntry {
    name: Box<str>,
    direction: Direction,
    of: PortOf,
}

impl<'a> Modules<'a> {
    pub fn new(elaboration: &'a Elaboration, built: &'a Built) -> Modules<'a> {
        let design = elaboration.design();
        let mut frames = Vec::new();
        let mut of_frame = vec![None; built.frames().len()];
        let mut blocks = vec![Vec::new(); built.frames().len()];
        for (id, frame) in built.frames().iter().enumerate() {
            if let Some(parent) = frame.parent {
                blocks[parent].push(id);
                continue;
            }
            let hir = &design[frame.file];
            // An interface is part of the modules it is instantiated in.
            let is_module = hir[frame.scope].owner.is_some_and(|owner| {
                matches!(
                    hir[owner].kind,
                    SymbolKind::Definition { keyword, .. }
                        if !matches!(keyword, INTERFACE_KW | PACKAGE_KW)
                )
            });
            if is_module {
                of_frame[id] = Some(ModuleId(frames.len() as u32));
                frames.push(id);
            }
        }
        Modules {
            elaboration,
            built,
            accesses: design.files().map(|_| OnceLock::new()).collect(),
            ports: frames.iter().map(|_| OnceLock::new()).collect(),
            frames,
            of_frame,
            blocks,
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = ModuleId> + use<> {
        (0..self.frames.len() as u32).map(ModuleId)
    }

    /// What `read` makes of each module, in their order. They are lowered
    /// in parallel, and each is dropped once read.
    pub fn each<T: Send>(&self, read: impl Fn(Module) -> T + Sync) -> Vec<T> {
        (0..self.frames.len() as u32)
            .into_par_iter()
            .map(|id| read(self.lower(ModuleId(id))))
            .collect()
    }

    /// Where the module `id` first stands in the tree, the names from the
    /// top down.
    pub fn path(&self, id: ModuleId) -> &'a str {
        &self.built.frames()[self.frames[id.index()]].path
    }

    pub fn definition(&self, id: ModuleId) -> SymbolRef {
        let frame = &self.built.frames()[self.frames[id.index()]];
        let hir = &self.elaboration.design()[frame.file];
        SymbolRef {
            file: frame.file,
            symbol: hir[frame.scope].owner.expect("a module is a definition"),
        }
    }

    pub(crate) fn accesses(&self, file: FileId) -> &Accesses {
        self.accesses[file.index()].get_or_init(|| Accesses::new(self.elaboration, file))
    }

    fn ports(&self, id: ModuleId) -> &[PortEntry] {
        self.ports[id.index()].get_or_init(|| {
            let scopes = Scopes::new(self, self.frames[id.index()], true);
            (scopes.ports.iter().zip(&scopes.port_of))
                .map(|(port, of)| PortEntry {
                    name: scopes.signals[port.signal.index()].name.clone(),
                    direction: port.direction,
                    of: of.clone(),
                })
                .collect()
        })
    }

    /// The name of each port of the module `id`, in order, as its signals
    /// are named.
    pub(crate) fn port_names(&self, id: ModuleId) -> impl Iterator<Item = &str> {
        self.ports(id).iter().map(|port| &*port.name)
    }

    pub fn lower(&self, id: ModuleId) -> Module {
        let frame = self.frames[id.index()];
        let definition = self.definition(id);
        let prototype = matches!(
            self.elaboration.design().symbol(definition).kind,
            SymbolKind::Definition {
                prototype: true,
                ..
            }
        );
        let mut lower = Lower {
            modules: self,
            scopes: Scopes::new(self, frame, false),
            nodes: Vec::new(),
            instances: Vec::new(),
        };
        for at in lower.scopes.inside().collect::<Vec<_>>() {
            lower.items(at);
            lower.children(at);
        }
        Module {
            id,
            definition,
            frame,
            prototype,
            ports: lower.scopes.ports,
            signals: lower.scopes.signals,
            values: Vec::new(),
            nodes: lower.nodes,
            instances: lower.instances,
        }
    }
}

struct Lower<'a> {
    modules: &'a Modules<'a>,
    scopes: Scopes<'a>,
    nodes: Vec<Node>,
    instances: Vec<Instance>,
}

const UNLOWERED: NodeKind = NodeKind::Opaque(Why::Unlowered);

impl<'a> Lower<'a> {
    fn node(
        &mut self,
        kind: NodeKind,
        what: What,
        at: At,
        file: FileId,
        span: Span,
        found: Gathered,
    ) {
        self.nodes.push(Node {
            kind,
            what,
            source: Source {
                frame: self.scopes.all[at].frame,
                file,
                span,
            },
            uses: found.finish(&self.scopes),
        });
    }

    /// All that `driver`, written in the scope `at`, uses.
    fn driven(&self, at: At, file: FileId, driver: Driver) -> Gathered {
        let mut found = Gathered::default();
        self.scopes.gather(Some(at), file, driver, None, &mut found);
        found
    }

    /// What the names below `exprs` are used for, by `driver`.
    fn part_of(&self, at: At, file: FileId, driver: Driver, exprs: &[ExprId]) -> Gathered {
        let hir = &self.modules.elaboration.design()[file];
        let mut names = FxHashSet::default();
        for &expr in exprs {
            names_below(hir, expr, &mut names);
        }
        let mut found = Gathered::default();
        (self.scopes).gather(Some(at), file, driver, Some(&names), &mut found);
        found
    }

    /// The processes, assignments and initialisers `at` holds.
    fn items(&mut self, at: At) {
        let (file, scope, _) = self.scopes.place(at);
        let hir = &self.modules.elaboration.design()[file];
        for member in &hir[scope].members {
            match member {
                Member::Declare(symbol) => {
                    let (kind, what) = match &hir[*symbol].kind {
                        SymbolKind::Net(data) if data.init.is_some() => (UNLOWERED, What::Assign),
                        SymbolKind::Variable(data) if data.init.is_some() => {
                            (NodeKind::Simulation, What::Initial)
                        }
                        // An input's is what an instance that leaves it out
                        // gives it.
                        SymbolKind::Port(port)
                            if port.default.is_some() && port.direction == Some(OUTPUT_KW) =>
                        {
                            (NodeKind::Simulation, What::Initial)
                        }
                        _ => continue,
                    };
                    let found = self.driven(at, file, Driver::Init(*symbol));
                    self.node(kind, what, at, file, hir[*symbol].name.span, found);
                }
                Member::Assign(assigns) => {
                    for &assign in assigns {
                        let found = self.driven(at, file, Driver::Assign(assign));
                        let span = hir[assign].span;
                        self.node(UNLOWERED, What::Assign, at, file, span, found);
                    }
                }
                Member::Process(process) => {
                    let kind = match process.kind {
                        ALWAYS_KW | ALWAYS_COMB_KW | ALWAYS_FF_KW | ALWAYS_LATCH_KW => UNLOWERED,
                        _ => NodeKind::Simulation,
                    };
                    let found = self.driven(at, file, Driver::Process(process.body));
                    let what = What::Process(process.kind);
                    self.node(kind, what, at, file, process.extent, found);
                }
                Member::Alias(nets) => {
                    let found = self.part_of(at, file, Driver::Other, nets);
                    if let Some(&net) = nets.first() {
                        self.node(UNLOWERED, What::Alias, at, file, hir[net].span, found);
                    }
                }
                Member::Opaque(opaque) if hir[*opaque].holds != Holds::Nothing => {
                    let mut found = self.part_of(at, file, Driver::Other, &hir[*opaque].names);
                    found.beyond = true;
                    let kind = NodeKind::Opaque(Why::Unread(hir[*opaque].construct));
                    self.node(kind, What::Region, at, file, hir[*opaque].span, found);
                }
                _ => {}
            }
        }
    }

    /// The instances `at` builds, and what stands for a generate construct
    /// that is not decided.
    fn children(&mut self, at: At) {
        let elaboration = self.modules.elaboration;
        let design = elaboration.design();
        let (file, _, body) = self.scopes.place(at);
        for child in elaboration.children(body).iter() {
            match &child.kind {
                ChildKind::Instance {
                    symbol,
                    definition,
                    body,
                    dims,
                    certain,
                    ..
                } => {
                    if let Some(named) = self.scopes.child(at, &child.name) {
                        self.interface(at, *symbol, *definition, named);
                        continue;
                    }
                    let module = (self.modules.built.frame_of(*body))
                        .filter(|_| *certain)
                        .and_then(|frame| self.modules.of_frame[frame]);
                    let (of, connections) = match module {
                        Some(id) => (Of::Module(id), self.connections(at, *symbol, id)),
                        None => {
                            let name = design.symbol(*definition).name.text.clone();
                            (Of::Unknown(name), self.unknown(at, *symbol))
                        }
                    };
                    self.instance(at, &child.name, *symbol, of, dims.clone(), connections);
                }
                ChildKind::Missing { symbol } => {
                    let SymbolKind::Instance(instance) = &design.symbol(*symbol).kind else {
                        continue;
                    };
                    let of = Of::Unknown(instance.definition.text.clone());
                    let dims = instance.dims.is_empty().then(Vec::new);
                    let connections = self.unknown(at, *symbol);
                    self.instance(at, &child.name, *symbol, of, dims, connections);
                }
                ChildKind::Gate { symbol } => {
                    let found = self.driven(at, symbol.file, Driver::Instance(symbol.symbol));
                    let span = match &design.symbol(*symbol).kind {
                        SymbolKind::Instance(instance) => instance.extent,
                        _ => design.symbol(*symbol).name.span,
                    };
                    self.node(UNLOWERED, What::Gate, at, symbol.file, span, found);
                }
                // Its own scope, or none past the blocks the walk enters.
                ChildKind::Block { body } => {
                    if self.modules.built.frame_of(*body).is_none() {
                        let (file, scope) = elaboration.scope(*body);
                        self.undecided(at, file, &[scope]);
                    }
                }
                ChildKind::Undecided { scopes, .. } => self.undecided(at, file, scopes),
            }
        }
    }

    fn instance(
        &mut self,
        at: At,
        name: &str,
        symbol: SymbolRef,
        of: Of,
        dims: Option<Vec<(i64, i64)>>,
        connections: Vec<Connection>,
    ) {
        self.instances.push(Instance {
            name: format!("{}{name}", self.scopes.all[at].prefix).into(),
            symbol,
            of,
            dims,
            connections,
        });
    }

    /// Uses everything the net or variable `found` names holds, as a port
    /// of `direction` does.
    fn through_name(&self, at: At, found: Resolution, direction: Direction, into: &mut Gathered) {
        let Resolution::Declared(symbol) = found else {
            return;
        };
        let signal =
            (self.scopes.declaring(at, symbol)).and_then(|at| self.scopes.signal_of(at, symbol));
        match signal {
            Some(signal) => use_all(into, signal, direction, true),
            None => {
                into.beyond |= matches!(
                    self.modules.elaboration.design().symbol(symbol).kind,
                    SymbolKind::Net(_) | SymbolKind::Variable(_)
                );
            }
        }
    }

    /// What the instance `symbol` in `at`, of the module `id`, connects.
    fn connections(&self, at: At, symbol: SymbolRef, id: ModuleId) -> Vec<Connection> {
        let bound = self.modules.elaboration.connections(symbol);
        let mut connections = Vec::new();
        for port in self.modules.ports(id) {
            let given = bound.iter().find(|(it, _)| *it == port.of.symbol.symbol);
            let Some(&(_, given)) = given else {
                continue;
            };
            let mut found = Gathered::default();
            match (&port.of.through, given) {
                (None, Bound::Expr(expr)) => {
                    let driver = Driver::Instance(symbol.symbol);
                    found = self.part_of(at, symbol.file, driver, &[expr]);
                }
                (None, Bound::Name(resolution, _)) => {
                    self.through_name(at, resolution, port.direction, &mut found);
                }
                (Some((element, name)), given) => {
                    let named = self.scopes.bound(at, symbol.file, given);
                    // An array of instances may give each of its elements
                    // one of an array of interfaces.
                    let body = self.modules.built.frames()[self.modules.frames[id.index()]].body;
                    let ty = (self.modules.elaboration).type_of(body, port.of.symbol.symbol);
                    let array = matches!(ty, Ty::Array(_));
                    let (scopes, certain) = match named {
                        Some(Named::One(scope)) => (vec![scope], true),
                        Some(Named::Many(all)) if array => (
                            all.get(*element).map(|&(_, it)| it).into_iter().collect(),
                            true,
                        ),
                        Some(Named::Many(all)) => {
                            (all.into_iter().map(|(_, it)| it).collect(), false)
                        }
                        None => (Vec::new(), false),
                    };
                    found.beyond = scopes.is_empty();
                    for scope in scopes {
                        match self.scopes.signal_named(scope, name) {
                            Some(signal) => use_all(&mut found, signal, port.direction, certain),
                            None => found.beyond = true,
                        }
                    }
                }
            }
            connections.push(Connection {
                port: port.name.clone(),
                direction: Some(port.direction),
                link: Link::Opaque,
                uses: found.finish(&self.scopes),
            });
        }
        connections
    }

    /// What the instance `symbol` in `at` connects, whose definition is not
    /// known.
    fn unknown(&self, at: At, symbol: SymbolRef) -> Vec<Connection> {
        let SymbolKind::Instance(instance) = &self.modules.elaboration.design().symbol(symbol).kind
        else {
            return Vec::new();
        };
        let mut connections = Vec::new();
        for (place, arg) in instance.connections.iter().enumerate() {
            let (port, value): (Box<str>, _) = match arg {
                Arg::Positional(Some(value)) => (place.to_string().into(), *value),
                Arg::Named {
                    name,
                    value: Some(value),
                }
                | Arg::Implicit { name, value } => (spelled_name(&name.text).into(), *value),
                _ => continue,
            };
            let driver = Driver::Instance(symbol.symbol);
            let mut found = self.part_of(at, symbol.file, driver, &[value]);
            // An interface, all of which it may use.
            found.beyond |= self.scopes.name(at, symbol.file, value).is_some();
            connections.push(Connection {
                port,
                direction: None,
                link: Link::Opaque,
                uses: found.finish(&self.scopes),
            });
        }
        connections
    }

    /// The connections of an interface instance, whose ports are signals of
    /// the module: each a node between the two.
    fn interface(&mut self, at: At, symbol: SymbolRef, definition: SymbolRef, named: Named) {
        let elaboration = self.modules.elaboration;
        let (inner, array) = match named {
            Named::One(inner) => (vec![inner], false),
            Named::Many(all) => (all.into_iter().map(|(_, it)| it).collect(), true),
        };
        let hir = &elaboration.design()[symbol.file];
        for (port, bound) in elaboration.connections(symbol) {
            let port = SymbolRef {
                file: definition.file,
                symbol: port,
            };
            let direction = direction(elaboration, port);
            for &inner in &inner {
                let Some(signal) = self.scopes.signal_of(inner, port) else {
                    continue;
                };
                let mut found = Gathered::default();
                found.partial = array;
                let span = match bound {
                    Bound::Expr(expr) => {
                        let mut names = FxHashSet::default();
                        names_below(hir, expr, &mut names);
                        let driver = Driver::Instance(symbol.symbol);
                        (self.scopes).gather(
                            Some(at),
                            symbol.file,
                            driver,
                            Some(&names),
                            &mut found,
                        );
                        hir[expr].span
                    }
                    Bound::Name(resolution, span) => {
                        self.through_name(at, resolution, direction, &mut found);
                        span
                    }
                };
                found.partial = false;
                // The port's own side of it, which runs the other way.
                let inward = match direction {
                    Direction::Input => Direction::Output,
                    Direction::Output => Direction::Input,
                    either => either,
                };
                use_all(&mut found, signal, inward, true);
                self.node(UNLOWERED, What::Connection, at, symbol.file, span, found);
            }
        }
    }

    /// What stands for the arms `scopes` of a generate construct, any of
    /// which may be built.
    fn undecided(&mut self, at: At, file: FileId, scopes: &[ScopeId]) {
        let hir = &self.modules.elaboration.design()[file];
        let mut found = Gathered::default();
        found.unsure = true;
        found.beyond = true;
        let mut open = scopes.to_vec();
        while let Some(scope) = open.pop() {
            for member in &hir[scope].members {
                let drivers = match member {
                    Member::Declare(symbol) => match hir[*symbol].kind {
                        SymbolKind::Instance(_) => vec![Driver::Instance(*symbol)],
                        SymbolKind::Net(_) | SymbolKind::Variable(_) => {
                            vec![Driver::Init(*symbol)]
                        }
                        _ => continue,
                    },
                    Member::Assign(assigns) => {
                        assigns.iter().map(|&it| Driver::Assign(it)).collect()
                    }
                    Member::Process(process) => vec![Driver::Process(process.body)],
                    Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
                        open.extend(arms.iter().map(|arm| arm.body));
                        continue;
                    }
                    Member::GenerateFor { body, .. } | Member::Generate(body) => {
                        open.push(*body);
                        continue;
                    }
                    _ => continue,
                };
                for driver in drivers {
                    (self.scopes).gather(Some(at), file, driver, None, &mut found);
                }
            }
        }
        // An arm that holds nothing drives nothing.
        if let Some(span) = scopes.iter().find_map(|&scope| first_span(hir, scope)) {
            let kind = NodeKind::Opaque(Why::Undecided);
            self.node(kind, What::Generate, at, file, span, found);
        }
    }
}

/// Uses all of `signal` as a port of `direction` connected to it does.
fn use_all(into: &mut Gathered, signal: crate::SignalId, direction: Direction, certain: bool) {
    if direction != Direction::Output {
        into.read(signal, Bits::All, certain);
    }
    if direction != Direction::Input {
        into.write(signal, Bits::All, certain);
    }
}

/// Where the first thing `scope` holds stands.
fn first_span(hir: &Hir, scope: ScopeId) -> Option<Span> {
    hir[scope].members.iter().find_map(|member| match member {
        Member::Declare(symbol) => Some(hir[*symbol].name.span),
        Member::Assign(assigns) => assigns.first().map(|it| hir[*it].span),
        Member::Process(process) => Some(process.extent),
        Member::Opaque(opaque) => Some(hir[*opaque].span),
        Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
            arms.iter().find_map(|arm| first_span(hir, arm.body))
        }
        Member::GenerateFor { body, .. } | Member::Generate(body) => first_span(hir, *body),
        _ => None,
    })
}

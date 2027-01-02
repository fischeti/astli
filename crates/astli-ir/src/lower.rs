//! Lowers the bodies a design builds to modules.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::OnceLock;

use astli_sema::typed::{self, Connected};
use astli_sema::{
    Arg, BodyId, Bound, Built, ChildKind, Context, Design, Driver, Elaboration, ExprId, FileId,
    Hir, Holds, Member, Resolution, ScopeId, SymbolId, SymbolKind, SymbolRef, Ty,
};
use astli_syntax::SyntaxKind::*;
use astli_syntax::spelled_name;
use astli_text::Span;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::build::Values;
use crate::constants::{Constants, Given};
use crate::expr::{Run, fixed, flat, initial};
use crate::frames::{Body, Frames, Packages};
use crate::held::{Piece, Track, When};
use crate::names::Names;
use crate::process::Drives;
use crate::scopes::{At, Named, PortOf, Scopes, direction};
use crate::uses::{Accesses, Gathered, names_below};
use crate::{
    Bits, Connection, Direction, Instance, Link, Module, ModuleId, Node, NodeKind, Of, Part,
    SignalId, Source, Stopped, Uses, ValueId, What, Why,
};

/// The modules the tops of a [`Built`] build: one for each body, in the
/// order of [`Built::frames`]. None is made before it is asked for, so that
/// a large design need not be held whole.
pub struct Modules<'a> {
    pub(crate) elaboration: &'a Elaboration,
    pub(crate) built: &'a Built,
    pub(crate) given: Given,
    /// Each module's frame.
    frames: Vec<usize>,
    /// Each frame's module, if it is the body of one.
    of_frame: Vec<Option<ModuleId>>,
    /// The generate blocks each frame holds.
    pub(crate) blocks: Vec<Vec<usize>>,
    accesses: Vec<OnceLock<Accesses>>,
    ports: Vec<OnceLock<Vec<PortEntry>>>,
    packages: OnceLock<Packages>,
}

/// A port of a module, as its instances see it.
struct PortEntry {
    name: Box<str>,
    direction: Direction,
    /// Whether it is a net, which floats where nothing connects it.
    net: bool,
    ty: Ty,
    of: PortOf,
}

impl<'a> Modules<'a> {
    pub fn elaboration(&self) -> &'a Elaboration {
        self.elaboration
    }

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
            let is_module = hir[frame.scope].owner.is_some_and(|owner| {
                match hir[owner].kind {
                    // Part of the modules it is instantiated in, if it is.
                    SymbolKind::Definition {
                        keyword: INTERFACE_KW,
                        ..
                    } => built.tops().contains(&frame.body),
                    SymbolKind::Definition { keyword, .. } => keyword != PACKAGE_KW,
                    _ => false,
                }
            });
            if is_module {
                of_frame[id] = Some(ModuleId(frames.len() as u32));
                frames.push(id);
            }
        }
        Modules {
            elaboration,
            built,
            given: Given::default(),
            accesses: design.files().map(|_| OnceLock::new()).collect(),
            ports: frames.iter().map(|_| OnceLock::new()).collect(),
            packages: OnceLock::new(),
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

    /// The module of each top.
    pub fn tops(&self) -> Vec<ModuleId> {
        let tops = self.built.tops().iter();
        tops.filter_map(|&top| self.of_body(top)).collect()
    }

    /// The module `body` is built as, if it is one's.
    pub fn of_body(&self, body: BodyId) -> Option<ModuleId> {
        self.of_frame[self.built.frame_of(body)?]
    }

    /// The module `frame` is part of, if it is of one.
    pub(crate) fn of_frame(&self, mut frame: usize) -> Option<ModuleId> {
        while let Some(parent) = self.built.frames()[frame].parent {
            frame = parent;
        }
        self.of_frame[frame]
    }

    /// The names of the module `id`.
    pub fn names(&'a self, id: ModuleId) -> Names<'a> {
        Names::new(self, id)
    }

    /// The frame of the body `id` is built from.
    pub(crate) fn frame(&self, id: ModuleId) -> usize {
        self.frames[id.index()]
    }

    /// The body `id` is built from.
    pub(crate) fn body(&self, id: ModuleId) -> BodyId {
        self.built.frames()[self.frames[id.index()]].body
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

    /// Whether the module `id` is an `extern` declaration.
    pub(crate) fn prototype(&self, id: ModuleId) -> bool {
        matches!(
            (self.elaboration.design().symbol(self.definition(id))).kind,
            SymbolKind::Definition {
                prototype: true,
                ..
            }
        )
    }

    pub(crate) fn accesses(&self, file: FileId) -> &Accesses {
        self.accesses[file.index()].get_or_init(|| Accesses::new(self.elaboration, file))
    }

    pub(crate) fn packages(&self) -> &Packages {
        (self.packages).get_or_init(|| Packages::new(self.elaboration))
    }

    fn ports(&self, id: ModuleId) -> &[PortEntry] {
        self.ports[id.index()].get_or_init(|| {
            let scopes = Scopes::new(self, self.frames[id.index()], true);
            (scopes.ports.iter().zip(&scopes.port_of))
                .map(|(port, of)| {
                    let signal = &scopes.signals[port.signal.index()];
                    PortEntry {
                        name: signal.name.clone(),
                        direction: port.direction,
                        net: signal.net,
                        ty: signal.ty.clone(),
                        of: of.clone(),
                    }
                })
                .collect()
        })
    }

    /// Whether the port at `place` of the module `id`, which is also its
    /// signal there, is a signal of an interface that it is connected to.
    pub(crate) fn of_interface(&self, id: ModuleId, place: usize) -> bool {
        (self.ports(id).get(place)).is_some_and(|port| port.of.through.is_some())
    }

    /// The scopes of the module `id`, whose signals are numbered as its own.
    pub(crate) fn scopes(&self, id: ModuleId) -> Scopes<'_> {
        Scopes::new(self, self.frames[id.index()], false)
    }

    /// The name of each port of the module `id`, in order, as its signals
    /// are named.
    pub(crate) fn port_names(&self, id: ModuleId) -> impl Iterator<Item = &str> {
        self.ports(id).iter().map(|port| &*port.name)
    }

    pub fn lower(&self, id: ModuleId) -> Module {
        let frame = self.frames[id.index()];
        let definition = self.definition(id);
        let mut lower = Lower {
            modules: self,
            scopes: self.scopes(id),
            values: Values::default(),
            stopped: None,
            nodes: Vec::new(),
            instances: Vec::new(),
            starts: Vec::new(),
            processes: Vec::new(),
        };
        let frames = Frames::new(self, &lower.scopes);
        for at in lower.scopes.inside().collect::<Vec<_>>() {
            let typed = frames.typed(&lower.scopes, at);
            let body = Body::new(at, &typed, &frames);
            lower.items(&body);
            lower.children(&body);
        }
        let declared = self.elaboration.design().symbol(definition);
        if let SymbolKind::Definition {
            keyword: PRIMITIVE_KW,
            ..
        } = declared.kind
        {
            lower.table(definition.file, declared.name.span);
        }
        if !self.prototype(id) {
            lower.outputs();
        }
        lower.kept();
        lower.repeats();
        lower.settle(&frames);
        lower.sweep();
        Module {
            id,
            definition,
            frame,
            prototype: self.prototype(id),
            ports: lower.scopes.ports,
            signals: lower.scopes.signals,
            values: lower.values.0,
            nodes: lower.nodes,
            instances: lower.instances,
        }
    }
}

struct Lower<'a> {
    modules: &'a Modules<'a>,
    scopes: Scopes<'a>,
    values: Values,
    /// What stopped the last expression or process run, if anything did.
    stopped: Option<Stopped>,
    nodes: Vec<Node>,
    instances: Vec<Instance>,
    /// The initial values that are constants.
    starts: Vec<Start>,
    processes: Vec<Process>,
}

/// What a variable starts as, a constant.
struct Start {
    /// The node that says so.
    node: usize,
    signal: SignalId,
    value: ValueId,
    /// The bits it is declared to give, lowest first and apart.
    bits: Vec<Range<u64>>,
}

/// A process that lowers by itself: what else drives the signals it writes
/// decides more of it.
struct Process {
    /// Those it writes bits of that an index picks and holds the rest, which
    /// is what they do only if nothing else drives them.
    signals: FxHashSet<SignalId>,
    /// The nodes it gave.
    nodes: Range<usize>,
    at: At,
    file: FileId,
}

/// A memory that several processes write at one edge of one clock, which is
/// one register all the same.
struct Shared {
    /// Those processes, by their places among all, in the order written.
    processes: Vec<usize>,
    drives: Drives,
}

/// What a node comes from, and what the accesses of its file name that by.
type By = (What, Driver);

/// Bits of a signal that something drives, each [`Part`] of a target.
type Target = Vec<(SignalId, Range<u64>)>;

impl<'a> Lower<'a> {
    /// What did not lower: what stopped it within, or else `what`, at
    /// `source`.
    fn stopped(&mut self, what: &'static str, source: Source) -> Stopped {
        let why = Why::Unlowered(what);
        self.stopped.take().unwrap_or(Stopped { why, source })
    }

    fn source(&self, at: At, file: FileId, span: Span) -> Source {
        Source {
            frame: self.scopes.all[at].frame,
            file,
            span,
        }
    }

    fn node(
        &mut self,
        kind: NodeKind,
        (what, driver): By,
        at: At,
        file: FileId,
        span: Span,
        found: Gathered,
    ) {
        self.nodes.push(Node {
            kind,
            what,
            driver,
            source: self.source(at, file, span),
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

    fn run<'b>(&'b mut self, body: &Body<'b, 'a>) -> Run<'b, 'a> {
        Run::new(&self.scopes, body, &mut self.values, &mut self.stopped)
    }

    /// What `expr` computes. What only simulation runs of it is a node beside
    /// the one that uses it.
    fn value(&mut self, body: &Body<'_, 'a>, expr: typed::ExprId, by: By) -> Option<ValueId> {
        let mut run = self.run(body);
        let value = run.value(expr)?;
        let left_out = run.left_out;
        self.left_out(left_out, by);
        Some(value)
    }

    fn left_out(&mut self, left_out: Vec<(Source, Gathered)>, (what, driver): By) {
        for (source, found) in left_out {
            self.nodes.push(Node {
                kind: NodeKind::Simulation,
                what,
                driver,
                source,
                uses: found.finish(&self.scopes),
            });
        }
    }

    /// Adds the signals `value` is computed from to what `into` reads.
    fn reads(&mut self, value: ValueId, into: &mut Gathered) {
        (self.values).reads(value, |signal, bits| {
            into.read(signal, Bits::Range(bits), true)
        });
    }

    /// Drives `target` with `value`, a node for each of its parts.
    fn drive(&mut self, target: Target, value: ValueId, (what, driver): By, source: Source) {
        let mut low = self.values.width(value);
        for (signal, bits) in target {
            let width = bits.end - bits.start;
            low -= width;
            let value = self.values.extract(value, low, width, source);
            let mut found = Gathered::default();
            self.reads(value, &mut found);
            found.write(signal, Bits::Range(bits), true);
            self.nodes.push(Node {
                kind: NodeKind::Assign(value),
                what,
                driver,
                source,
                uses: found.finish(&self.scopes),
            });
        }
    }

    /// Lowers the continuous assignment `assign`; whether it does.
    fn assign(&mut self, body: &Body<'_, 'a>, assign: typed::ExprId, source: Source) -> bool {
        let typed::ExprKind::Assign {
            op: EQ, lhs, rhs, ..
        } = body.typed[assign].kind
        else {
            return false;
        };
        let Some(target) = self.run(body).target(lhs) else {
            return false;
        };
        if fixed(&body.typed[rhs].ty) != Some(width(&target)) {
            return false;
        }
        let by = (What::Assign, Driver::Assign(body.typed[assign].hir));
        let Some(value) = self.value(body, rhs, by) else {
            return false;
        };
        self.drive(target, value, by, source);
        true
    }

    /// Drives the net `symbol` with its initialiser; whether that lowers.
    fn net(
        &mut self,
        body: &Body<'_, 'a>,
        symbol: SymbolId,
        init: typed::ExprId,
        source: Source,
    ) -> bool {
        let file = body.typed.file();
        let net = self.scopes.signal_of(body.at, SymbolRef { file, symbol });
        let (Some(net), Some(width)) = (net, fixed(&body.typed[init].ty)) else {
            return false;
        };
        if self.scopes.signals[net.index()].width() != Some(width) {
            return false;
        }
        let by = (What::Assign, Driver::Init(symbol));
        let Some(value) = self.value(body, init, by) else {
            return false;
        };
        self.drive(vec![(net, 0..width)], value, by, source);
        true
    }

    /// Lowers `process`; whether it does.
    fn process(&mut self, body: &Body<'_, 'a>, process: &typed::Process) -> bool {
        if !matches!(
            process.kind,
            ALWAYS_KW | ALWAYS_COMB_KW | ALWAYS_FF_KW | ALWAYS_LATCH_KW
        ) {
            return false;
        }
        let mut run = self.run(body);
        let Some(drives) = run.process(process) else {
            return false;
        };
        let (mut left_out, signals) = (run.left_out, run.picked);
        let first = self.nodes.len();
        let driver = Driver::Process(body.typed[process.body].hir);
        let what = What::Process(process.kind);
        let source = Source {
            frame: body.typed.frame(),
            file: body.typed.file(),
            span: process.extent,
        };
        // One that builds nothing is there all the same.
        if drives.is_empty() && left_out.is_empty() {
            left_out.push((source, Gathered::default()));
        }
        for drive in drives {
            let node = self.driving(drive, (what, driver), source);
            self.nodes.push(node);
        }
        self.left_out(left_out, (what, driver));
        self.processes.push(Process {
            signals,
            nodes: first..self.nodes.len(),
            at: body.at,
            file: body.typed.file(),
        });
        true
    }

    /// The node of a part that a process drives.
    fn driving(
        &mut self,
        (mut kind, signal, bits): (NodeKind, SignalId, Range<u64>),
        (what, driver): By,
        source: Source,
    ) -> Node {
        let mut found = Gathered::default();
        kind.values(|value| self.reads(*value, &mut found));
        found.write(signal, Bits::Range(bits), true);
        Node {
            kind,
            what,
            driver,
            source,
            uses: found.finish(&self.scopes),
        }
    }

    /// Drives the bits of each variable that nothing writes with the constant
    /// they start as.
    fn kept(&mut self) {
        let starts = std::mem::take(&mut self.starts);
        if starts.is_empty() {
            return;
        }
        let signals = starts.iter().map(|it| it.signal);
        let written = written(signals, &self.nodes, &self.instances);
        for start in starts {
            let left = without(&start.bits, &written[&start.signal]);
            let Node {
                what,
                driver,
                source,
                ..
            } = self.nodes[start.node];
            for bits in left.iter().cloned() {
                let width = bits.end - bits.start;
                let value = (self.values).extract(start.value, bits.start, width, source);
                self.drive(vec![(start.signal, bits)], value, (what, driver), source);
            }
            // What is left out of it is said where it stands.
            if left == start.bits {
                self.nodes.swap_remove(start.node);
            }
        }
    }

    /// Leaves out each assignment that gives bits of a net the constant one
    /// before it gives them: equal drivers of a `wire` or a `tri` are one.
    fn repeats(&mut self) {
        let design = self.modules.elaboration.design();
        let mut given = FxHashSet::default();
        for node in &mut self.nodes {
            if let (NodeKind::Assign(value), What::Assign) = (node.kind, node.what)
                && let [part] = &node.uses.writes[..]
                && let Some(constant) = self.values.known(value)
                && let signal = &self.scopes.signals[part.signal.index()]
                && signal.net
                && matches!(signal.net_type(design), None | Some(WIRE_KW | TRI_KW))
                && !given.insert((part.signal, part.bits.clone(), constant.clone()))
            {
                node.kind = NodeKind::Simulation;
            }
        }
    }

    /// Gives a memory that several processes write one register, makes each
    /// process opaque that holds what something else drives in any other way,
    /// and gives the resets of the others the constants they are.
    fn settle(&mut self, frames: &Frames<'a>) {
        let processes = std::mem::take(&mut self.processes);
        let mut shared = self.shared(&processes, frames);
        let mut opaque = vec![false; processes.len()];
        // What an opaque process writes, no other can share with it.
        loop {
            let known = shared.len();
            for (place, process) in processes.iter().enumerate() {
                if !opaque[place] && self.contested(process, &shared) {
                    opaque[place] = true;
                    shared.retain(|_, it| !it.processes.contains(&place));
                }
            }
            if shared.len() == known {
                break;
            }
        }
        let mut constants = None;
        for (place, process) in processes.into_iter().enumerate().rev() {
            let node = &self.nodes[process.nodes.start];
            let (what, driver, source) = (node.what, node.driver, node.source);
            if opaque[place] {
                let found = self.driven(process.at, process.file, driver);
                let why = Why::Unlowered("a memory that another process writes too");
                let opaque = Node {
                    kind: NodeKind::Opaque(Stopped { why, source }),
                    what,
                    driver,
                    source,
                    uses: found.finish(&self.scopes),
                };
                self.nodes.splice(process.nodes, [opaque]);
                continue;
            }
            let mut nodes = process.nodes;
            for (&signal, memory) in &mut shared {
                if !memory.processes.contains(&place) {
                    continue;
                }
                // The last process has the register, and one that writes
                // nothing else is there all the same.
                let mut left = self.nodes[nodes.clone()].to_vec();
                left.retain(|node| node.uses.writes.iter().all(|it| it.signal != signal));
                if memory.processes.last() == Some(&place) {
                    for drive in std::mem::take(&mut memory.drives) {
                        left.push(self.driving(drive, (what, driver), source));
                    }
                }
                if left.is_empty() {
                    left.push(Node {
                        kind: NodeKind::Simulation,
                        what,
                        driver,
                        source,
                        uses: Uses::default(),
                    });
                }
                let end = nodes.start + left.len();
                self.nodes.splice(nodes.clone(), left);
                nodes.end = end;
            }
            self.resets(nodes, &mut constants);
        }
    }

    /// The unpacked arrays that more than one of `processes` writes the same
    /// bits of, each an `always` that waits for the same edge alone, and that
    /// nothing else drives. The standard leaves open which of two writes to
    /// one row counts; here it is that of the process written later.
    fn shared(&mut self, processes: &[Process], frames: &Frames<'a>) -> BTreeMap<SignalId, Shared> {
        let array = |signal: SignalId| {
            let ty = &self.scopes.signals[signal.index()].ty;
            matches!(ty, Ty::Array(_))
        };
        let mut writers: BTreeMap<SignalId, Vec<(Range<u64>, usize)>> = BTreeMap::new();
        let mut elsewhere: FxHashSet<SignalId> = FxHashSet::default();
        let mut process = 0;
        for (place, node) in self.nodes.iter().enumerate() {
            while (processes.get(process)).is_some_and(|it| it.nodes.end <= place) {
                process += 1;
            }
            // What a variable starts as drives only what nothing else does.
            if node.what == What::Initial {
                continue;
            }
            let shares = node.what == What::Process(ALWAYS_KW)
                && matches!(node.kind, NodeKind::Reg { reset: None, .. });
            for part in &node.uses.writes {
                if node.kind == NodeKind::Simulation || !array(part.signal) {
                    continue;
                }
                let width = self.scopes.signals[part.signal.index()].width();
                let bits = match &part.bits {
                    Bits::All => width.map(|width| 0..width),
                    Bits::Range(bits) => Some(bits.clone()),
                    Bits::Some => None,
                };
                match bits.filter(|_| shares) {
                    Some(bits) => (writers.entry(part.signal).or_default()).push((bits, process)),
                    None => {
                        elsewhere.insert(part.signal);
                    }
                }
            }
        }
        let connections = self.instances.iter().flat_map(|it| &it.connections);
        elsewhere.extend(connections.flat_map(|it| it.uses.writes.iter().map(|it| it.signal)));
        writers.retain(|signal, parts| {
            parts.sort_unstable_by_key(|(bits, _)| bits.start);
            // The parts of one process are apart.
            let mut end = 0;
            let overlap = parts.iter().any(|(bits, _)| {
                let overlaps = bits.start < end;
                end = end.max(bits.end);
                overlaps
            });
            overlap && !elsewhere.contains(signal)
        });

        let mut typed = FxHashMap::default();
        let mut shared = BTreeMap::new();
        for (signal, parts) in writers {
            let mut places: Vec<usize> = parts.into_iter().map(|(_, process)| process).collect();
            places.sort_unstable();
            places.dedup();
            places.sort_by(|&a, &b| self.written(&processes[a], &processes[b]));
            // Each goes on from what the ones before it wrote.
            let mut drives = Drives::new();
            let runs = places.iter().all(|&place| {
                let Process { at, ref nodes, .. } = processes[place];
                let driver = self.nodes[nodes.start].driver;
                let typed = (typed.entry(at)).or_insert_with(|| frames.typed(&self.scopes, at));
                let body = Body::new(at, typed, frames);
                match self.after(&body, driver, signal, &drives) {
                    Some(after) => {
                        drives = after;
                        true
                    }
                    None => false,
                }
            });
            if runs {
                let processes = places;
                shared.insert(signal, Shared { processes, drives });
            }
        }
        shared
    }

    /// What drives `signal` once the process `driver` of `body` runs after
    /// those that `before` is of; `None` where it waits for another edge than
    /// they do, or for a second one, or where a blocking assignment writes it.
    fn after(
        &mut self,
        body: &Body<'_, 'a>,
        driver: Driver,
        signal: SignalId,
        before: &Drives,
    ) -> Option<Drives> {
        let typed = body.typed;
        let mut processes = typed.members().iter().filter_map(|member| match member {
            typed::Member::Process(process) => Some(process),
            _ => None,
        });
        let process = processes.find(|it| driver == Driver::Process(typed[it.body].hir))?;
        match &typed[process.body].kind {
            typed::StmtKind::Timed {
                timing: typed::Timing::Events(events),
                ..
            } if events.len() == 1 => {}
            _ => return None,
        }
        let held: Track = (before.iter())
            .filter_map(|(kind, _, bits)| match *kind {
                NodeKind::Reg { data, enable, .. } => Some(Piece {
                    bits: bits.clone(),
                    value: data,
                    when: enable.map_or(When::Always, When::If),
                }),
                _ => None,
            })
            .collect();
        let mut run = self.run(body);
        run.after = Some((signal, held));
        let mut drives = run.process(process)?;
        drives.retain(|(_, it, _)| *it == signal);
        let waits = |(kind, ..): &(NodeKind, SignalId, Range<u64>)| match *kind {
            NodeKind::Reg { clock, edge, .. } => Some((clock, edge)),
            _ => None,
        };
        if let Some((clock, edge)) = before.first().and_then(waits) {
            let (after, its) = drives.first().and_then(waits)?;
            if edge != its || !self.values.same(clock, after) {
                return None;
            }
        }
        Some(drives)
    }

    /// Which of two processes is written first: of two turns of a generate
    /// loop, all of the earlier one is.
    fn written(&self, a: &Process, b: &Process) -> Ordering {
        let scopes = &self.scopes.all;
        let path = |at: At| {
            let mut path: Vec<At> =
                std::iter::successors(Some(at), |&at| scopes[at].parent).collect();
            path.reverse();
            path
        };
        let frames = self.modules.built.frames();
        let scope = |at: At| {
            let frame = &frames[scopes[at].frame];
            (frame.file, frame.scope)
        };
        let turns = (path(a.at).into_iter().zip(path(b.at)))
            .find(|(a, b)| a != b)
            .filter(|&(a, b)| scope(a) == scope(b));
        // A file's statements are numbered in the order written.
        let start = |process: &Process| match self.nodes[process.nodes.start].driver {
            Driver::Process(body) => (process.file, Some(body)),
            _ => (process.file, None),
        };
        turns.map_or_else(|| start(a).cmp(&start(b)), |(a, b)| a.cmp(&b))
    }

    /// Whether anything else drives bits that `process` holds, but for those
    /// of a memory in `shared`.
    fn contested(&self, process: &Process, shared: &BTreeMap<SignalId, Shared>) -> bool {
        let held: Vec<&Part> = (self.nodes[process.nodes.clone()].iter())
            .flat_map(|node| &node.uses.writes)
            .filter(|part| {
                process.signals.contains(&part.signal) && !shared.contains_key(&part.signal)
            })
            .collect();
        if held.is_empty() {
            return false;
        }
        let nodes = (self.nodes.iter().enumerate())
            .filter(|(place, node)| {
                !process.nodes.contains(place) && node.kind != NodeKind::Simulation
            })
            .map(|(_, node)| &node.uses);
        let connections = self.instances.iter().flat_map(|it| &it.connections);
        (nodes.chain(connections.map(|it| &it.uses)))
            .flat_map(|uses| &uses.writes)
            .any(|part| held.iter().any(|held| held.overlaps(part)))
    }

    /// Gives the reset of each register among `nodes` the constant its value
    /// is, where signals of the module make it one.
    fn resets(&mut self, nodes: Range<usize>, constants: &mut Option<Constants>) {
        for place in nodes {
            let NodeKind::Reg {
                reset: Some(reset), ..
            } = self.nodes[place].kind
            else {
                continue;
            };
            if self.values.is_constant(reset.value) {
                continue;
            }
            let constants = constants.get_or_insert_with(|| {
                Constants::new(&self.scopes.ports, &self.nodes, &self.instances)
            });
            // What an input is given, the module does not know.
            let Some(value) = constants.of(&mut self.values, reset.value, &|_| None) else {
                continue;
            };
            let mut kind = self.nodes[place].kind;
            if let NodeKind::Reg {
                reset: Some(reset), ..
            } = &mut kind
            {
                reset.value = value;
            }
            let mut found = Gathered::default();
            kind.values(|value| self.reads(*value, &mut found));
            self.nodes[place].kind = kind;
            self.nodes[place].uses.reads = found.finish(&self.scopes).reads;
        }
    }

    /// What each output starts as that is a variable and has no initial value
    /// of its own.
    fn outputs(&mut self) {
        let ports = self.scopes.ports.iter().zip(&self.scopes.port_of);
        let ports: Vec<SymbolRef> = ports
            .filter(|(port, of)| port.direction == Direction::Output && of.through.is_none())
            .map(|(_, of)| of.symbol)
            .collect();
        for port in ports {
            let declared = self.modules.elaboration.design().symbol(port);
            if let SymbolKind::Port(astli_sema::Port { default: None, .. }) = declared.kind {
                self.unset(0, port);
            }
        }
    }

    /// The processes, assignments and initialisers `body` holds.
    fn items(&mut self, body: &Body<'_, 'a>) {
        let (at, typed) = (body.at, body.typed);
        let file = typed.file();
        let hir = &self.modules.elaboration.design()[file];
        let source = |span| Source {
            frame: typed.frame(),
            file,
            span,
        };
        for member in typed.members() {
            match member {
                typed::Member::Data(data) => {
                    let variable = SymbolRef {
                        file,
                        symbol: data.symbol,
                    };
                    let Some(init) = data.init else {
                        self.unset(at, variable);
                        continue;
                    };
                    let name = hir[data.symbol].name.span;
                    let net = match &hir[data.symbol].kind {
                        SymbolKind::Net(_) => true,
                        // `output y; wire y = a;`
                        SymbolKind::Port(port) => port.keyword.is_some_and(|it| it.is_net_type()),
                        _ => false,
                    };
                    let (kind, what) = if net {
                        if self.net(body, data.symbol, init, source(name)) {
                            continue;
                        }
                        let stopped = self.stopped("this initial value", source(name));
                        (NodeKind::Opaque(stopped), What::Assign)
                    } else {
                        let value = self.run(body).value(init);
                        if let Some(value) = value
                            && let Some(signal) = self.scopes.signal_of(at, variable)
                        {
                            let bits = 0..self.values.width(value);
                            self.starts(signal, value, vec![bits]);
                        }
                        (NodeKind::Simulation, What::Initial)
                    };
                    let driver = Driver::Init(data.symbol);
                    let found = self.driven(at, file, driver);
                    self.node(kind, (what, driver), at, file, name, found);
                }
                typed::Member::Assign(assigns) => {
                    for &assign in assigns {
                        let written = typed[assign].hir;
                        let span = hir[written].span;
                        if self.assign(body, assign, source(span)) {
                            continue;
                        }
                        let stopped = self.stopped("this assignment", source(span));
                        let kind = NodeKind::Opaque(stopped);
                        let driver = Driver::Assign(written);
                        let found = self.driven(at, file, driver);
                        self.node(kind, (What::Assign, driver), at, file, span, found);
                    }
                }
                typed::Member::Process(process) => {
                    if self.process(body, process) {
                        continue;
                    }
                    let kind = match process.kind {
                        ALWAYS_KW | ALWAYS_COMB_KW | ALWAYS_FF_KW | ALWAYS_LATCH_KW => {
                            NodeKind::Opaque(self.stopped("this process", source(process.extent)))
                        }
                        _ => NodeKind::Simulation,
                    };
                    let driver = Driver::Process(typed[process.body].hir);
                    let found = self.driven(at, file, driver);
                    let by = (What::Process(process.kind), driver);
                    self.node(kind, by, at, file, process.extent, found);
                }
                typed::Member::Alias(nets) => {
                    let nets: Vec<ExprId> = nets.iter().map(|&net| typed[net].hir).collect();
                    let found = self.part_of(at, file, Driver::Other, &nets);
                    if let Some(&net) = nets.first() {
                        let span = hir[net].span;
                        let why = Why::Unlowered("an `alias`");
                        let source = source(span);
                        let kind = NodeKind::Opaque(Stopped { why, source });
                        self.node(kind, (What::Alias, Driver::Other), at, file, span, found);
                    }
                }
                // One without a name has no place among the children.
                &(typed::Member::Leaf { symbol, .. }
                | typed::Member::Instance(typed::Instance { symbol, .. }))
                    if hir[symbol].name.text.is_empty() =>
                {
                    self.gate(at, SymbolRef { file, symbol });
                }
                typed::Member::Opaque(opaque) if hir[*opaque].holds != Holds::Nothing => {
                    let mut found = self.part_of(at, file, Driver::Other, &hir[*opaque].names);
                    found.reach(true);
                    let why = Why::Unread(hir[*opaque].construct);
                    let (span, source) = (hir[*opaque].span, source(hir[*opaque].span));
                    let kind = NodeKind::Opaque(Stopped { why, source });
                    self.node(kind, (What::Region, Driver::Other), at, file, span, found);
                }
                _ => {}
            }
        }
    }

    /// Notes that the next node is what gives `bits` of the variable `signal`
    /// their initial `value`, that of all of it, if that is a constant.
    fn starts(&mut self, signal: SignalId, value: ValueId, bits: Vec<Range<u64>>) {
        if self.scopes.signals[signal.index()].width() == Some(self.values.width(value))
            && self.values.is_constant(value)
        {
            self.starts.push(Start {
                node: self.nodes.len(),
                signal,
                value,
                bits,
            });
        }
    }

    /// What `variable` of the scope `at`, which has no initial value of its
    /// own, starts as: what the members of its type are declared with. A net
    /// ignores that.
    fn unset(&mut self, at: At, variable: SymbolRef) {
        let Some(signal) = self.scopes.signal_of(at, variable) else {
            return;
        };
        let of = &self.scopes.signals[signal.index()];
        let mut bits = Vec::new();
        if of.net || valued(&of.ty, 0, &mut bits).is_none() || bits.is_empty() {
            return;
        }
        let name = &self.modules.elaboration.design().symbol(variable).name;
        let source = self.source(at, variable.file, name.span);
        let mut found = Gathered::default();
        for bits in &bits {
            found.write(signal, Bits::Range(bits.clone()), true);
        }
        if let Some(value) = initial(&mut self.values, &of.ty, source) {
            self.starts(signal, value, bits);
        }
        self.nodes.push(Node {
            kind: NodeKind::Simulation,
            what: What::Initial,
            driver: Driver::Init(variable.symbol),
            source,
            uses: found.finish(&self.scopes),
        });
    }

    /// The instances `body` builds, and what stands for a generate construct
    /// that is not decided.
    fn children(&mut self, body: &Body<'_, 'a>) {
        let elaboration = self.modules.elaboration;
        let design = elaboration.design();
        let at = body.at;
        let file = body.typed.file();
        for child in elaboration.children(body.typed.body()).iter() {
            match &child.kind {
                ChildKind::Instance {
                    symbol,
                    definition,
                    body: inner,
                    dims,
                    certain,
                    ..
                } => {
                    // What a `bind` adds is written in its file.
                    let added = body.added(*symbol);
                    let is_bound = added.is_some();
                    let body = added.as_ref().unwrap_or(body);
                    if let Some(named) = self.scopes.child(at, &child.name) {
                        self.interface(body, *symbol, *definition, named);
                        continue;
                    }
                    let module = (self.modules.built.frame_of(*inner))
                        .filter(|_| *certain)
                        .and_then(|frame| self.modules.of_frame[frame]);
                    let (of, connections) = match module {
                        Some(id) => {
                            let name = format!("{}{}", self.scopes.all[at].prefix, child.name);
                            let connections =
                                self.connections(body, *symbol, &name, dims.as_deref(), id);
                            (Of::Module(id), connections)
                        }
                        None => {
                            let name = design.symbol(*definition).name.text.clone();
                            (Of::Unknown(name), self.unknown(at, *symbol))
                        }
                    };
                    let symbol = (*symbol, is_bound);
                    self.instance(at, &child.name, symbol, of, dims.clone(), connections);
                }
                ChildKind::Missing { symbol } => {
                    let SymbolKind::Instance(instance) = &design.symbol(*symbol).kind else {
                        continue;
                    };
                    let of = Of::Unknown(instance.definition.text.clone());
                    let dims = instance.dims.is_empty().then(Vec::new);
                    let connections = self.unknown(at, *symbol);
                    let symbol = (*symbol, !body.holds(*symbol));
                    self.instance(at, &child.name, symbol, of, dims, connections);
                }
                ChildKind::Gate { symbol } => self.gate(at, *symbol),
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

    /// What stands for a gate, or for a primitive's instance without a name.
    fn gate(&mut self, at: At, symbol: SymbolRef) {
        let span = extent(self.modules.elaboration.design(), symbol);
        let driver = Driver::Instance(symbol.symbol);
        let found = self.driven(at, symbol.file, driver);
        let (why, source) = (Why::Unlowered("a gate"), self.source(at, symbol.file, span));
        let kind = NodeKind::Opaque(Stopped { why, source });
        self.node(kind, (What::Gate, driver), at, symbol.file, span, found);
    }

    /// What stands for the table of a primitive, whose name is at `span`.
    fn table(&mut self, file: FileId, span: Span) {
        let mut found = Gathered::default();
        for port in &self.scopes.ports {
            use_all(&mut found, port.signal, port.direction, true);
        }
        let (at, why) = (0, Why::Unlowered("a primitive's table"));
        let source = self.source(at, file, span);
        let kind = NodeKind::Opaque(Stopped { why, source });
        self.node(kind, (What::Gate, Driver::Other), at, file, span, found);
    }

    fn instance(
        &mut self,
        at: At,
        name: &str,
        (symbol, is_bound): (SymbolRef, bool),
        of: Of,
        dims: Option<Vec<(i64, i64)>>,
        connections: Vec<Connection>,
    ) {
        let span = extent(self.modules.elaboration.design(), symbol);
        self.instances.push(Instance {
            source: self.source(at, symbol.file, span),
            name: format!("{}{name}", self.scopes.all[at].prefix).into(),
            symbol,
            is_bound,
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
                if let SymbolKind::Net(_) | SymbolKind::Variable(_) =
                    self.modules.elaboration.design().symbol(symbol).kind
                {
                    into.reach(true);
                }
            }
        }
    }

    /// What the instance `symbol` of `body`, called `name` and of the module
    /// `id`, connects: an array of them if `dims` has any.
    fn connections(
        &mut self,
        body: &Body<'_, 'a>,
        symbol: SymbolRef,
        name: &str,
        dims: Option<&[(i64, i64)]>,
        id: ModuleId,
    ) -> Vec<Connection> {
        let modules = self.modules;
        let at = body.at;
        let bound = modules.elaboration.connections(symbol);
        let driver = Driver::Instance(symbol.symbol);
        let mut connections = Vec::new();
        for port in modules.ports(id) {
            let mut connect = |link, uses| {
                connections.push(Connection {
                    port: port.name.clone(),
                    direction: Some(port.direction),
                    link,
                    uses,
                });
            };
            let given = bound.iter().find(|(it, _)| *it == port.of.symbol.symbol);
            let Some(&(_, given)) = given else {
                if let Some(value) = self.default(at, symbol, modules.frames[id.index()], port) {
                    let value = value.and_then(|it| repeat(&mut self.values, it, dims));
                    let link = match value {
                        Some(value) => Link::In(value),
                        None => {
                            let span = modules.elaboration.design().symbol(symbol).name.span;
                            let source = self.source(at, symbol.file, span);
                            Link::Opaque(self.stopped("a port's default", source))
                        }
                    };
                    connect(link, Uses::default());
                }
                continue;
            };
            let lowered = match &port.of.through {
                None => {
                    let connected = body.connected(symbol, port.of.symbol.symbol);
                    connected.and_then(|it| self.link(body, it, driver, name, dims?, port))
                }
                Some(_) if dims != Some(&[]) => None,
                Some((element, inner)) => {
                    let scope = match self.scopes.bound(at, symbol.file, given) {
                        Some(Named::One(scope)) => Some(scope),
                        Some(Named::Many(all)) => all.get(*element).map(|&(_, it)| it),
                        None => None,
                    };
                    let signal = scope.and_then(|scope| self.scopes.signal_named(scope, inner));
                    let source = match given {
                        Bound::Expr(expr) => modules.elaboration.design()[symbol.file][expr].span,
                        Bound::Name(_, span) => span,
                    };
                    let source = Source {
                        frame: body.typed.frame(),
                        file: symbol.file,
                        span: source,
                    };
                    signal.and_then(|signal| self.whole(signal, port, source))
                }
            };
            if let Some(link) = lowered {
                let uses = self.link_uses(&link, port.direction);
                connect(link, uses);
                continue;
            }
            let span = match given {
                Bound::Expr(expr) => modules.elaboration.design()[symbol.file][expr].span,
                Bound::Name(_, span) => span,
            };
            let source = self.source(at, symbol.file, span);
            let mut stopped = self.stopped("this connection", source);
            // Where a `bind` is written, sema reports a name its target does
            // not declare, but not one it declares by a use, which is not
            // lowered.
            if body.bound && stopped.why == Why::Unknown {
                stopped.why = Why::Unlowered("a name that the target of a bind does not declare");
            }
            let mut found = Gathered::default();
            match (&port.of.through, given) {
                (None, Bound::Expr(expr)) => {
                    found = self.part_of(at, symbol.file, driver, &[expr]);
                }
                (None, Bound::Name(resolution, _)) => {
                    self.through_name(at, resolution, port.direction, &mut found);
                }
                (Some((element, name)), given) => {
                    let named = self.scopes.bound(at, symbol.file, given);
                    // An array of instances may give each of its elements
                    // one of an array of interfaces.
                    let body = modules.built.frames()[modules.frames[id.index()]].body;
                    let ty = (modules.elaboration).type_of(body, port.of.symbol.symbol);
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
                    if scopes.is_empty() {
                        found.reach(true);
                    }
                    for scope in scopes {
                        match self.scopes.signal_named(scope, name) {
                            Some(signal) => use_all(&mut found, signal, port.direction, certain),
                            None => found.reach(true),
                        }
                    }
                }
            }
            connect(Link::Opaque(stopped), found.finish(&self.scopes));
        }
        connections
    }

    /// What an instance that connects nothing to `port`, of the module whose
    /// frame is `inner`, gives it: the constant the port declares, unless
    /// it is written as `.name()`, or what a variable starts as. `None` within where that has
    /// no lowering, and for a port given nothing.
    fn default(
        &mut self,
        at: At,
        instance: SymbolRef,
        inner: usize,
        port: &PortEntry,
    ) -> Option<Option<ValueId>> {
        if port.of.through.is_some() || port.direction != Direction::Input {
            return None;
        }
        (self.declared(instance, inner, port.of.symbol, &port.ty))
            .or_else(|| self.left(at, instance, port))
    }

    /// What `port`, a variable, holds where `instance` connects nothing to
    /// it: what its type starts as, or `None` where that has no lowering.
    /// `None` for a net, and where no bit of it is defined.
    fn left(&mut self, at: At, instance: SymbolRef, port: &PortEntry) -> Option<Option<ValueId>> {
        let elaboration = self.modules.elaboration;
        let mut left = elaboration.unconnected(instance)?.into_iter();
        if port.net || !left.any(|(it, _)| it == port.of.symbol) {
            return None;
        }
        fixed(&port.ty)?;
        let span = elaboration.design().symbol(instance).name.span;
        let source = self.source(at, instance.file, span);
        let value = initial(&mut self.values, &port.ty, source);
        (!value.is_some_and(|it| self.values.is_undef(it))).then_some(value)
    }

    /// [`default`](Self::default) of the input `port`, of type `ty`.
    fn declared(
        &mut self,
        instance: SymbolRef,
        inner: usize,
        port: SymbolRef,
        ty: &Ty,
    ) -> Option<Option<ValueId>> {
        let elaboration = self.modules.elaboration;
        let design = elaboration.design();
        let SymbolKind::Port(declared) = &design.symbol(port).kind else {
            return None;
        };
        let expr = declared.default?;
        let left = elaboration.unconnected(instance);
        if left.is_some_and(|left| !left.iter().any(|&(it, _)| it == port)) {
            return None;
        }
        // `.name()` leaves the port open, while an empty position is given
        // the default as one left out is.
        let SymbolKind::Instance(written) = &design.symbol(instance).kind else {
            return None;
        };
        let name = spelled_name(&design.symbol(port).name.text);
        let opens = |arg: &Arg| matches!(arg, Arg::Named { name: it, value: None } if spelled_name(&it.text) == name);
        if written.connections.iter().any(opens) {
            return None;
        }
        let walked = elaboration.walk(self.modules.built.frames()[inner].body);
        let value = walked.eval_in(&Context {
            expr,
            own: walked.expr_type(expr),
            ty: ty.clone(),
            target: Some(ty.clone()),
        });
        let source = Source {
            frame: inner,
            file: port.file,
            span: design[port.file][expr].span,
        };
        Some(flat(&mut self.values, &value, ty, source))
    }

    /// How a port is joined to all of `signal`.
    fn whole(&mut self, signal: SignalId, port: &PortEntry, source: Source) -> Option<Link> {
        let width = fixed(&port.ty)?;
        if self.scopes.signals[signal.index()].width() != Some(width) {
            return None;
        }
        Some(match port.direction {
            Direction::Input => Link::In(self.values.read(signal, 0..width, source)),
            _ => Link::Out(self.parts(vec![(signal, 0..width)])),
        })
    }

    /// How `port` of the instance called `name`, or of the array of them
    /// `dims` makes, is joined to what it is `connected` to.
    fn link(
        &mut self,
        body: &Body<'_, 'a>,
        connected: &typed::Connection,
        driver: Driver,
        name: &str,
        dims: &[(i64, i64)],
        port: &PortEntry,
    ) -> Option<Link> {
        if port.direction == Direction::Input {
            return (self.input(body, connected, driver, dims)).map(Link::In);
        }
        let (target, ty, source) = self.output(body, connected)?;
        let (has, wants) = (width(&target), fixed(&port.ty)?);
        let count = size(dims)?;
        let packed = ty.packed().is_some() && port.ty.packed().is_some();
        if has == wants.checked_mul(count)? && (packed || dims.is_empty() && alike(&ty, &port.ty)) {
            return Some(Link::Out(self.parts(target)));
        }
        if !dims.is_empty() {
            // An array's elements, the first of which the first instance
            // drives.
            let [(signal, bits)] = &target[..] else {
                return None;
            };
            if fixed(element(&ty, dims)?) != Some(wants) {
                return None;
            }
            let each = (bits.clone().step_by(usize::try_from(wants).ok()?))
                .map(|low| (*signal, low..low + wants))
                .collect();
            return Some(Link::Out(self.parts(each)));
        }
        if !packed || port.direction != Direction::Output {
            return None;
        }
        // What it gives is converted on the way.
        let name = format!("{name}.{}", port.name).into();
        let between = (self.scopes).between(name, port.ty.clone(), port.of.symbol);
        let signed = port.ty.packed()?.signed;
        let value = self.values.read(between, 0..wants, source);
        let value = self.values.resize(value, has, signed, source);
        self.drive(target, value, (What::Connection, driver), source);
        Some(Link::Out(self.parts(vec![(between, 0..wants)])))
    }

    /// What `connected` gives an input, or the inputs of the array of
    /// instances `dims` makes.
    fn input(
        &mut self,
        body: &Body<'_, 'a>,
        connected: &typed::Connection,
        driver: Driver,
        dims: &[(i64, i64)],
    ) -> Option<ValueId> {
        let port = &connected.ty;
        let (value, ty, source) = match connected.value {
            Connected::Nothing => return None,
            Connected::Expr(expr) => {
                let source = self.run(body).source(expr);
                let value = self.value(body, expr, (What::Connection, driver))?;
                (value, body.typed[expr].ty.clone(), source)
            }
            Connected::Wildcard { .. } => {
                let (signal, ty, source) = self.wildcard(body, connected)?;
                let value = self.values.read(signal, 0..fixed(&ty)?, source);
                if dims.is_empty() {
                    let how = typed::How::Given;
                    let value = (self.run(body)).convert(value, &ty, port, how, source)?;
                    (value, port.clone(), source)
                } else {
                    (value, ty, source)
                }
            }
        };
        let (has, wants) = (self.values.width(value), fixed(port)?);
        if has == wants && (dims.is_empty() || alike(&ty, port)) {
            return repeat(&mut self.values, value, Some(dims));
        }
        if dims.is_empty() {
            return None;
        }
        let count = size(dims)?;
        if has != wants.checked_mul(count)? {
            return None;
        }
        if ty.packed().is_some() && port.packed().is_some() {
            return Some(value);
        }
        // The first instance is given an array's first element, which has
        // the lowest bits.
        if fixed(element(&ty, dims)?) != Some(wants) {
            return None;
        }
        let each = (0..count)
            .map(|place| self.values.extract(value, place * wants, wants, source))
            .collect();
        Some(self.values.concat(each, source))
    }

    /// What `connected` has a port drive.
    fn output(
        &mut self,
        body: &Body<'_, 'a>,
        connected: &typed::Connection,
    ) -> Option<(Target, Ty, Source)> {
        match connected.value {
            Connected::Nothing => None,
            Connected::Expr(expr) => {
                let mut run = self.run(body);
                let ty = body.typed[expr].ty.clone();
                Some((run.target(expr)?, ty, run.source(expr)))
            }
            Connected::Wildcard { .. } => {
                let (signal, ty, source) = self.wildcard(body, connected)?;
                Some((vec![(signal, 0..fixed(&ty)?)], ty, source))
            }
        }
    }

    /// The signal a `.*` connects.
    fn wildcard(
        &self,
        body: &Body<'_, 'a>,
        connected: &typed::Connection,
    ) -> Option<(SignalId, Ty, Source)> {
        let Connected::Wildcard { place, span } = connected.value else {
            return None;
        };
        let symbol = place?.symbol();
        let at = self.scopes.declaring(body.at, symbol)?;
        let signal = self.scopes.signal_of(at, symbol)?;
        let source = Source {
            frame: body.typed.frame(),
            file: body.typed.file(),
            span,
        };
        let ty = self.scopes.signals[signal.index()].ty.clone();
        Some((signal, ty, source))
    }

    fn parts(&self, target: Target) -> Vec<Part> {
        (target.into_iter())
            .map(|(signal, bits)| {
                let whole = self.scopes.signals[signal.index()].width() == Some(bits.end);
                Part {
                    signal,
                    bits: match whole && bits.start == 0 {
                        true => Bits::All,
                        false => Bits::Range(bits),
                    },
                    certain: true,
                }
            })
            .collect()
    }

    /// What a port of `direction` joined by `link` uses.
    fn link_uses(&mut self, link: &Link, direction: Direction) -> Uses {
        let mut found = Gathered::default();
        match link {
            Link::Opaque(_) => {}
            Link::In(value) => self.reads(*value, &mut found),
            Link::Out(parts) => {
                for part in parts {
                    if direction != Direction::Output {
                        found.read(part.signal, part.bits.clone(), true);
                    }
                    found.write(part.signal, part.bits.clone(), true);
                }
            }
        }
        found.finish(&self.scopes)
    }

    /// What the instance `symbol` in `at` connects, whose definition is not
    /// known.
    fn unknown(&self, at: At, symbol: SymbolRef) -> Vec<Connection> {
        let hir = &self.modules.elaboration.design()[symbol.file];
        let SymbolKind::Instance(instance) = &hir[symbol.symbol].kind else {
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
            if self.scopes.name(at, symbol.file, value).is_some() {
                found.reach(true);
            }
            connections.push(Connection {
                port,
                direction: None,
                link: Link::Opaque(Stopped {
                    why: Why::Unknown,
                    source: self.source(at, symbol.file, hir[value].span),
                }),
                uses: found.finish(&self.scopes),
            });
        }
        connections
    }

    /// The connections of an interface instance, whose ports are signals of
    /// the module: each a node between the two.
    fn interface(
        &mut self,
        body: &Body<'_, 'a>,
        symbol: SymbolRef,
        definition: SymbolRef,
        named: Named,
    ) {
        let at = body.at;
        let elaboration = self.modules.elaboration;
        let driver = Driver::Instance(symbol.symbol);
        let (inner, array) = match named {
            Named::One(inner) => (vec![inner], false),
            Named::Many(all) => (all.into_iter().map(|(_, it)| it).collect(), true),
        };
        let hir = &elaboration.design()[symbol.file];
        self.defaults(symbol, definition, &inner);
        for (port, bound) in elaboration.connections(symbol) {
            let port = SymbolRef {
                file: definition.file,
                symbol: port,
            };
            let direction = direction(elaboration, port);
            if self.joined(body, symbol, port, direction, &inner, array) {
                continue;
            }
            let span = match bound {
                Bound::Expr(expr) => hir[expr].span,
                Bound::Name(_, span) => span,
            };
            let source = self.source(at, symbol.file, span);
            let kind = NodeKind::Opaque(self.stopped("this connection", source));
            for &inner in &inner {
                let Some(signal) = self.scopes.signal_of(inner, port) else {
                    continue;
                };
                let mut found = Gathered::default();
                found.partial = array;
                match bound {
                    Bound::Expr(expr) => {
                        let mut names = FxHashSet::default();
                        names_below(hir, expr, &mut names);
                        (self.scopes).gather(
                            Some(at),
                            symbol.file,
                            driver,
                            Some(&names),
                            &mut found,
                        );
                    }
                    Bound::Name(resolution, _) => {
                        self.through_name(at, resolution, direction, &mut found);
                    }
                }
                found.partial = false;
                // The port's own side of it, which runs the other way.
                let inward = match direction {
                    Direction::Input => Direction::Output,
                    Direction::Output => Direction::Input,
                    either => either,
                };
                use_all(&mut found, signal, inward, true);
                self.node(
                    kind,
                    (What::Connection, driver),
                    at,
                    symbol.file,
                    span,
                    found,
                );
            }
        }
    }

    /// Lowers the connection of `port` of the interface instance `symbol`,
    /// whose scopes are `inner`, one of each element of an `array`; whether
    /// it does.
    fn joined(
        &mut self,
        body: &Body<'_, 'a>,
        symbol: SymbolRef,
        port: SymbolRef,
        direction: Direction,
        inner: &[At],
        array: bool,
    ) -> bool {
        let driver = Driver::Instance(symbol.symbol);
        let signals = (inner.iter()).map(|&inner| self.scopes.signal_of(inner, port));
        let (Some(connected), Some(signals)) = (
            body.connected(symbol, port.symbol),
            signals.collect::<Option<Vec<_>>>(),
        ) else {
            return false;
        };
        let Some(wants) = fixed(&connected.ty) else {
            return false;
        };
        let count = signals.len() as i64;
        let dims = [(count - 1, 0)];
        let dims = if array { &dims[..] } else { &[] };
        match (direction, &signals[..]) {
            (Direction::Input, _) => {
                let Some(value) = self.input(body, connected, driver, dims) else {
                    return false;
                };
                let source = self.values.0[value.index()].source;
                let target = signals.into_iter().map(|it| (it, 0..wants)).collect();
                self.drive(target, value, (What::Connection, driver), source);
                true
            }
            (Direction::Output, &[signal]) if !array => {
                let Some((target, ty, source)) = self.output(body, connected) else {
                    return false;
                };
                let value = self.values.read(signal, 0..wants, source);
                let has = width(&target);
                let value = match (&connected.ty, &ty) {
                    (Ty::Packed(port), Ty::Packed(_)) => {
                        self.values.resize(value, has, port.signed, source)
                    }
                    (port, ty) if has == wants && alike(port, ty) => value,
                    _ => return false,
                };
                self.drive(target, value, (What::Connection, driver), source);
                true
            }
            _ => false,
        }
    }

    /// Drives each input the interface instance `symbol` leaves out with
    /// what it declares.
    fn defaults(&mut self, symbol: SymbolRef, definition: SymbolRef, inner: &[At]) {
        let design = self.modules.elaboration.design();
        let SymbolKind::Definition { ports, .. } = &design.symbol(definition).kind else {
            return;
        };
        let driver = Driver::Instance(symbol.symbol);
        for &port in ports {
            let port = SymbolRef {
                file: definition.file,
                symbol: port,
            };
            if direction(self.modules.elaboration, port) != Direction::Input {
                continue;
            }
            for &inner in inner {
                let Some(signal) = self.scopes.signal_of(inner, port) else {
                    continue;
                };
                let (frame, ty) = (
                    self.scopes.all[inner].frame,
                    self.scopes.signals[signal.index()].ty.clone(),
                );
                match self.declared(symbol, frame, port, &ty) {
                    None => {}
                    Some(Some(value)) => {
                        let source = self.values.0[value.index()].source;
                        let target = vec![(signal, 0..self.values.width(value))];
                        self.drive(target, value, (What::Connection, driver), source);
                    }
                    Some(None) => {
                        let mut found = Gathered::default();
                        found.write(signal, Bits::All, true);
                        let span = design.symbol(port).name.span;
                        let source = self.source(inner, port.file, span);
                        let kind = NodeKind::Opaque(self.stopped("a port's default", source));
                        self.node(
                            kind,
                            (What::Connection, driver),
                            inner,
                            port.file,
                            span,
                            found,
                        );
                    }
                }
            }
        }
    }

    /// Drops the values nothing uses: the operands of what is folded, and
    /// what was made of an expression before a part of it did not lower.
    fn sweep(&mut self) {
        let mut used = vec![false; self.values.0.len()];
        self.roots(|root| used[root.index()] = true);
        let values = &mut self.values.0;
        // Each stands after those it is made of.
        for place in (0..values.len()).rev() {
            if used[place] {
                values[place]
                    .op
                    .operands(|operand| used[operand.index()] = true);
            }
        }
        // An unused one's place is never asked for.
        let mut kept = 0;
        let places: Vec<ValueId> = (used.iter())
            .map(|&used| {
                let place = ValueId::new(kept);
                kept += usize::from(used);
                place
            })
            .collect();
        let mut used = used.into_iter();
        values.retain(|_| used.next() == Some(true));
        let renamed = |value: &mut ValueId| *value = places[value.index()];
        for value in values {
            value.op.operands(renamed);
        }
        self.roots(renamed);
    }

    /// Gives `f` each value a node or a connection uses.
    fn roots(&mut self, mut f: impl FnMut(&mut ValueId)) {
        for node in &mut self.nodes {
            node.kind.values(&mut f);
        }
        for connection in self.instances.iter_mut().flat_map(|it| &mut it.connections) {
            if let Link::In(value) = &mut connection.link {
                f(value);
            }
        }
    }

    /// What stands for the arms `scopes` of a generate construct, any of
    /// which may be built.
    fn undecided(&mut self, at: At, file: FileId, scopes: &[ScopeId]) {
        let hir = &self.modules.elaboration.design()[file];
        let mut found = Gathered::default();
        found.unsure = true;
        found.reach(true);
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
            let (why, source) = (Why::Undecided, self.source(at, file, span));
            let kind = NodeKind::Opaque(Stopped { why, source });
            self.node(kind, (What::Generate, Driver::Other), at, file, span, found);
        }
    }
}

fn width(target: &Target) -> u64 {
    target.iter().map(|(_, bits)| bits.end - bits.start).sum()
}

/// How many instances an array of `dims` has, one if none.
fn size(dims: &[(i64, i64)]) -> Option<u64> {
    (dims.iter()).try_fold(1u64, |size, &(left, right)| {
        size.checked_mul(left.abs_diff(right).checked_add(1)?)
    })
}

/// What an array of type `ty` gives each instance of an array of `dims`: its
/// element, where it has as many.
fn element<'t>(mut ty: &'t Ty, dims: &[(i64, i64)]) -> Option<&'t Ty> {
    for (left, right) in dims {
        match ty {
            Ty::Array(array) if array.left.abs_diff(array.right) == left.abs_diff(*right) => {
                ty = &array.element;
            }
            _ => return None,
        }
    }
    Some(ty)
}

/// Whether a value of type `a` has its bits where one of type `b`, as wide,
/// has them.
fn alike(a: &Ty, b: &Ty) -> bool {
    a.packed().is_some() && b.packed().is_some() || a.equivalent(b)
}

/// The bits a variable of type `ty` has from `low` up that a member of a
/// struct is declared with a value for, lowest first and apart; `None` where
/// it has no fixed size.
fn valued(ty: &Ty, low: u64, found: &mut Vec<Range<u64>>) -> Option<()> {
    match ty {
        Ty::Array(array) if ty.holds_initial() => {
            let element = fixed(&array.element)?;
            for place in 0..=array.left.abs_diff(array.right) {
                valued(&array.element, low + place * element, found)?;
            }
        }
        Ty::Struct(of) if !of.union => {
            let mut low = low;
            for member in &of.members {
                let end = low + fixed(&member.ty)?;
                match (&member.initial, found.last_mut()) {
                    (None, _) => valued(&member.ty, low, found)?,
                    (Some(_), Some(last)) if last.end == low => last.end = end,
                    (Some(_), _) => found.push(low..end),
                }
                low = end;
            }
        }
        _ => {}
    }
    Some(())
}

/// The bits of each of `signals` that something besides an initial value
/// writes, or may write, lowest first.
pub(crate) fn written(
    signals: impl Iterator<Item = SignalId>,
    nodes: &[Node],
    instances: &[Instance],
) -> FxHashMap<SignalId, Vec<Range<u64>>> {
    let mut written: FxHashMap<_, Vec<_>> = signals.map(|it| (it, Vec::new())).collect();
    let nodes = nodes.iter().filter(|it| it.what != What::Initial);
    let connections = instances.iter().flat_map(|it| &it.connections);
    let writes = (nodes.map(|it| &it.uses))
        .chain(connections.map(|it| &it.uses))
        .flat_map(|uses| &uses.writes);
    for part in writes {
        if let Some(written) = written.get_mut(&part.signal) {
            written.push(part.bits.range());
        }
    }
    for written in written.values_mut() {
        written.sort_unstable_by_key(|bits| bits.start);
    }
    written
}

/// `bits` without what `others` hold of them, both lowest first.
pub(crate) fn without(bits: &[Range<u64>], others: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut left = Vec::new();
    let mut others = others.iter().peekable();
    for bits in bits {
        let mut low = bits.start;
        while low < bits.end {
            match others.peek() {
                Some(other) if other.end <= low => {
                    others.next();
                }
                Some(other) if other.start < bits.end => {
                    if low < other.start {
                        left.push(low..other.start);
                    }
                    low = other.end;
                }
                _ => {
                    left.push(low..bits.end);
                    low = bits.end;
                }
            }
        }
    }
    left
}

/// `value` given to each instance of an array of `dims`, or to the one there
/// is; `None` where how many there are is not known.
fn repeat(values: &mut Values, value: ValueId, dims: Option<&[(i64, i64)]>) -> Option<ValueId> {
    let count = usize::try_from(size(dims?)?).ok()?;
    let source = values.0[value.index()].source;
    Some(values.concat(vec![value; count], source))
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

/// Where the instance or the gate `symbol` stands.
fn extent(design: &Design, symbol: SymbolRef) -> Span {
    let declared = design.symbol(symbol);
    match &declared.kind {
        SymbolKind::Instance(instance) => instance.extent,
        _ => declared.name.span,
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

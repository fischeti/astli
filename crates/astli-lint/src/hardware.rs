//! What the hardware rules read: where the resets and clocks of what the
//! tops build are used and made, its latches, what a sensitivity list leaves
//! out, and the system functions that count bits, found on the word IR.
//!
//! A reset is known by what a register takes as its asynchronous reset, and
//! what an opaque node does with one is not known, so nothing is said of it.

use std::collections::BTreeMap;
use std::ops::Range;

use astli_ir::{
    Binary, Bits, Clocks, Direction, Hazard, InstanceId, Known, Link, Made, Module, Modules, Nets,
    Node, NodeKind, Op, Origin, Part, Reach, RegisterId, Signal, SignalId, Source, ValueId, What,
};
use astli_sema::{
    BodyId, Built, Driver, Elaboration, ExprId, ExprKind, FileId, Hir, Resolution, StmtId,
    StmtKind, SymbolRef, Timing, Ty,
};
use astli_syntax::SyntaxKind::{self, ALWAYS_COMB_KW, ALWAYS_KW};
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::options::{Pattern, either};
use crate::rules::drivers::missing;

/// What the hardware rules read of one file, each finding once however many
/// modules it is built in.
#[derive(Debug, Clone, Default)]
pub(crate) struct Hardware {
    pub resets: Vec<ResetUse>,
    pub clocks: Vec<MadeClock>,
    pub crossings: Vec<Crossed>,
    pub latches: Vec<Latched>,
    pub unlisted: Vec<Unlisted>,
    pub counts: Vec<Count>,
    pub early: Vec<Early>,
}

/// The clocks a project names in a top: each by its name, with the signals
/// that carry it, `u_spi.clk_i`, by their paths from below the top.
pub type NamedClocks = BTreeMap<String, Vec<String>>;

/// What a project says of its clocks, for `clock-crossing`.
pub(crate) struct Said<'a> {
    pub clocks: &'a [(BodyId, NamedClocks)],
    /// The modules, or signals of modules, whose crossings are safe.
    pub safe: &'a [Pattern],
}

/// A use of a reset, or a register that has none.
#[derive(Debug, Clone)]
pub(crate) struct ResetUse {
    pub at: Span,
    /// The first instance it is found in.
    pub path: String,
    pub kind: ResetKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ResetKind {
    /// The signal is an operand of logic.
    Read { reset: Box<str> },
    /// Logic that reads no reset gives one.
    Driven,
    /// The signal enables a register it does not reset.
    Enables { reset: Box<str>, register: Box<str> },
    /// The signal resets a register at its clock's edge.
    Synchronous { reset: Box<str> },
    /// The signal resets a register asynchronously, as every reset does one.
    Asynchronous { reset: Box<str> },
    /// Nothing resets the register asynchronously, nor is a signal known to
    /// at its clock's edge, and it is no memory. It is named where a reset
    /// enables it, as what its process leaves out.
    Missing { register: Option<Box<str>> },
}

/// A clock that is not another one carried on.
#[derive(Debug, Clone)]
pub(crate) struct MadeClock {
    pub at: Span,
    pub path: String,
    pub kind: ClockKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ClockKind {
    /// By an operator, as a gate.
    Logic,
    /// By a choice between signals.
    Mux,
    /// It is what the register or latch holds.
    Register { register: Box<str> },
}

/// A register whose data registers of another clock take unsafely.
#[derive(Debug, Clone)]
pub(crate) struct Crossed {
    pub at: Span,
    /// The path of the register.
    pub register: String,
    /// Its clock, and the one it crosses to.
    pub from: String,
    pub to: String,
    /// The path of the first register that takes it.
    pub into: String,
    /// Where that register is, if it is another place of the same file.
    pub read: Option<Span>,
    /// How many others do.
    pub others: usize,
    pub hazard: Hazard,
}

/// A variable that an `always_comb` or an `always @*` holds in a latch.
#[derive(Debug, Clone)]
pub(crate) struct Latched {
    pub process: StmtId,
    pub variable: SymbolRef,
    /// The type it has where it is first built.
    pub ty: Ty,
    /// The bits held, sorted and apart.
    pub bits: Vec<Range<u64>>,
    /// Whether hardware of its module reads any of them.
    pub read: bool,
}

/// A signal that a process without a clock reads and does not wait for.
#[derive(Debug, Clone)]
pub(crate) struct Unlisted {
    pub process: StmtId,
    pub signal: SymbolRef,
    /// The type it has where it is first built.
    pub ty: Ty,
    /// The bits it does not wait for, sorted and apart.
    pub bits: Vec<Range<u64>>,
}

/// A call of a system function that counts the bits of a signal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Count {
    pub at: Span,
    pub function: Box<str>,
}

/// A variable that an `always_comb` reads before it assigns it.
#[derive(Debug, Clone)]
pub(crate) struct Early {
    /// Where the process reads it; `None` where only a function it calls does.
    pub at: Option<Span>,
    pub process: StmtId,
    pub variable: SymbolRef,
    /// The type it has where it is first built.
    pub ty: Ty,
    /// The bits read, sorted and apart.
    pub bits: Vec<Range<u64>>,
}

/// What the hardware rules read of each file, by its index, in what `built`
/// builds, and each signal that `said`, if a rule asks for crossings, names
/// but no top has. Calls that count bits are those in what `synthesized`
/// builds, if a rule asks for them. Clocks and resets are followed only if
/// `clocked`, and `remote` says whether another file reads a signal.
pub(crate) fn read(
    elaboration: &Elaboration,
    built: &Built,
    synthesized: Option<&Built>,
    clocked: bool,
    said: Option<Said>,
    remote: impl Fn(SymbolRef) -> bool,
) -> (Vec<Hardware>, Vec<String>) {
    let mut found = vec![Hardware::default(); elaboration.design().files().count()];
    let modules = Modules::new(elaboration, built);
    let calls = synthesized.map_or_else(FxHashMap::default, |_| calls(elaboration));
    // A module is dropped once read, unless clocks are followed through it.
    let processes = |module: &Module| {
        let latches = latches(elaboration, module);
        let processes = combinational_processes(module);
        let unlisted = unlisted(elaboration, built, module, &processes);
        let early = early(module, &processes);
        let body = built.frames()[module.frame].body;
        let counts = match synthesized.is_some_and(|it| it.frame_of(body).is_some()) {
            true => counts(&calls, module),
            false => Vec::new(),
        };
        (latches, unlisted, counts, early)
    };
    let (clocks, processes) = match clocked {
        true => {
            let clocks = Clocks::new(&modules);
            let processes = clocks.modules().iter().map(processes).collect();
            (Some(clocks), processes)
        }
        false => (None, modules.each(|module| processes(&module))),
    };
    let mut seen = (
        FxHashSet::default(),
        FxHashSet::default(),
        FxHashSet::default(),
        FxHashSet::default(),
    );
    for (latches, unlisted, counts, early) in processes {
        for (file, latch) in latches {
            if (latch.read || remote(latch.variable))
                && seen.0.insert((file, latch.process, latch.variable))
            {
                found[file.index()].latches.push(latch);
            }
        }
        for (file, signal) in unlisted {
            if seen.1.insert((file, signal.process, signal.signal)) {
                found[file.index()].unlisted.push(signal);
            }
        }
        for (file, count) in counts {
            if seen.2.insert((file, count.at)) {
                found[file.index()].counts.push(count);
            }
        }
        for (file, read) in early {
            if seen.3.insert((file, read.process, read.variable)) {
                found[file.index()].early.push(read);
            }
        }
    }
    let Some(mut clocks) = clocks else {
        return (found, Vec::new());
    };
    let mut names = Vec::new();
    let mut unknown = Vec::new();
    if let Some(said) = &said {
        (names, unknown) = know(&mut clocks, elaboration, built, said);
    }
    let path = &|at: InstanceId| {
        let top = std::iter::successors(Some(at), |&at| clocks.parent(at)).last();
        let top = clocks.module(top.expect("it is its own")).definition;
        let top = &elaboration.design().symbol(top).name.text;
        match clocks.path(at) {
            below if below.is_empty() => top.to_string(),
            below => format!("{top}.{below}"),
        }
    };
    let mut first = vec![None; clocks.modules().len()];
    for at in clocks.instances() {
        first[clocks.module(at).id.index()].get_or_insert(at);
    }
    let mut seen = FxHashSet::default();
    let modules = clocks.modules().iter().zip(first);
    for ((module, first), nets) in modules.zip(clocks.reset_nets()) {
        let Some(first) = first else {
            continue;
        };
        for (source, at, kind) in Resets::new(module, first, &nets).uses() {
            if seen.insert((source.file, source.span, kind.clone())) {
                let (at, path) = (source.span, path(at));
                found[source.file.index()]
                    .resets
                    .push(ResetUse { at, path, kind });
            }
        }
    }
    let mut seen = FxHashSet::default();
    for (module, nets) in clocks.modules().iter().zip(clocks.clock_nets()) {
        for (made, at) in nets.made {
            let (source, kind) = clock(module, made);
            if seen.insert((source.file, source.span, kind.clone())) {
                let (at, path) = (source.span, path(at));
                found[source.file.index()]
                    .clocks
                    .push(MadeClock { at, path, kind });
            }
        }
    }
    if said.is_some() {
        let register = |(at, node): RegisterId| {
            let module = clocks.module(at);
            format!("{}.{}", path(at), held(module, &module.nodes[node]))
        };
        // Each for itself, though of one place in the source: two flops of a
        // library's cell are nothing to each other.
        for crossing in clocks.crossings() {
            let source = |(at, node): RegisterId| clocks.module(at).nodes[node].source;
            let (source, read) = (source(crossing.from), source(crossing.to));
            let [from, to] = (crossing.clocks).map(|it| begins(&clocks, &it, &names, path));
            found[source.file.index()].crossings.push(Crossed {
                at: source.span,
                register: register(crossing.from),
                from,
                to,
                into: register(crossing.to),
                read: (read.file == source.file && read.span != source.span).then_some(read.span),
                others: crossing.registers - 1,
                hazard: crossing.hazard,
            });
        }
    }
    (found, unknown)
}

/// Each variable that a combinational process of `module` holds in latches,
/// with the file of the process.
fn latches(elaboration: &Elaboration, module: &Module) -> Vec<(FileId, Latched)> {
    let mut found: BTreeMap<(FileId, StmtId, SignalId), Vec<Range<u64>>> = BTreeMap::new();
    for node in &module.nodes {
        let (NodeKind::Latch { .. }, What::Process(keyword), Driver::Process(process)) =
            (node.kind, node.what, node.driver)
        else {
            continue;
        };
        let file = node.source.file;
        if !combinational(&elaboration.design()[file], keyword, process) {
            continue;
        }
        let part = &node.uses.writes[0];
        let Some(bits) = range(module, part) else {
            continue;
        };
        let held = found.entry((file, process, part.signal)).or_default();
        held.push(bits);
    }
    if found.is_empty() {
        return Vec::new();
    }
    // What only simulation reads is not built.
    let nodes = (module.nodes.iter()).filter(|node| node.kind != NodeKind::Simulation);
    let connections = module.instances.iter().flat_map(|it| &it.connections);
    let reads: Vec<&Part> = nodes
        .map(|node| &node.uses)
        .chain(connections.map(|it| &it.uses))
        .flat_map(|uses| &uses.reads)
        .collect();
    let latched = |((file, process, signal), mut bits): ((_, _, SignalId), Vec<Range<u64>>)| {
        let read = module.ports.iter().any(|port| port.signal == signal)
            || (reads.iter()).any(|part| {
                part.signal == signal
                    && range(module, part).is_none_or(|read| {
                        (bits.iter()).any(|it| it.start < read.end && read.start < it.end)
                    })
            });
        bits.sort_by_key(|it| it.start);
        bits.dedup_by(|next, last| {
            let touch = next.start <= last.end;
            if touch {
                last.end = last.end.max(next.end);
            }
            touch
        });
        let signal = &module[signal];
        let latch = Latched {
            process,
            variable: signal.declared,
            ty: signal.ty.clone(),
            bits,
            read,
        };
        (file, latch)
    };
    found.into_iter().map(latched).collect()
}

/// The nodes of each process that waits for no edge, by its file, its body
/// and its frame: one in a generate loop is one for each block it is built
/// in.
type Processes<'m> = BTreeMap<(FileId, StmtId, usize), Vec<&'m Node>>;

fn combinational_processes(module: &Module) -> Processes<'_> {
    let mut processes = Processes::new();
    for node in &module.nodes {
        if let (NodeKind::Assign(_) | NodeKind::Latch { .. }, Driver::Process(process)) =
            (node.kind, node.driver)
        {
            let at = (node.source.file, process, node.source.frame);
            processes.entry(at).or_default().push(node);
        }
    }
    processes
}

/// The variables each `always_comb` of `module` reads and then assigns on
/// every path. A read after the assignment is one of the value assigned, so
/// what the hardware reads of the variable itself was read before it. One
/// that some path leaves unassigned is a latch, which is `latches`'s.
fn early(module: &Module, processes: &Processes) -> Vec<(FileId, Early)> {
    let mut found = Vec::new();
    for (&(file, process, _), nodes) in processes {
        if nodes[0].what != What::Process(ALWAYS_COMB_KW) {
            continue;
        }
        let mut assigned: FxHashMap<SignalId, Vec<Range<u64>>> = FxHashMap::default();
        for node in nodes {
            let part = &node.uses.writes[0];
            if let (NodeKind::Assign(_), Some(bits)) = (node.kind, range(module, part)) {
                assigned.entry(part.signal).or_default().push(bits);
            }
        }
        let mut read: BTreeMap<SignalId, Vec<Range<u64>>> = BTreeMap::new();
        for part in nodes.iter().flat_map(|node| &node.uses.reads) {
            let (Some(assigned), Some(bits)) = (assigned.get(&part.signal), range(module, part))
            else {
                continue;
            };
            let rest = missing(vec![bits.clone()], assigned);
            // Which bits an index picks is not known, so all of them must be
            // assigned for the one to be.
            if part.bits != Bits::Some || rest.is_empty() {
                let early = missing(vec![bits], &rest);
                read.entry(part.signal).or_default().extend(early);
            }
        }
        for (signal, bits) in read {
            if bits.is_empty() {
                continue;
            }
            let extent = nodes[0].source.span;
            let within = |source: &Source| source.file == file && extent.contains(source.span);
            let at = (module.values.iter())
                .filter(|value| matches!(value.op, Op::Read { signal: it, .. } if it == signal))
                .map(|value| value.source)
                .filter(within)
                .map(|source| source.span)
                .min_by_key(|span| (span.src_id, span.start));
            let Signal { ty, declared, .. } = &module[signal];
            let early = Early {
                at,
                process,
                variable: *declared,
                ty: ty.clone(),
                bits: missing(bits, &[]),
            };
            found.push((file, early));
        }
    }
    found
}

/// Each signal that a process of `module` reads, does not wait for though
/// it waits for others without a clock, and does not write itself, which
/// `always_comb` does not wait for either.
fn unlisted(
    elaboration: &Elaboration,
    built: &Built,
    module: &Module,
    processes: &Processes,
) -> Vec<(FileId, Unlisted)> {
    let mut found = Vec::new();
    let mut changing = None;
    for (&(file, process, frame), nodes) in processes {
        let StmtKind::Timed {
            timing: Timing::Events(events),
            ..
        } = &elaboration.design()[file][process].kind
        else {
            continue;
        };
        let mut waited: FxHashMap<SymbolRef, Vec<Range<u64>>> = FxHashMap::default();
        for event in events {
            let body = built.frames()[frame].body;
            listen(elaboration, file, body, event.expr, &mut waited);
        }
        let writes = nodes.iter().flat_map(|node| &node.uses.writes);
        for part in writes {
            let bits = waited.entry(module[part.signal].declared).or_default();
            bits.extend(range(module, part));
        }
        let mut read: BTreeMap<SignalId, Vec<Range<u64>>> = BTreeMap::new();
        for part in nodes.iter().flat_map(|node| &node.uses.reads) {
            let Some(bits) = range(module, part) else {
                continue;
            };
            let waited = waited.get(&module[part.signal].declared);
            // Which bits an index picks is not known, so any of them that is
            // waited for may be the one.
            let picked = part.bits == Bits::Some;
            if !(picked && waited.is_some_and(|it| !it.is_empty())) {
                let missed = missing(vec![bits], waited.map_or(&[], Vec::as_slice));
                read.entry(part.signal).or_default().extend(missed);
            }
        }
        for (signal, bits) in read {
            if bits.is_empty() {
                continue;
            }
            let changing = changing.get_or_insert_with(|| changing_signals(module));
            if !changing.contains(&signal) {
                continue;
            }
            let Signal { ty, declared, .. } = &module[signal];
            let unlisted = Unlisted {
                process,
                signal: *declared,
                ty: ty.clone(),
                bits: missing(bits, &[]),
            };
            found.push((file, unlisted));
        }
    }
    found
}

/// Each call in the design of a system function that counts bits, by where it
/// stands.
fn calls(elaboration: &Elaboration) -> FxHashMap<(FileId, Span), &str> {
    let mut calls = FxHashMap::default();
    for (file, hir) in elaboration.design().files() {
        for (_, expr) in hir.exprs() {
            if let ExprKind::Call { callee, .. } = expr.kind
                && let ExprKind::System(name) = &hir[callee].kind
                && matches!(&**name, "$onehot" | "$onehot0" | "$countones")
            {
                calls.insert((file, expr.span), &**name);
            }
        }
    }
    calls
}

/// Those of `calls` that `module` computes, with the file of each: a
/// constant is not, nor what only simulation runs, which has no value.
fn counts(calls: &FxHashMap<(FileId, Span), &str>, module: &Module) -> Vec<(FileId, Count)> {
    let mut found = Vec::new();
    for value in &module.values {
        let Source { file, span, .. } = value.source;
        if !matches!(value.op, Op::Constant(_) | Op::Undef)
            && let Some(&function) = calls.get(&(file, span))
        {
            let function = function.into();
            found.push((file, Count { at: span, function }));
        }
    }
    // One call is many additions.
    found.dedup();
    found
}

/// Adds to `waited` the bits of each signal that `expr`, an event of a list
/// in `body`, names. Of an operation it is those of its operands, though a
/// change of one need not change the result.
fn listen(
    elaboration: &Elaboration,
    file: FileId,
    body: BodyId,
    expr: ExprId,
    waited: &mut FxHashMap<SymbolRef, Vec<Range<u64>>>,
) {
    let hir = &elaboration.design()[file];
    let names = elaboration.names(file);
    // The variable that a select or a struct's member is a part of.
    let mut of = expr;
    loop {
        if let Some(Resolution::Declared(declared)) = names.expr(of) {
            let bits = elaboration.reach(body, expr).unwrap_or(0..u64::MAX);
            for &signal in std::iter::once(&declared).chain(names.arms(of)) {
                waited.entry(signal).or_default().push(bits.clone());
            }
            return;
        }
        of = match hir[of].kind {
            ExprKind::Select { base, index, range } => {
                for at in std::iter::once(index).chain(range.map(|it| it.1)) {
                    listen(elaboration, file, body, at, waited);
                }
                base
            }
            ExprKind::Member { base, .. } => base,
            _ => break,
        };
    }
    hir.expr_children(of, |child| {
        if let astli_sema::Node::Expr(child) = child {
            listen(elaboration, file, body, child, waited);
        }
    });
}

/// The signals of `module` that something gives more than one value: a port
/// it is given, an instance, or logic that is no constant. A table that an
/// `initial` fills is none of them.
fn changing_signals(module: &Module) -> FxHashSet<SignalId> {
    let ports = (module.ports.iter())
        .filter(|port| port.direction != Direction::Output)
        .map(|port| port.signal);
    let logic = module.nodes.iter().filter(|node| match node.kind {
        NodeKind::Assign(value) => !module.is_constant(value),
        NodeKind::Simulation => false,
        _ => true,
    });
    let connections = module.instances.iter().flat_map(|it| &it.connections);
    let written = (logic.map(|node| &node.uses))
        .chain(connections.map(|it| &it.uses))
        .flat_map(|uses| &uses.writes)
        .map(|part| part.signal);
    ports.chain(written).collect()
}

/// Whether the process with the body `process` is an `always_comb` or an
/// `always @*`, which say that they hold nothing.
fn combinational(hir: &Hir, keyword: SyntaxKind, process: StmtId) -> bool {
    match keyword {
        ALWAYS_COMB_KW => true,
        ALWAYS_KW => matches!(
            hir[process].kind,
            StmtKind::Timed {
                timing: Timing::Star,
                ..
            }
        ),
        _ => false,
    }
}

/// The bits `part` may be, or `None` for one of a signal without a width.
fn range(module: &Module, part: &Part) -> Option<Range<u64>> {
    match &part.bits {
        Bits::Range(bits) => Some(bits.clone()),
        Bits::All | Bits::Some => module[part.signal].width().map(|width| 0..width),
    }
}

/// Tells `clocks` what is `said`, and returns the name of each clock it
/// numbers, and each signal named that the top does not have.
fn know(
    clocks: &mut Clocks,
    elaboration: &Elaboration,
    built: &Built,
    said: &Said,
) -> (Vec<String>, Vec<String>) {
    let mut known = Known::default();
    for module in clocks.modules() {
        let name = &elaboration.design().symbol(module.definition).name.text;
        for pattern in said.safe {
            match pattern.split_once('.') {
                None if pattern.matches(name) => {
                    known.modules.insert(module.id);
                }
                Some((of, signal)) if of.matches(name) => {
                    let signals = (0..module.signals.len()).map(SignalId::new);
                    let safe = signals.filter(|&it| signal.matches(&module[it].name));
                    known.signals.extend(safe.map(|it| (module.id, it)));
                }
                _ => {}
            }
        }
    }
    let (mut names, mut unknown) = (Vec::new(), Vec::new());
    for (body, named) in said.clocks.iter().filter(|it| !it.1.is_empty()) {
        // The tree of each top built from it.
        let top = |at: InstanceId| std::iter::successors(Some(at), |&at| clocks.parent(at)).last();
        let within: FxHashMap<String, InstanceId> = (clocks.instances())
            .filter(|&at| {
                let top = clocks.module(top(at).expect("it is its own"));
                built.frame_of(*body) == Some(top.frame)
            })
            .map(|at| (clocks.path(at), at))
            .collect();
        for (name, paths) in named {
            for path in paths {
                // The names of a generate block's signals have a `.` too.
                let mut splits = std::iter::once(("", path.as_str())).chain(
                    path.match_indices('.')
                        .map(|(dot, _)| (&path[..dot], &path[dot + 1..])),
                );
                let signal = splits.find_map(|(instance, signal)| {
                    let at = *within.get(instance)?;
                    let mut signals = clocks.module(at).signals.iter();
                    let signal = signals.position(|it| *it.name == *signal)?;
                    Some((at, SignalId::new(signal)))
                });
                match signal {
                    Some(signal) => _ = known.clocks.insert(signal, names.len()),
                    None => unknown.push(path.clone()),
                }
            }
            names.push(name.clone());
        }
    }
    clocks.known = known;
    (names, unknown)
}

/// The name of a clock: each of `names` it has, or else each signal it
/// begins at.
fn begins(
    clocks: &Clocks,
    reaches: &[Reach],
    names: &[String],
    path: impl Fn(InstanceId) -> String,
) -> String {
    let mut all: Vec<String> = (reaches.iter().filter(|it| !it.selects()))
        .filter_map(|reach| {
            let Origin::Signal {
                instance,
                signal,
                bits,
            } = &reach.origin
            else {
                return None;
            };
            if let Some(clock) = clocks.known.clock(&reach.origin) {
                return Some(format!("`{}`", names[clock]));
            }
            let signal = &clocks.module(*instance)[*signal];
            let bit = match signal.width() {
                Some(1) => String::new(),
                _ => format!("[{}]", bits.start),
            };
            Some(format!("`{}.{}{bit}`", path(*instance), signal.name))
        })
        .collect();
    all.sort();
    all.dedup();
    either(&all, "or")
}

fn clock(module: &Module, made: Made) -> (Source, ClockKind) {
    match made {
        Made::Logic(value) => {
            let kind = match selects(module, value) {
                true => ClockKind::Mux,
                false => ClockKind::Logic,
            };
            (module[value].source, kind)
        }
        Made::Register(node) => {
            let node = &module.nodes[node];
            let register = held(module, node);
            (node.source, ClockKind::Register { register })
        }
    }
}

/// The name of what a register or a latch drives.
fn held(module: &Module, node: &Node) -> Box<str> {
    module[node.uses.writes[0].signal].name.clone()
}

/// Whether `value` is one of several signals, none of them a constant, which
/// would make it a gate.
fn selects(module: &Module, value: ValueId) -> bool {
    match module[value].op {
        Op::Mux {
            ref arms, other, ..
        } => {
            let mut given = arms.iter().map(|arm| arm.then).chain([other]);
            !given.any(|value| constant(module, value))
        }
        Op::Pick { of, .. } => !constant(module, of),
        _ => false,
    }
}

fn constant(module: &Module, value: ValueId) -> bool {
    match &module[value].op {
        Op::Constant(_) | Op::Undef => true,
        Op::Not(of) | Op::Extract { of, .. } => constant(module, *of),
        Op::Concat(parts) => parts.iter().all(|&part| constant(module, part)),
        _ => false,
    }
}

fn operands(op: &Op) -> Vec<ValueId> {
    match op {
        Op::Constant(_) | Op::Undef | Op::Read { .. } => vec![],
        Op::Not(of) | Op::Parity(of) | Op::Extract { of, .. } => vec![*of],
        Op::Binary { lhs, rhs, .. } => vec![*lhs, *rhs],
        Op::Mux { arms, other, .. } => (arms.iter())
            .flat_map(|arm| [arm.select, arm.then])
            .chain([*other])
            .collect(),
        Op::Concat(parts) => parts.clone(),
        Op::Pick { of, at, .. } => vec![*of, *at],
        Op::Put { of, at, with, .. } => vec![*of, *at, *with],
    }
}

/// Where a reset is used, in the first instance it is, and how.
type Use = (Source, InstanceId, ResetKind);

/// The resets of a module, and what its values make of them.
struct Resets<'m> {
    module: &'m Module,
    /// The first instance of it.
    first: InstanceId,
    nets: &'m Nets,
    /// The read of a reset that each value has among its bits, unchanged or
    /// inverted.
    carried: Vec<Option<ValueId>>,
    /// The signals that something in the module reads, or its ports are.
    read: FxHashSet<SignalId>,
}

impl<'m> Resets<'m> {
    fn new(module: &'m Module, first: InstanceId, nets: &'m Nets) -> Resets<'m> {
        let connections = module.instances.iter().flat_map(|it| &it.connections);
        let read = (module.nodes.iter().map(|it| &it.uses))
            .chain(connections.map(|it| &it.uses))
            .flat_map(|uses| &uses.reads)
            .map(|part| part.signal)
            .chain(module.ports.iter().map(|port| port.signal))
            .collect();
        let mut resets = Resets {
            module,
            first,
            nets,
            carried: Vec::with_capacity(module.values.len()),
            read,
        };
        // Each value stands after those it is made of.
        for value in (0..module.values.len()).map(ValueId::new) {
            let carried = resets.carry(value);
            resets.carried.push(carried);
        }
        resets
    }

    fn carry(&self, value: ValueId) -> Option<ValueId> {
        let module = self.module;
        match module[value].op {
            Op::Read { signal, low } => (low..low + module[value].width)
                .all(|bit| self.nets.carries(signal, bit).is_some())
                .then_some(value),
            Op::Not(_) | Op::Extract { .. } | Op::Concat(_) => self.among(value),
            // `rst_ni == 0` tests it.
            Op::Binary {
                op: Binary::Eq | Binary::Ne,
                lhs,
                rhs,
            } => match (constant(module, lhs), constant(module, rhs)) {
                (false, true) if self.alone(lhs) => self.carried[lhs.index()],
                (true, false) if self.alone(rhs) => self.carried[rhs.index()],
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether `node` is no hardware: it writes what nothing reads, by an
    /// `assign`, or a constant at a clock's edge, as a loop leaves its
    /// counter.
    fn idle(&self, node: &Node) -> bool {
        let given = match node.kind {
            NodeKind::Assign(_) => true,
            NodeKind::Reg { data, .. } => constant(self.module, data),
            _ => false,
        };
        given && !(node.uses.writes.iter()).any(|part| self.read.contains(&part.signal))
    }

    /// The first reset among the operands of `value`.
    fn among(&self, value: ValueId) -> Option<ValueId> {
        let operands = operands(&self.module[value].op);
        operands.into_iter().find_map(|of| self.carried[of.index()])
    }

    /// Whether at most one bit of `value` is no constant.
    fn alone(&self, value: ValueId) -> bool {
        match &self.module[value].op {
            Op::Concat(parts) => {
                let mut open = parts.iter().filter(|&&part| !constant(self.module, part));
                open.next().is_none_or(|&part| self.alone(part)) && open.next().is_none()
            }
            _ => self.module[value].width == 1,
        }
    }

    /// The name of the reset that `read` reads, and where it is one.
    fn reset(&self, read: ValueId) -> (Box<str>, InstanceId) {
        let Op::Read { signal, low } = self.module[read].op else {
            unreachable!("only a read is a reset");
        };
        let at = self.nets.carries(signal, low).expect("it is a reset");
        (self.module[signal].name.clone(), at)
    }

    /// Each use of a reset but as the reset of a latch, each made by logic,
    /// and each register without one.
    fn uses(&self) -> Vec<Use> {
        let mut judged = self.unread();
        let mut found = self.registers(&mut judged);
        self.logic(&judged, &mut found);
        found
    }

    /// Each register that a reset resets or enables, or that has none. What
    /// makes it do so is judged, and is no other use of it.
    fn registers(&self, judged: &mut [bool]) -> Vec<Use> {
        let module = self.module;
        let mut found = Vec::new();
        for node in module.nodes.iter().filter(|node| !self.idle(node)) {
            if let NodeKind::Reg {
                reset: Some(reset), ..
            } = node.kind
                && let Some(read) = self.carried[reset.signal.index()]
            {
                let (reset, at) = self.reset(read);
                found.push((node.source, at, ResetKind::Asynchronous { reset }));
            }
            let (enable, data, register) = match node.kind {
                NodeKind::Reg { enable, data, .. } => (enable, data, true),
                NodeKind::Latch { enable, data } => (Some(enable), data, false),
                _ => continue,
            };
            let given = self.resetting(data, judged).or_else(|| {
                let enable = enable.filter(|_| constant(module, data))?;
                self.carried[enable.index()]
            });
            if let Some(read) = given {
                if let Some(enable) = enable {
                    self.enabling(enable, judged);
                }
                if register {
                    let (reset, at) = self.reset(read);
                    found.push((node.source, at, ResetKind::Synchronous { reset }));
                }
            } else if register {
                let by = enable.and_then(|enable| match module[enable].op {
                    Op::Binary {
                        op: Binary::And, ..
                    } => self.among(enable),
                    _ => self.carried[enable.index()],
                });
                if matches!(node.kind, NodeKind::Reg { reset: None, .. })
                    && !self.memory(node, data)
                {
                    let register = by.map(|_| held(module, node));
                    found.push((node.source, self.first, ResetKind::Missing { register }));
                }
                if let (Some(enable), Some(read)) = (enable, by) {
                    judged[enable.index()] = true;
                    let register = held(module, node);
                    let (reset, at) = self.reset(read);
                    found.push((node.source, at, ResetKind::Enables { reset, register }));
                }
            }
        }
        found
    }

    /// Whether `node` is a memory, which has no reset to take: it is given
    /// `data`, what it holds but where an index picks.
    fn memory(&self, node: &Node, data: ValueId) -> bool {
        let module = self.module;
        let held = node.uses.writes[0].signal;
        let mut seen = FxHashSet::default();
        let mut open = vec![data];
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            match module[value].op {
                Op::Put { of, .. } => match module[of].op {
                    Op::Read { signal, .. } if signal == held => return true,
                    _ => open.push(of),
                },
                Op::Mux {
                    ref arms, other, ..
                } => {
                    open.extend(arms.iter().map(|arm| arm.then));
                    open.push(other);
                }
                Op::Extract { of, .. } => open.push(of),
                Op::Concat(ref parts) => open.extend(parts),
                _ => {}
            }
        }
        false
    }

    /// Each operation not `judged` that reads a reset or makes one.
    fn logic(&self, judged: &[bool], found: &mut Vec<Use>) {
        let module = self.module;
        for value in (0..module.values.len()).map(ValueId::new) {
            let copies = matches!(
                module[value].op,
                Op::Not(_) | Op::Extract { .. } | Op::Concat(_)
            );
            if copies || judged[value.index()] || self.carried[value.index()].is_some() {
                continue;
            }
            let made = self.nets.made.get(&Made::Logic(value));
            // A reset may be chosen, as for a scan test, while nothing
            // depends on it.
            if made.is_some() && selects(module, value) {
                continue;
            }
            if let Some(read) = self.among(value) {
                let (reset, at) = self.reset(read);
                found.push((module[read].source, at, ResetKind::Read { reset }));
            } else if let Some(&at) = made {
                found.push((module[value].source, at, ResetKind::Driven));
            }
        }
    }

    /// Which values only what is idle is computed from, as
    /// `assign unused = ^{cfg_i, rst_ni};` marks its operands used.
    fn unread(&self) -> Vec<bool> {
        let module = self.module;
        let mut open = Vec::new();
        for node in module.nodes.iter().filter(|node| !self.idle(node)) {
            match node.kind {
                NodeKind::Assign(value) => open.push(value),
                NodeKind::Reg {
                    clock,
                    enable,
                    data,
                    reset,
                    ..
                } => {
                    open.extend([clock, data]);
                    open.extend(enable);
                    open.extend(reset.iter().flat_map(|it| [it.signal, it.value]));
                }
                NodeKind::Latch { enable, data } => open.extend([enable, data]),
                NodeKind::Opaque(_) | NodeKind::Simulation => {}
            }
        }
        let connections = module.instances.iter().flat_map(|it| &it.connections);
        open.extend(connections.filter_map(|it| match it.link {
            Link::In(value) => Some(value),
            _ => None,
        }));
        let mut unread = vec![true; module.values.len()];
        while let Some(value) = open.pop() {
            if std::mem::replace(&mut unread[value.index()], false) {
                open.extend(operands(&module[value].op));
            }
        }
        unread
    }

    /// The reset that gives `data` a constant, and marks the choices it does
    /// so by as judged.
    fn resetting(&self, data: ValueId, judged: &mut [bool]) -> Option<ValueId> {
        let mut found = None;
        let mut seen = FxHashSet::default();
        let mut open = vec![data];
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            match self.module[value].op {
                Op::Mux {
                    ref arms, other, ..
                } => {
                    for (at, arm) in arms.iter().enumerate() {
                        let last = at + 1 == arms.len();
                        let gives =
                            constant(self.module, arm.then) || last && constant(self.module, other);
                        if let Some(read) = self.carried[arm.select.index()].filter(|_| gives) {
                            judged[value.index()] = true;
                            found = Some(read);
                        }
                        open.push(arm.then);
                    }
                    open.push(other);
                }
                Op::Extract { of, .. } => open.push(of),
                Op::Concat(ref parts) => open.extend(parts),
                _ => {}
            }
        }
        found
    }

    /// Marks as judged what `enable` makes of the reset that also gives the
    /// data, as a register that is being reset is loaded.
    fn enabling(&self, enable: ValueId, judged: &mut [bool]) {
        let mut open = vec![enable];
        while let Some(value) = open.pop() {
            let chooses = matches!(
                self.module[value].op,
                Op::Mux { .. }
                    | Op::Binary {
                        op: Binary::And | Binary::Or,
                        ..
                    }
            );
            if chooses && !std::mem::replace(&mut judged[value.index()], true) {
                open.extend(operands(&self.module[value].op));
            }
        }
    }
}

//! What a driver reads and writes, as signals of the module it stands in,
//! from the accesses of the file it is written in.

use std::collections::BTreeMap;
use std::ops::Range;

use astli_sema::{
    Access, Driver, Elaboration, ExprId, ExprKind, FileId, Hir, Node, Resolution, ScopeKind,
    SymbolKind, SymbolRef, Timing, Write, accesses,
};
use astli_syntax::spelled_name;
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::scopes::{At, Named, Scopes};
use crate::{Bits, Part, SignalId, Uses};

/// The accesses of a file, by what makes them.
pub(crate) struct Accesses {
    by_driver: FxHashMap<Driver, Vec<Access>>,
}

impl Accesses {
    pub fn new(elaboration: &Elaboration, file: FileId) -> Accesses {
        let mut by_driver: FxHashMap<Driver, Vec<Access>> = FxHashMap::default();
        for access in accesses(elaboration.design(), file, elaboration.names(file)) {
            by_driver.entry(access.driver).or_default().push(access);
        }
        Accesses { by_driver }
    }

    pub(crate) fn of(&self, driver: Driver) -> &[Access] {
        self.by_driver.get(&driver).map_or(&[], Vec::as_slice)
    }
}

/// The parts of one signal used one way, as they are found.
#[derive(Default)]
struct Found {
    /// Each kind of part, and whether some use of it is certain.
    all: Option<bool>,
    ranges: Vec<(Range<u64>, bool)>,
    some: Option<bool>,
}

/// Uses as they are found, in any order.
#[derive(Default)]
pub(crate) struct Gathered {
    reads: BTreeMap<SignalId, Found>,
    writes: BTreeMap<SignalId, Found>,
    beyond: bool,
    writes_beyond: bool,
    /// Whether nothing of it is certain, as in code that may not be built.
    pub unsure: bool,
    /// Whether what is written is a part of what is named, as what each
    /// element of an array of instances drives.
    pub partial: bool,
    /// The subroutines, properties and `let`s followed, and from where.
    entered: FxHashSet<(Option<At>, SymbolRef)>,
}

impl Gathered {
    pub fn read(&mut self, signal: SignalId, bits: Bits, certain: bool) {
        self.reads
            .entry(signal)
            .or_default()
            .add(bits, certain && !self.unsure);
    }

    pub fn write(&mut self, signal: SignalId, bits: Bits, certain: bool) {
        let bits = if self.partial { Bits::Some } else { bits };
        self.writes
            .entry(signal)
            .or_default()
            .add(bits, certain && !self.unsure);
    }

    /// It names what is no signal of the module.
    pub fn reach(&mut self, writes: bool) {
        self.beyond = true;
        self.writes_beyond |= writes;
    }

    pub fn writes(&self) -> bool {
        !self.writes.is_empty()
    }

    pub fn finish(self, scopes: &Scopes) -> Uses {
        let parts = |found: BTreeMap<SignalId, Found>| {
            (found.into_iter())
                .flat_map(|(signal, found)| {
                    let width = scopes.signals[signal.index()].width();
                    (found.finish(width).into_iter()).map(move |(bits, certain)| Part {
                        signal,
                        bits,
                        certain,
                    })
                })
                .collect()
        };
        Uses {
            reads: parts(self.reads),
            writes: parts(self.writes),
            beyond: self.beyond,
            writes_beyond: self.writes_beyond,
        }
    }
}

impl Found {
    fn add(&mut self, bits: Bits, certain: bool) {
        let any = |held: &mut Option<bool>| *held = Some(held.unwrap_or(false) || certain);
        match bits {
            Bits::All => any(&mut self.all),
            Bits::Some => any(&mut self.some),
            Bits::Range(range) => self.ranges.push((range, certain)),
        }
    }

    /// The parts, those that touch joined, of a signal `width` bits wide.
    fn finish(mut self, width: Option<u64>) -> Vec<(Bits, bool)> {
        // What is sure to be all of it leaves nothing more to say.
        if self.all == Some(true) {
            return vec![(Bits::All, true)];
        }
        self.ranges
            .sort_by_key(|(range, _)| (range.start, range.end));
        let mut joined: Vec<(Range<u64>, bool)> = Vec::new();
        for (range, certain) in self.ranges {
            match joined.last_mut() {
                Some((last, sure)) if range.start <= last.end && *sure == certain => {
                    last.end = last.end.max(range.end);
                }
                _ => joined.push((range, certain)),
            }
        }
        let mut parts: Vec<(Bits, bool)> = (self.all.into_iter())
            .map(|certain| (Bits::All, certain))
            .collect();
        parts.extend((joined.into_iter()).map(|(range, certain)| {
            match range.start == 0 && Some(range.end) == width {
                true => (Bits::All, certain),
                false => (Bits::Range(range), certain),
            }
        }));
        if let [.., (Bits::All, true)] = parts[..] {
            return vec![(Bits::All, true)];
        }
        parts.extend(self.some.map(|certain| (Bits::Some, certain)));
        parts
    }
}

/// Which of a driver's accesses to take: those at these spans, or all.
pub(crate) type Only<'a> = Option<&'a FxHashSet<Span>>;

impl Scopes<'_> {
    /// Adds to `into` what `driver` of `file` reads and writes as seen from
    /// `at`, `None` being outside the module, and what each subroutine it
    /// calls does.
    pub fn gather(
        &self,
        at: Option<At>,
        file: FileId,
        driver: Driver,
        only: Only,
        into: &mut Gathered,
    ) {
        for access in self.modules.accesses(file).of(driver) {
            if only.is_none_or(|only| only.contains(&access.at)) {
                self.access(at, file, access, into);
            }
        }
    }

    /// Where `driver`, standing in `frame`, first writes some of the `bits`
    /// of `signal`, and the scope it does so from.
    pub fn written(
        &self,
        (frame, file, driver): (usize, FileId, Driver),
        signal: SignalId,
        bits: &Range<u64>,
    ) -> Option<(At, Span)> {
        let written = Part {
            signal,
            bits: Bits::Range(bits.clone()),
            certain: true,
        };
        let mut found = (self.inside())
            .filter(|&at| self.all[at].frame == frame)
            .flat_map(|at| {
                let accesses = self.modules.accesses(file).of(driver).iter();
                accesses.map(move |access| (at, access))
            });
        found.find_map(|(at, access)| {
            let mut uses = Gathered::default();
            self.access(Some(at), file, access, &mut uses);
            let writes = uses.finish(self).writes;
            (writes.iter().any(|part| part.overlaps(&written))).then_some((at, access.at))
        })
    }

    fn access(&self, at: Option<At>, file: FileId, access: &Access, into: &mut Gathered) {
        let design = self.elaboration.design();
        let symbol = access.symbol;
        let declared = design.symbol(symbol);
        // A method may do anything to what its object reaches.
        let method = access.write == Some(Write::Argument) && !access.certain;
        match &declared.kind {
            SymbolKind::Net(_) | SymbolKind::Variable(_) => {}
            SymbolKind::Subroutine { .. } => {
                let at = at.and_then(|at| self.declaring(at, symbol));
                if into.entered.insert((at, symbol)) {
                    self.gather(
                        at,
                        symbol.file,
                        Driver::Subroutine(symbol.symbol),
                        None,
                        into,
                    );
                }
                return;
            }
            SymbolKind::Property { spec, .. } => {
                let mut names = FxHashSet::default();
                let hir = &design[symbol.file];
                if let Some(clock) = &spec.clock {
                    timing_names(hir, clock, &mut names);
                }
                for expr in spec.disable.into_iter().chain([spec.property]) {
                    names_below(hir, expr, &mut names);
                }
                return self.substituted(at, symbol, &names, into);
            }
            SymbolKind::Let { expr, .. } => {
                let mut names = FxHashSet::default();
                names_below(&design[symbol.file], *expr, &mut names);
                return self.substituted(at, symbol, &names, into);
            }
            // As a whole an instance is a handle, through which anything of
            // it can be reached.
            SymbolKind::Instance(_) => {
                if access.whole || method {
                    into.reach(true);
                }
                return self.unresolved(at, file, access, into);
            }
            SymbolKind::Block(_) => return self.unresolved(at, file, access, into),
            SymbolKind::Port(_) if self.elaboration.interface_port(symbol).is_some() => {
                if access.whole || method {
                    into.reach(true);
                }
                return self.unresolved(at, file, access, into);
            }
            SymbolKind::Port(_) => {}
            SymbolKind::Clocking(_) => {
                into.reach(true);
                return;
            }
            _ => return,
        }
        let named = access
            .base
            .map(|base| at.and_then(|at| self.name(at, file, base)));
        let signal = match &named {
            Some(Some(Named::One(scope))) => self.signal_of(*scope, symbol),
            Some(_) => None,
            None => at
                .and_then(|at| self.declaring(at, symbol))
                .and_then(|at| self.signal_of(at, symbol)),
        };
        let (Some(at), Some(signal)) = (at, signal) else {
            let local = matches!(
                design[symbol.file][declared.scope].kind,
                ScopeKind::Subroutine
                    | ScopeKind::Block
                    | ScopeKind::Loop
                    | ScopeKind::Property
                    | ScopeKind::Match
            );
            let beyond = match &named {
                // A block's name shared by the arms of its construct names
                // each arm's, and this one is not built.
                Some(Some(Named::One(scope))) => self.place(*scope).1 == declared.scope,
                _ if local => method,
                // What a block that is not built declares is its own.
                None if design[symbol.file][declared.scope].kind == ScopeKind::Generate => false,
                _ => true,
            };
            if beyond {
                into.reach(access.write.is_some());
            }
            return;
        };
        self.record(at, file, access, signal, access.whole, into);
    }

    /// What `access`, to an interface or a block, uses of it, where only the
    /// body says what the member it names is: a generic interface port's.
    /// Any other member is an access of its own.
    fn unresolved(&self, at: Option<At>, file: FileId, access: &Access, into: &mut Gathered) {
        let (Some(at), Some(mut expr)) = (at, access.place) else {
            if access.place.is_some() {
                into.reach(access.write.is_some());
            }
            return;
        };
        let hir = &self.elaboration.design()[file];
        let names = self.elaboration.names(file);
        loop {
            match &hir[expr].kind {
                ExprKind::Select { base, .. } => expr = *base,
                ExprKind::Member { base, name } => {
                    if let Some(Resolution::Declared(_)) = names.expr(expr) {
                        return;
                    }
                    if let Some(Named::One(scope)) = self.name(at, file, *base) {
                        // An interface in an interface, or a modport.
                        if self.name(at, file, expr).is_some() {
                            return;
                        }
                        match self.signal_named(scope, &spelled_name(&name.text)) {
                            Some(signal) => {
                                let whole = access.place == Some(expr);
                                self.record(at, file, access, signal, whole, into);
                            }
                            None => into.reach(access.write.is_some()),
                        }
                        return;
                    }
                    expr = *base;
                }
                // Nothing of the module's: a name into another module, or
                // one no declaration has.
                _ => {
                    into.reach(access.write.is_some());
                    return;
                }
            }
        }
    }

    fn record(
        &self,
        at: At,
        file: FileId,
        access: &Access,
        signal: SignalId,
        whole: bool,
        into: &mut Gathered,
    ) {
        let bits = || match access.place {
            _ if whole => Bits::All,
            // A `bind`'s connections are written in a file that is not the
            // body's, so nothing there is evaluated in it.
            Some(place) if self.place(at).0 == file => {
                match self.elaboration.reach(self.place(at).2, place) {
                    Some(range) => Bits::Range(range),
                    None => Bits::Some,
                }
            }
            _ => Bits::Some,
        };
        if access.read {
            into.read(signal, bits(), access.certain);
        }
        if access.write.is_some() {
            into.write(signal, bits(), access.certain);
        }
    }

    /// Adds what the declaration `symbol`, a property or a `let`, reads by
    /// the `names` in it, which stand where it is used.
    fn substituted(
        &self,
        at: Option<At>,
        symbol: SymbolRef,
        names: &FxHashSet<Span>,
        into: &mut Gathered,
    ) {
        let at = at.and_then(|at| self.declaring(at, symbol));
        if into.entered.insert((at, symbol)) {
            self.gather(at, symbol.file, Driver::Other, Some(names), into);
        }
    }
}

fn timing_names(hir: &Hir, timing: &Timing, found: &mut FxHashSet<Span>) {
    let (exprs, events) = match timing {
        Timing::Delay(_, exprs) => (&exprs[..], &[][..]),
        Timing::Star => return,
        Timing::Events(events) => (&[][..], &events[..]),
        Timing::Repeat(count, events) => (std::slice::from_ref(count), &events[..]),
    };
    let events = events
        .iter()
        .flat_map(|it| [Some(it.expr), it.iff])
        .flatten();
    for expr in exprs.iter().copied().chain(events) {
        names_below(hir, expr, found);
    }
}

/// The spans an access to each name below `node` stands at.
pub(crate) fn names_within(hir: &Hir, node: Node, found: &mut FxHashSet<Span>) {
    match node {
        Node::Expr(expr) => names_below(hir, expr, found),
        Node::Stmt(stmt) => hir.stmt_children(stmt, |node| names_within(hir, node, found)),
    }
}

/// The spans an access to each name below `expr` stands at.
pub(crate) fn names_below(hir: &Hir, expr: ExprId, found: &mut FxHashSet<Span>) {
    match &hir[expr].kind {
        ExprKind::Name(_) | ExprKind::Scoped { .. } | ExprKind::Loose(_) => {
            found.insert(hir[expr].span);
        }
        ExprKind::Member { name, .. } => {
            found.insert(name.span);
        }
        _ => {}
    }
    hir.expr_children(expr, |child| {
        if let Node::Expr(child) = child {
            names_below(hir, child, found);
        }
    });
}

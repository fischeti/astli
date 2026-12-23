//! Lowers a process to what drives each signal it writes, by running it
//! symbolically: a branch runs each of its arms from one state and joins
//! what they leave, and what a variable holds at the end is its data.
//!
//! Whatever has no exact lowering gives `None`, for the whole process, and
//! the values made on the way are the caller's to drop.

use std::ops::Range;

use astli_sema::typed::{self, Event, ExprId, ExprKind, StmtId, StmtKind, Timing, TypedBody};
use astli_sema::{self as sema, Bit, Driver, Hir, SymbolKind, Ty, Walked};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::FxHashSet;

use crate::build::Values;
use crate::expr::{Exprs, fixed};
use crate::held::{Branch, Held, Pin, Seen, Start, Track, When, cut, split};
use crate::scopes::{At, Scopes};
use crate::uses::{Gathered, names_within};
use crate::{Binary, Edge, NodeKind, Op, Reset, SignalId, Source, ValueId};

/// What a process is as hardware.
pub(crate) struct Lowered {
    /// What drives each part it writes.
    pub drives: Vec<(NodeKind, SignalId, Range<u64>)>,
    /// What only simulation runs of it, and what that reads.
    pub left_out: Vec<(Span, Gathered)>,
}

pub(crate) struct Process<'b> {
    pub scopes: &'b Scopes<'b>,
    pub at: At,
    pub typed: &'b TypedBody,
    pub walked: &'b Walked<'b>,
    pub values: &'b mut Values,
    hir: &'b Hir,
    process: &'b typed::Process,
    held: Held,
    left_out: Vec<(Span, Gathered)>,
}

impl<'b> Process<'b> {
    pub fn new(
        scopes: &'b Scopes<'b>,
        at: At,
        typed: &'b TypedBody,
        walked: &'b Walked<'b>,
        values: &'b mut Values,
        process: &'b typed::Process,
    ) -> Process<'b> {
        Process {
            scopes,
            at,
            typed,
            walked,
            values,
            hir: &scopes.elaboration.design()[typed.file()],
            process,
            held: Held::default(),
            left_out: Vec::new(),
        }
    }

    pub fn lower(mut self) -> Option<Lowered> {
        let body = self.process.body;
        let drives = match self.process.kind {
            ALWAYS_COMB_KW | ALWAYS_LATCH_KW => self.combinational(body)?,
            _ => {
                let StmtKind::Timed {
                    timing,
                    body: Some(body),
                } = &self.typed[body].kind
                else {
                    return None;
                };
                match timing {
                    Timing::Star => self.combinational(*body)?,
                    Timing::Events(events) => self.waiting(events, *body)?,
                    Timing::Delay(..) | Timing::Repeat(..) => return None,
                }
            }
        };
        Some(Lowered {
            drives,
            left_out: self.left_out,
        })
    }

    fn source(&self, span: Span) -> Source {
        Source {
            frame: self.typed.frame(),
            file: self.typed.file(),
            span,
        }
    }

    fn whole(&self) -> Source {
        self.source(self.process.extent)
    }

    fn exprs(&mut self) -> Exprs<'_> {
        Exprs {
            scopes: self.scopes,
            at: self.at,
            typed: self.typed,
            walked: self.walked,
            values: self.values,
            held: Some(&self.held),
        }
    }

    // ---------------------------------------------- what the process waits for

    /// What the process, run once from a state that is not known, writes.
    fn run(
        &mut self,
        body: StmtId,
        pin: Option<Pin>,
        barred: &[SignalId],
    ) -> Option<Vec<(SignalId, Track)>> {
        self.held = Held::new(pin, barred.to_vec());
        self.stmt(body)?;
        // A level tested must be one the process does not change itself.
        if pin.is_some() && !self.held.tested() {
            return None;
        }
        let source = self.whole();
        let written = std::mem::take(&mut self.held).finish(self.values, source);
        let kept = |signal: SignalId| {
            barred.contains(&signal) || pin.is_some_and(|pin| pin.signal == signal)
        };
        (!written.iter().any(|&(signal, _)| kept(signal))).then_some(written)
    }

    /// One that waits for no edge: what it leaves alone on some path is a
    /// latch.
    fn combinational(&mut self, body: StmtId) -> Option<Vec<(NodeKind, SignalId, Range<u64>)>> {
        let written = self.run(body, None, &[])?;
        let mut drives = Vec::new();
        for (signal, track) in written {
            for piece in track {
                let kind = match piece.when {
                    When::Always => NodeKind::Assign(piece.value),
                    When::If(enable) => NodeKind::Latch {
                        enable,
                        data: piece.value,
                    },
                };
                drives.push((kind, signal, piece.bits));
            }
        }
        Some(drives)
    }

    /// One that waits for `events`: any of them without an edge, or an edge
    /// of a clock, and of an asynchronous reset.
    fn waiting(
        &mut self,
        events: &[Event],
        body: StmtId,
    ) -> Option<Vec<(NodeKind, SignalId, Range<u64>)>> {
        if events.iter().any(|event| event.iff.is_some()) {
            return None;
        }
        if events.iter().all(|event| event.edge.is_none()) {
            // What a list leaves out is read all the same, as synthesis has
            // it. A named event is no value.
            let mut each = events.iter().map(|it| fixed(&self.typed[it.expr].ty));
            return match each.all(|width| width.is_some()) {
                true => self.combinational(body),
                false => None,
            };
        }
        let edges = (events.iter())
            .map(|event| {
                let edge = match event.edge? {
                    POSEDGE_KW => Edge::Pos,
                    NEGEDGE_KW => Edge::Neg,
                    _ => return None,
                };
                // An edge is one of the lowest bit.
                let value = self.exprs().value(event.expr)?;
                let source = self.whole();
                Some((edge, self.values.extract(value, 0, 1, source)))
            })
            .collect::<Option<Vec<_>>>()?;
        match edges[..] {
            [(edge, clock)] => {
                let written = self.run(body, None, &[])?;
                Some(registers(written, edge, clock))
            }
            // The clock is the one the process does not read.
            [one, other] => {
                let first = self.resettable(one, other, body);
                first.or_else(|| {
                    self.left_out.clear();
                    self.resettable(other, one, body)
                })
            }
            _ => None,
        }
    }

    /// One that waits for an edge of a clock and one of an asynchronous
    /// reset, run for each level of the reset: at the one its edge leads to
    /// each register it writes must be given a constant.
    fn resettable(
        &mut self,
        (edge, clock): (Edge, ValueId),
        (reset_edge, reset): (Edge, ValueId),
        body: StmtId,
    ) -> Option<Vec<(NodeKind, SignalId, Range<u64>)>> {
        let source = self.whole();
        let &Op::Read { signal, low: bit } = &self.values.0[reset.index()].op else {
            return None;
        };
        let mut barred = Vec::new();
        self.values.reads(clock, |signal, _| barred.push(signal));
        let level = reset_edge == Edge::Pos;
        let mut pin = Pin { signal, bit, level };
        let resets = self.run(body, Some(pin), &barred)?;
        pin.level = !level;
        let loads = self.run(body, Some(pin), &barred)?;
        // While the reset holds, a register it does not write keeps its
        // value.
        let released = match reset_edge {
            Edge::Neg => reset,
            Edge::Pos => self.values.not(reset, source),
        };
        let mut enables = Vec::new();

        let mut drives = Vec::new();
        let mut resets = resets.into_iter().peekable();
        let mut loads = loads.into_iter().peekable();
        while let Some(signal) = [resets.peek(), loads.peek()]
            .into_iter()
            .flatten()
            .map(|(signal, _)| *signal)
            .min()
        {
            let of = |(_, track): (SignalId, Track)| track;
            let given = resets.next_if(|it| it.0 == signal).map_or(vec![], of);
            let loaded = loads.next_if(|it| it.0 == signal).map_or(vec![], of);
            for (bits, given, loaded) in split(&given, &loaded) {
                let width = bits.end - bits.start;
                let value = match given {
                    None => None,
                    Some(piece) if piece.when != When::Always => return None,
                    Some(piece) => {
                        let value = cut(self.values, piece, &bits, source);
                        let mut constant = true;
                        self.values.reads(value, |_, _| constant = false);
                        if !constant {
                            return None;
                        }
                        Some(value)
                    }
                };
                let (enable, data) = match loaded {
                    Some(piece) => {
                        let data = cut(self.values, piece, &bits, source);
                        let enable = match (piece.when, value) {
                            (When::Always, Some(_)) => None,
                            (When::If(enable), Some(_)) => Some(enable),
                            (When::Always, None) => Some(released),
                            (When::If(enable), None) => {
                                let made = enables.iter().find(|(of, _)| *of == enable);
                                Some(match made {
                                    Some(&(_, both)) => both,
                                    None => {
                                        let both = self.values.binary(
                                            Binary::And,
                                            released,
                                            enable,
                                            source,
                                        );
                                        enables.push((enable, both));
                                        both
                                    }
                                })
                            }
                        };
                        (enable, data)
                    }
                    // Written by the reset alone.
                    None => (
                        Some(self.values.filled(false, 1, source)),
                        self.values.undef(width, source),
                    ),
                };
                let kind = NodeKind::Reg {
                    clock,
                    edge,
                    enable,
                    data,
                    reset: value.map(|value| Reset {
                        signal: reset,
                        edge: reset_edge,
                        value,
                    }),
                };
                drives.push((kind, signal, bits));
            }
        }
        Some(drives)
    }

    // -------------------------------------------------------------- statements

    fn stmt(&mut self, stmt: StmtId) -> Option<()> {
        let typed = self.typed;
        let source = self.source(self.hir[typed[stmt].hir].span);
        match &typed[stmt].kind {
            StmtKind::Empty => {}
            StmtKind::Expr(expr) => self.expr(stmt, *expr, source)?,
            StmtKind::Block {
                join: None,
                locals,
                stmts,
            } => {
                for local in locals {
                    self.declare(local, source)?;
                }
                for &stmt in stmts {
                    self.stmt(stmt)?;
                }
                for local in locals {
                    self.held.forget(local.symbol);
                }
            }
            StmtKind::If {
                qualifier,
                locals,
                condition,
                then_branch,
                else_branch,
            } => {
                if !locals.is_empty() {
                    return None;
                }
                let complete = matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW));
                let mut arms = vec![(self.exprs().truth(*condition)?, *then_branch)];
                let mut rest = *else_branch;
                // The qualifier speaks for the whole chain.
                while complete
                    && let Some(other) = rest
                    && let StmtKind::If {
                        qualifier: None,
                        locals,
                        condition,
                        then_branch,
                        else_branch,
                    } = &typed[other].kind
                    && locals.is_empty()
                {
                    arms.push((self.exprs().truth(*condition)?, *then_branch));
                    rest = *else_branch;
                }
                let complete = complete && rest.is_none();
                self.choose(arms, rest, complete, source)?;
            }
            StmtKind::Case { .. } => self.case(stmt, source)?,
            // What synthesis ignores, unless what it runs is seen outside
            // it.
            StmtKind::Assertion { .. } | StmtKind::ConcurrentAssertion { .. } => {
                let node = sema::Node::Stmt(typed[stmt].hir);
                if assigns(self.hir, node) {
                    return None;
                }
                self.leave_out(source.span, &[node])?;
            }
            StmtKind::Block { .. }
            | StmtKind::For { .. }
            | StmtKind::Foreach { .. }
            | StmtKind::Loop { .. }
            | StmtKind::Timed { .. }
            | StmtKind::Wait { .. }
            | StmtKind::Disable(_)
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Trigger(_)
            | StmtKind::ProceduralAssign { .. }
            | StmtKind::Opaque(_) => return None,
        }
        Some(())
    }

    /// Records `nodes`, which stand at `span`, as run by simulation alone;
    /// `None` where they write a signal.
    fn leave_out(&mut self, span: Span, nodes: &[sema::Node]) -> Option<()> {
        let mut names = FxHashSet::default();
        for &node in nodes {
            names_within(self.hir, node, &mut names);
        }
        let mut found = Gathered::default();
        let driver = Driver::Process(self.typed[self.process.body].hir);
        let file = self.typed.file();
        (self.scopes).gather(Some(self.at), file, driver, Some(&names), &mut found);
        if found.writes() {
            return None;
        }
        // Each level of a reset runs what stands outside its branches.
        if self.left_out.iter().all(|&(at, _)| at != span) {
            self.left_out.push((span, found));
        }
        Some(())
    }

    fn declare(&mut self, local: &typed::Data, source: Source) -> Option<()> {
        let SymbolKind::Variable(written) = &self.hir[local.symbol].kind else {
            return None;
        };
        // One that says nothing is static, as a module's processes are,
        // unless the module says otherwise.
        let start = match written.lifetime {
            Some(AUTOMATIC_KW) => start(&local.ty),
            _ => Start::Kept,
        };
        self.held.declare(local.symbol, start);
        let Some(init) = local.init else {
            return Some(());
        };
        // A static one is given it once, before anything runs.
        if written.lifetime != Some(AUTOMATIC_KW) {
            return None;
        }
        let value = self.exprs().value(init)?;
        let bits = 0..self.values.width(value);
        let variable = crate::held::Variable::Local(local.symbol);
        (self.held).write(self.values, variable, Seen::Now, bits, value, source);
        Some(())
    }

    fn expr(&mut self, stmt: StmtId, expr: ExprId, source: Source) -> Option<()> {
        let typed = self.typed;
        match &typed[expr].kind {
            ExprKind::Assign {
                op,
                lhs,
                rhs,
                timing,
            } => {
                match timing {
                    None => {}
                    // Synthesis ignores a delay, and what it writes comes
                    // no later than the process's next run.
                    Some(Timing::Delay(_, delays)) => {
                        let nodes: Vec<_> = (delays.iter())
                            .map(|&it| sema::Node::Expr(typed[it].hir))
                            .collect();
                        let span = self.hir[typed[*delays.first()?].hir].span;
                        self.leave_out(span, &nodes)?;
                    }
                    Some(_) => return None,
                }
                let seen = match op {
                    LT_EQ => Seen::Later,
                    _ => Seen::Now,
                };
                let value = match sema::compound(*op) {
                    None => self.exprs().value(*rhs)?,
                    Some(op) => self.exprs().compound(op, *lhs, *rhs, source)?,
                };
                self.assign(*lhs, seen, value, source)
            }
            ExprKind::Unary { op, operand } | ExprKind::Postfix { op, operand } => {
                let value = self.exprs().step(*op, *operand, source)?;
                self.assign(*operand, Seen::Now, value, source)
            }
            ExprKind::Call { callee, .. } => match &typed[*callee].kind {
                ExprKind::System(name) if ignored(name) => {
                    self.leave_out(source.span, &[sema::Node::Stmt(typed[stmt].hir)])
                }
                _ => None,
            },
            ExprKind::System(name) if ignored(name) => self.leave_out(source.span, &[]),
            _ => None,
        }
    }

    /// Gives `target` the value `value`.
    fn assign(&mut self, target: ExprId, seen: Seen, value: ValueId, source: Source) -> Option<()> {
        let places = self.exprs().places(target)?;
        let mut low = self.values.width(value);
        let wide: u64 = places.iter().map(|(_, bits)| bits.end - bits.start).sum();
        if wide != low {
            return None;
        }
        for (variable, bits) in places {
            // What a block's own variable holds after the process is seen
            // by its next run alone.
            if seen == Seen::Later && matches!(variable, crate::held::Variable::Local(_)) {
                return None;
            }
            let width = bits.end - bits.start;
            low -= width;
            let value = self.values.extract(value, low, width, source);
            (self.held).write(self.values, variable, seen, bits, value, source);
        }
        Some(())
    }

    fn case(&mut self, stmt: StmtId, source: Source) -> Option<()> {
        let typed = self.typed;
        let StmtKind::Case {
            qualifier,
            keyword,
            inside,
            matches: false,
            selector: Some(selector),
            items,
        } = &typed[stmt].kind
        else {
            return None;
        };
        if items.iter().any(|item| !item.locals.is_empty()) {
            return None;
        }
        let tested = self.exprs().value(*selector)?;
        let (mut arms, mut default) = (Vec::new(), None);
        for item in items {
            if item.labels.is_empty() {
                default = Some(item.body);
                continue;
            }
            let mut matched: Option<ValueId> = None;
            for &label in &item.labels {
                let holds = (self.exprs()).label(*keyword, *inside, *selector, tested, label)?;
                matched = Some(match matched {
                    None => holds,
                    Some(matched) => self.values.binary(Binary::Or, matched, holds, source),
                });
            }
            arms.push((matched?, item.body));
        }
        let mut rest = default.flatten();
        let mut complete = default.is_none() && matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW));
        let coverage = (self.scopes.elaboration).coverage(typed.body(), typed[stmt].hir);
        if let Some(coverage) = coverage
            && coverage.unmatched().is_none()
            && !coverage.items().iter().flatten().any(|item| item.partial)
        {
            complete = true;
            // Where no value is left, the last item takes what the others
            // do not.
            let width = typed[*selector].own.packed()?.width;
            let every = 1usize.checked_shl(width) == Some(coverage.len());
            if every && let Some((_, last)) = arms.pop() {
                rest = last;
                complete = false;
            }
        }
        self.choose(arms, rest, complete, source)
    }

    /// Runs the first of `arms` whose condition is 1, or else `rest`, which
    /// is not reached if the arms are `complete`.
    fn choose(
        &mut self,
        arms: Vec<(ValueId, Option<StmtId>)>,
        mut rest: Option<StmtId>,
        mut complete: bool,
        source: Source,
    ) -> Option<()> {
        let mut taken = Vec::new();
        for (condition, body) in arms {
            match self.values.known(condition).map(|bits| bits.bit(0)) {
                Some(Bit::One) => {
                    (rest, complete) = (body, false);
                    break;
                }
                Some(_) => {}
                None => taken.push((condition, body)),
            }
        }
        if taken.is_empty() {
            return rest.map_or(Some(()), |rest| self.stmt(rest));
        }
        let taken = (taken.into_iter())
            .map(|(condition, body)| Some((condition, self.branch(body)?)))
            .collect::<Option<Vec<_>>>()?;
        let rest = self.branch(rest)?;
        (self.held).choose(self.values, &taken, &rest, complete, source);
        Some(())
    }

    fn branch(&mut self, body: Option<StmtId>) -> Option<Branch> {
        self.held.enter();
        if let Some(body) = body {
            self.stmt(body)?;
        }
        Some(self.held.leave())
    }
}

/// A register for each piece written at `edge` of `clock`.
fn registers(
    written: Vec<(SignalId, Track)>,
    edge: Edge,
    clock: ValueId,
) -> Vec<(NodeKind, SignalId, Range<u64>)> {
    let mut drives = Vec::new();
    for (signal, track) in written {
        for piece in track {
            let kind = NodeKind::Reg {
                clock,
                edge,
                enable: match piece.when {
                    When::Always => None,
                    When::If(enable) => Some(enable),
                },
                data: piece.value,
                reset: None,
            };
            drives.push((kind, signal, piece.bits));
        }
    }
    drives
}

/// What an automatic variable of type `ty` holds before it is written.
fn start(ty: &Ty) -> Start {
    fn four_state(ty: &Ty) -> Option<bool> {
        let same = |mut all: Vec<Option<bool>>| {
            let first = all.pop()??;
            all.iter().all(|it| *it == Some(first)).then_some(first)
        };
        match ty {
            Ty::Packed(ty) => Some(ty.four_state),
            Ty::Array(array) => four_state(&array.element),
            Ty::Struct(ty) => same(ty.members.iter().map(|it| four_state(&it.ty)).collect()),
            _ => None,
        }
    }
    match four_state(ty) {
        Some(true) => Start::Undefined,
        Some(false) => Start::Zero,
        // Some of it is either.
        None => Start::Kept,
    }
}

/// Whether the system task `name` does nothing synthesis builds.
fn ignored(name: &str) -> bool {
    let name = name.strip_prefix('$').unwrap_or(name);
    let printed = name.strip_suffix(['b', 'o', 'h']).unwrap_or(name);
    matches!(
        printed,
        "display" | "write" | "strobe" | "monitor" | "fdisplay" | "fwrite" | "fstrobe" | "fmonitor"
    ) || matches!(
        name,
        "info" | "warning" | "error" | "fatal" | "finish" | "stop" | "fflush"
    )
}

/// Whether anything within `node` is an assignment.
fn assigns(hir: &Hir, node: sema::Node) -> bool {
    let mut found = false;
    let mut below = |node| found |= assigns(hir, node);
    match node {
        sema::Node::Stmt(stmt) => hir.stmt_children(stmt, &mut below),
        sema::Node::Expr(expr) => match &hir[expr].kind {
            sema::ExprKind::Assign { .. } => return true,
            sema::ExprKind::Unary { op, .. } | sema::ExprKind::Postfix { op, .. } if steps(*op) => {
                return true;
            }
            _ => hir.expr_children(expr, &mut below),
        },
    }
    found
}

fn steps(op: SyntaxKind) -> bool {
    matches!(op, PLUS_PLUS | MINUS_MINUS)
}

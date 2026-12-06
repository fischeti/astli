//! What a process leaves unassigned: a variable it assigns on some path
//! through it and not on another, and a path that leaves it so. A
//! combinational process keeps the old value there, which synthesis builds
//! as a latch.
//!
//! Where in doubt, a path assigns: a select sema cannot evaluate writes all
//! of its variable, a loop runs its body, a call writes what it may, and a
//! statement sema cannot follow, or one that leaves the path early, writes
//! everything.

use std::ops::Range;

use astli_syntax::SyntaxKind::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::access::system_writes;
use crate::bind;
use crate::design::SymbolRef;
use crate::elab::{BodyId, CaseValue, Elaboration, Walked};
use crate::hir::*;
use crate::resolve::{Names, Resolution};
use crate::value::Value;

/// Bits of a variable that a path through a process leaves unassigned,
/// where another path assigns them.
#[derive(Debug, Clone, PartialEq)]
pub struct Unassigned {
    pub symbol: SymbolRef,
    /// The bits `path` leaves unassigned, as [`Elaboration::reach`] counts
    /// them, lowest first; `None` for all of it, where its type has no
    /// width sema knows.
    pub bits: Option<Vec<Range<u64>>>,
    /// The branches the path takes, in the order it takes them. A
    /// statement it passes without a branch here assigns none of `bits`
    /// whichever way it goes.
    pub path: Vec<Branch>,
    /// Whether the process reads it where a path to the read may not have
    /// assigned what it reads, and so sees the value it keeps. A read of a
    /// part sema cannot place reads all of it.
    pub read_kept: bool,
}

/// One way through a statement that chooses.
#[derive(Debug, Clone, PartialEq)]
pub enum Branch {
    /// An `if`, or an immediate assertion, with its condition true or
    /// false.
    If { stmt: StmtId, taken: bool },
    /// The item of a `case` at an index, `default` among them.
    Item { stmt: StmtId, item: usize },
    /// A `case` with no `default` at a value its selector may take that no
    /// item matches.
    Unmatched { stmt: StmtId, value: CaseValue },
}

impl Elaboration {
    /// The variables `process`, a process's body written in `body`, leaves
    /// unassigned on some path through it and assigns on another, each with
    /// one such path, in the order first assigned. A variable declared in
    /// the process is not one, nor one written only where sema is in doubt:
    /// by a call to an argument whose direction it does not know, in a
    /// `case` whose selector is a constant.
    ///
    /// A `case` with no `default` leaves a path only at a value
    /// [`Coverage::unmatched`](crate::Coverage::unmatched) names, and a
    /// `unique` or `priority` one none, nor does such an `if`, which says a
    /// branch is always taken. An `if` whose condition is a constant takes
    /// only its branch, as the definition's defaults decide.
    pub fn unassigned(&self, body: BodyId, process: StmtId) -> Vec<Unassigned> {
        let file = self.scope(body).0;
        let mut walk = Walk {
            elaboration: self,
            body,
            hir: &self.design()[file],
            names: self.names(file),
            walked: self.walk(body),
            locals: FxHashSet::default(),
            complete: FxHashSet::default(),
            covered: FxHashMap::default(),
            written: Vec::new(),
            decided: false,
        };
        let flow = walk.flow(process);
        let mut found = Vec::new();
        if flow.must.all {
            return found;
        }
        let mut kept = FxHashSet::default();
        walk.held(process, &mut Written::default(), &mut kept);
        for symbol in std::mem::take(&mut walk.written) {
            let hir = &self.design()[symbol.file];
            let declared = &hir[symbol.symbol];
            let local = symbol.file == file && walk.locals.contains(&declared.scope);
            let variable = matches!(
                declared.kind,
                SymbolKind::Variable(_) | SymbolKind::Net(_) | SymbolKind::Port(_)
            );
            if local || !variable {
                continue;
            }
            // Bits no path writes are left to whatever else drives them.
            let written = flow.sure.get(symbol);
            let Some(first) = subtract(written, flow.must.get(symbol))
                .first()
                .map(|it| it.start)
            else {
                continue;
            };
            let mut path = Vec::new();
            let mut touched = Vec::new();
            walk.gap(process, (symbol, first), &mut path, &mut touched);
            let bits = (walk.width(symbol) != u64::MAX).then(|| subtract(written, &touched));
            found.push(Unassigned {
                symbol,
                bits,
                path,
                read_kept: kept.contains(&symbol),
            });
        }
        found
    }
}

/// The bits of each variable a set of paths writes, as
/// [`Elaboration::reach`] counts them, or every bit of everything.
#[derive(Debug, Clone, Default)]
struct Written {
    all: bool,
    /// Each variable's bits written, sorted, apart and not touching.
    bits: FxHashMap<SymbolRef, Vec<Range<u64>>>,
}

impl Written {
    fn everything() -> Written {
        Written {
            all: true,
            bits: FxHashMap::default(),
        }
    }

    fn get(&self, symbol: SymbolRef) -> &[Range<u64>] {
        self.bits.get(&symbol).map_or(&[], Vec::as_slice)
    }

    fn covers(&self, symbol: SymbolRef, bit: u64) -> bool {
        self.all || self.get(symbol).iter().any(|it| it.contains(&bit))
    }

    fn add(&mut self, symbol: SymbolRef, bits: Range<u64>) {
        add(self.bits.entry(symbol).or_default(), bits);
    }

    /// What either writes: a path through one, then through the other.
    fn union(&mut self, other: Written) {
        self.all |= other.all;
        for (symbol, bits) in other.bits {
            for bits in bits {
                self.add(symbol, bits);
            }
        }
    }

    /// What both write: what a path writes, whichever of the two it is.
    fn intersect(self, other: Written) -> Written {
        match (self.all, other.all) {
            (true, _) => return other,
            (_, true) => return self,
            _ => {}
        }
        let mut both = Written::default();
        for (symbol, bits) in self.bits {
            for bits in bits {
                for theirs in other.get(symbol) {
                    let (start, end) = (bits.start.max(theirs.start), bits.end.min(theirs.end));
                    if start < end {
                        both.add(symbol, start..end);
                    }
                }
            }
        }
        both
    }
}

/// `bits` into `ranges`, sorted, apart and not touching.
fn add(ranges: &mut Vec<Range<u64>>, bits: Range<u64>) {
    ranges.push(bits);
    ranges.sort_by_key(|it| it.start);
    let mut merged: Vec<Range<u64>> = Vec::with_capacity(ranges.len());
    for range in ranges.drain(..) {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    *ranges = merged;
}

/// The bits of `from` that `take` leaves out, each sorted and apart.
fn subtract(from: &[Range<u64>], take: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut left = Vec::new();
    for range in from {
        let mut start = range.start;
        for it in take {
            if it.end <= start || it.start >= range.end {
                continue;
            }
            if it.start > start {
                left.push(start..it.start);
            }
            start = start.max(it.end);
        }
        if start < range.end {
            left.push(start..range.end);
        }
    }
    left
}

/// What a statement writes: on every path through it, and on some.
#[derive(Debug, Clone, Default)]
struct Flow {
    must: Written,
    may: Written,
    /// What some path is sure to write: not where sema is in doubt, as of
    /// a write to a part it cannot place, which [`may`](Self::may) takes
    /// for all of its variable.
    sure: Written,
    /// What its own expressions read, not those of the statements it
    /// holds, which only [`Walk::held`] asks.
    read: Written,
}

impl Flow {
    fn everything() -> Flow {
        Flow {
            must: Written::everything(),
            may: Written::everything(),
            sure: Written::default(),
            read: Written::default(),
        }
    }

    /// This, then `next`.
    fn then(&mut self, next: Flow) {
        self.must.union(next.must);
        self.may.union(next.may);
        self.sure.union(next.sure);
    }

    /// This or `other`, whichever a path takes.
    fn or(self, other: Flow) -> Flow {
        let mut may = self.may;
        may.union(other.may);
        let mut sure = self.sure;
        sure.union(other.sure);
        Flow {
            must: self.must.intersect(other.must),
            may,
            sure,
            read: Written::default(),
        }
    }
}

/// Which values of its selector the items of a `case` match, `default`
/// aside.
enum Covered {
    Every,
    /// Not this one.
    Not(CaseValue),
    /// What sema cannot tell: the selector's values are not counted, or a
    /// label it cannot evaluate may match those left.
    Unknown,
}

/// What a statement does with the statements it holds.
enum Shape {
    /// Runs each in turn.
    Seq(Vec<StmtId>),
    /// Takes one, each by the branch it is, or none where an arm holds
    /// none; `decided` where the parameters decide which.
    Choice {
        arms: Vec<(Branch, Option<StmtId>)>,
        decided: bool,
    },
    /// Writes anything: what sema cannot follow, or what leaves the path.
    Everything,
}

struct Walk<'a> {
    elaboration: &'a Elaboration,
    body: BodyId,
    hir: &'a Hir,
    names: &'a Names,
    walked: Walked<'a>,
    /// The scopes inside the process, whose declarations are its own.
    locals: FxHashSet<ScopeId>,
    /// Each `if` of a chain a `unique` or `priority` qualifier says always
    /// takes a branch.
    complete: FxHashSet<StmtId>,
    /// What the items of each `case` match, once asked.
    covered: FxHashMap<StmtId, Covered>,
    /// Each variable written where sema is sure of it, in the order first
    /// written.
    written: Vec<SymbolRef>,
    /// Whether the statement walked is one the parameters decide is taken
    /// or not.
    decided: bool,
}

impl Walk<'_> {
    fn flow(&mut self, stmt: StmtId) -> Flow {
        let (mut flow, shape) = self.shape(stmt);
        match shape {
            Shape::Seq(stmts) => {
                for stmt in stmts {
                    let next = self.flow(stmt);
                    flow.then(next);
                }
            }
            Shape::Choice { arms, decided } => {
                let outer = self.decided;
                self.decided |= decided;
                let mut taken: Option<Flow> = None;
                for (_, arm) in arms {
                    let arm = arm.map(|arm| self.flow(arm)).unwrap_or_default();
                    taken = Some(match taken {
                        Some(taken) => taken.or(arm),
                        None => arm,
                    });
                }
                self.decided = outer;
                flow.then(taken.unwrap_or_default());
            }
            Shape::Everything => flow.then(Flow::everything()),
        }
        flow
    }

    /// A path through `stmt` that leaves `at`, a variable's bit, unassigned,
    /// which some path through it leaves so: the branches it takes into
    /// `path`, and the bits of the variable it may write into `touched`.
    fn gap(
        &mut self,
        stmt: StmtId,
        at: (SymbolRef, u64),
        path: &mut Vec<Branch>,
        touched: &mut Vec<Range<u64>>,
    ) {
        let (own, shape) = self.shape(stmt);
        for bits in own.may.get(at.0) {
            add(touched, bits.clone());
        }
        match shape {
            Shape::Seq(stmts) => {
                for stmt in stmts {
                    self.pass(stmt, at, path, touched);
                }
            }
            Shape::Choice { arms, .. } => {
                let flows: Vec<Flow> = (arms.iter())
                    .map(|(_, arm)| arm.map(|arm| self.flow(arm)).unwrap_or_default())
                    .collect();
                let open = |flow: &Flow| !flow.must.covers(at.0, at.1);
                // An arm that never writes the bit needs no more branches.
                let arm = (flows
                    .iter()
                    .position(|it| open(it) && !it.may.covers(at.0, at.1)))
                .or_else(|| flows.iter().position(open));
                let Some(arm) = arm else {
                    return;
                };
                let (branch, stmt) = arms[arm].clone();
                path.push(branch);
                if let Some(stmt) = stmt {
                    self.pass(stmt, at, path, touched);
                }
            }
            Shape::Everything => {}
        }
    }

    /// The variables `stmt` reads where a path to the read may not have
    /// assigned what it reads, into `kept`. `assigned` is what every path
    /// has assigned before `stmt`, and becomes what it has after.
    fn held(&mut self, stmt: StmtId, assigned: &mut Written, kept: &mut FxHashSet<SymbolRef>) {
        let (own, shape) = self.shape(stmt);
        if !assigned.all {
            for (&symbol, bits) in &own.read.bits {
                if !subtract(bits, assigned.get(symbol)).is_empty() {
                    kept.insert(symbol);
                }
            }
        }
        assigned.union(own.must);
        match shape {
            Shape::Seq(stmts) => {
                for stmt in stmts {
                    self.held(stmt, assigned, kept);
                }
            }
            Shape::Choice { arms, .. } => {
                let mut after: Option<Written> = None;
                for (_, arm) in arms {
                    let mut taken = assigned.clone();
                    if let Some(arm) = arm {
                        self.held(arm, &mut taken, kept);
                    }
                    after = Some(match after {
                        Some(after) => after.intersect(taken),
                        None => taken,
                    });
                }
                if let Some(after) = after {
                    *assigned = after;
                }
            }
            Shape::Everything => *assigned = Written::everything(),
        }
    }

    /// `stmt` on a path that leaves `at` unassigned, as [`gap`](Self::gap).
    fn pass(
        &mut self,
        stmt: StmtId,
        at: (SymbolRef, u64),
        path: &mut Vec<Branch>,
        touched: &mut Vec<Range<u64>>,
    ) {
        let flow = self.flow(stmt);
        match flow.may.covers(at.0, at.1) {
            true => self.gap(stmt, at, path, touched),
            false => {
                for bits in flow.may.get(at.0) {
                    add(touched, bits.clone());
                }
            }
        }
    }

    /// What `stmt`'s own expressions write, and what it does with the
    /// statements it holds.
    fn shape(&mut self, stmt: StmtId) -> (Flow, Shape) {
        let hir = self.hir;
        let mut flow = Flow::default();
        let shape = match &hir[stmt].kind {
            StmtKind::Empty | StmtKind::Trigger(_) | StmtKind::ConcurrentAssertion { .. } => {
                Shape::Seq(Vec::new())
            }
            StmtKind::Expr(expr) => {
                self.expr(*expr, &mut flow);
                Shape::Seq(Vec::new())
            }
            StmtKind::ProceduralAssign { expr, .. } => {
                if let ExprKind::Assign { lhs, .. } = hir[*expr].kind {
                    self.target(lhs, false, &mut flow);
                }
                Shape::Seq(Vec::new())
            }
            StmtKind::Block { scope, stmts, .. } => {
                self.locals.insert(*scope);
                Shape::Seq(stmts.clone())
            }
            StmtKind::If {
                qualifier,
                matched,
                condition,
                then_branch,
                else_branch,
            } => {
                self.locals.extend(*matched);
                self.expr(*condition, &mut flow);
                let complete = matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW))
                    || self.complete.contains(&stmt);
                // An `else if` is the chain's, which its qualifier speaks
                // for.
                if let Some(other) = else_branch
                    && complete
                    && matches!(hir[*other].kind, StmtKind::If { .. })
                {
                    self.complete.insert(*other);
                }
                match self.walked.taken(*condition) {
                    Some(true) => Shape::Seq(then_branch.iter().copied().collect()),
                    Some(false) => Shape::Seq(else_branch.iter().copied().collect()),
                    None => {
                        let branch = |taken| Branch::If { stmt, taken };
                        let mut arms = vec![(branch(true), *then_branch)];
                        if else_branch.is_some() || !complete {
                            arms.push((branch(false), *else_branch));
                        }
                        Shape::Choice {
                            arms,
                            decided: false,
                        }
                    }
                }
            }
            StmtKind::Assertion {
                condition,
                pass,
                fail,
                ..
            } => {
                self.expr(*condition, &mut flow);
                let branch = |taken| Branch::If { stmt, taken };
                Shape::Choice {
                    arms: vec![(branch(true), *pass), (branch(false), *fail)],
                    decided: false,
                }
            }
            StmtKind::Case {
                qualifier,
                selector,
                items,
                ..
            } => {
                if let Some(selector) = selector {
                    self.expr(*selector, &mut flow);
                }
                let mut arms = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    self.locals.extend(item.matched);
                    arms.push((Branch::Item { stmt, item: index }, item.body));
                }
                let decided =
                    selector.is_some_and(|it| !matches!(self.walked.eval(it), Value::Unknown));
                let defaulted = items.iter().any(|item| item.labels.is_empty());
                let qualified = matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW));
                if !decided {
                    let elaboration = self.elaboration;
                    let body = self.body;
                    let covered = self.covered.entry(stmt).or_insert_with(|| {
                        match elaboration.coverage(body, stmt) {
                            Some(coverage) => match coverage.unmatched() {
                                Some(value) => Covered::Not(value),
                                None if coverage.items().iter().flatten().any(|it| it.partial) => {
                                    Covered::Unknown
                                }
                                None => Covered::Every,
                            },
                            None => Covered::Unknown,
                        }
                    });
                    match covered {
                        // The other items match every value, so `default`
                        // is never taken.
                        Covered::Every => arms.retain(|(branch, _)| {
                            !matches!(branch, Branch::Item { item, .. } if items[*item].labels.is_empty())
                        }),
                        Covered::Not(value) if !defaulted && !qualified => {
                            let value = value.clone();
                            arms.push((Branch::Unmatched { stmt, value }, None));
                        }
                        _ => {}
                    }
                }
                Shape::Choice { arms, decided }
            }
            StmtKind::For { header, body } => {
                self.locals.insert(header.scope);
                let exprs = (header.init.iter())
                    .chain(&header.condition)
                    .chain(&header.step);
                for &expr in exprs {
                    self.expr(expr, &mut flow);
                }
                Shape::Seq(body.iter().copied().collect())
            }
            StmtKind::Foreach { scope, array, body } => {
                self.locals.insert(*scope);
                self.expr(*array, &mut flow);
                Shape::Seq(body.iter().copied().collect())
            }
            StmtKind::Loop {
                condition, body, ..
            }
            | StmtKind::Wait { condition, body } => {
                if let Some(condition) = condition {
                    self.expr(*condition, &mut flow);
                }
                Shape::Seq(body.iter().copied().collect())
            }
            StmtKind::Timed { body, .. } => Shape::Seq(body.iter().copied().collect()),
            StmtKind::Disable(_)
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Opaque(_) => Shape::Everything,
        };
        (flow, shape)
    }

    /// What `expr` reads and writes: the targets of its assignments,
    /// increments and calls, and what the rest names.
    fn expr(&mut self, expr: ExprId, flow: &mut Flow) {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Assign { op, lhs, rhs, .. } => {
                self.expr(*rhs, flow);
                self.target(*lhs, true, flow);
                // A compound assignment reads what it writes.
                self.places(*lhs, !matches!(op, EQ | LT_EQ), flow);
            }
            ExprKind::Unary {
                op: PLUS_PLUS | MINUS_MINUS,
                operand,
            }
            | ExprKind::Postfix {
                op: PLUS_PLUS | MINUS_MINUS,
                operand,
            } => {
                self.target(*operand, true, flow);
                self.places(*operand, true, flow);
            }
            ExprKind::Call { callee, args } => self.call(*callee, args, flow),
            ExprKind::Opaque(opaque) => {
                for &name in &opaque.names {
                    self.target(name, false, flow);
                    self.places(name, true, flow);
                }
            }
            ExprKind::Name(_)
            | ExprKind::Scoped { .. }
            | ExprKind::Select { .. }
            | ExprKind::Member { .. }
                if self.root(expr).is_some() =>
            {
                self.places(expr, true, flow);
            }
            _ => hir.expr_children(expr, |child| {
                if let Node::Expr(child) = child {
                    self.expr(child, flow);
                }
            }),
        }
    }

    /// What a call writes: each argument its formal's direction says it
    /// does, and where that is not known, as one it may.
    fn call(&mut self, callee: ExprId, args: &[Arg], flow: &mut Flow) {
        let hir = self.hir;
        let design = self.elaboration.design();
        let values = args.iter().map(|arg| match arg {
            Arg::Positional(value) | Arg::Named { value, .. } => *value,
            _ => None,
        });
        let values: Vec<Option<ExprId>> = values.collect();
        let directions: Vec<Option<_>> = match &hir[callee].kind {
            ExprKind::System(name) => (0..args.len())
                .map(|index| {
                    Some(if system_writes(name, index) {
                        REF_KW
                    } else {
                        INPUT_KW
                    })
                })
                .collect(),
            // A method may change the object it is called on.
            ExprKind::Member { base, .. } => {
                self.target(*base, false, flow);
                self.expr(*base, flow);
                Vec::new()
            }
            _ => match self.names.expr(callee) {
                Some(Resolution::Declared(at)) => match &design.symbol(at).kind {
                    SymbolKind::Subroutine { ports, .. } => {
                        let declared = &design[at.file];
                        (bind::formals(declared, ports, args).into_iter())
                            .map(|formal| match &declared[formal?].kind {
                                SymbolKind::Port(port) => port.direction,
                                _ => None,
                            })
                            .collect()
                    }
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            },
        };
        for (index, value) in values.into_iter().enumerate() {
            let Some(value) = value else {
                continue;
            };
            match directions.get(index).copied().flatten() {
                Some(INPUT_KW) => self.expr(value, flow),
                Some(direction @ (OUTPUT_KW | INOUT_KW)) => {
                    self.target(value, true, flow);
                    self.places(value, direction == INOUT_KW, flow);
                }
                _ => {
                    self.target(value, false, flow);
                    self.expr(value, flow);
                }
            }
        }
    }

    /// `expr`, written: `certain` where it is sure to be, rather than may
    /// be.
    fn target(&mut self, expr: ExprId, certain: bool, flow: &mut Flow) {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Concat(parts) => {
                for &part in parts {
                    self.target(part, certain, flow);
                }
            }
            ExprKind::Stream { concat, .. } => self.target(*concat, certain, flow),
            ExprKind::Pattern { items, .. } => {
                for item in items {
                    self.target(item.value, certain, flow);
                }
            }
            _ => {
                let Some((symbol, bits, placed)) = self.place(expr) else {
                    return;
                };
                flow.must.add(symbol, bits.clone());
                flow.may.add(symbol, bits.clone());
                if certain && placed {
                    flow.sure.add(symbol, bits);
                }
                if certain && !self.decided && !self.written.contains(&symbol) {
                    self.written.push(symbol);
                }
            }
        }
    }

    /// What naming the places of `expr`, a target or a value, reads: the
    /// indices of their selects, and the places themselves where `read`.
    fn places(&mut self, expr: ExprId, read: bool, flow: &mut Flow) {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Concat(parts) => {
                for &part in parts {
                    self.places(part, read, flow);
                }
            }
            ExprKind::Stream { slice, concat, .. } => {
                if let Some(slice) = slice {
                    self.expr(*slice, flow);
                }
                self.places(*concat, read, flow);
            }
            ExprKind::Pattern { items, .. } => {
                for item in items {
                    self.places(item.value, read, flow);
                }
            }
            _ => {
                if read && let Some((symbol, bits, _)) = self.place(expr) {
                    flow.read.add(symbol, bits);
                }
                let mut at = expr;
                loop {
                    match &hir[at].kind {
                        ExprKind::Select { base, index, range } => {
                            self.expr(*index, flow);
                            if let Some((_, end)) = range {
                                self.expr(*end, flow);
                            }
                            at = *base;
                        }
                        ExprKind::Member { base, .. } => at = *base,
                        _ => break,
                    }
                }
            }
        }
    }

    /// The variable `expr` names, a name or a select or member of one, the
    /// bits of it, and whether sema places them: all of them where it
    /// cannot place a part.
    fn place(&self, expr: ExprId) -> Option<(SymbolRef, Range<u64>, bool)> {
        let (symbol, whole) = self.root(expr)?;
        let width = self.width(symbol);
        if whole {
            return Some((symbol, 0..width, true));
        }
        match (width != u64::MAX)
            .then(|| self.elaboration.reach(self.body, expr))
            .flatten()
        {
            Some(bits) => Some((symbol, bits, true)),
            None => Some((symbol, 0..width, false)),
        }
    }

    /// The variable `expr` names, and whether all of it: a name, or a
    /// select or member of one.
    fn root(&self, expr: ExprId) -> Option<(SymbolRef, bool)> {
        let declared = || match self.names.expr(expr) {
            Some(Resolution::Declared(symbol)) => Some((symbol, true)),
            _ => None,
        };
        match &self.hir[expr].kind {
            ExprKind::Name(_) | ExprKind::Scoped { .. } | ExprKind::Loose(_) => declared(),
            // A member of an instance or an interface is a symbol of its
            // own; a struct's is part of the struct.
            ExprKind::Member { base, .. } => {
                declared().or_else(|| Some((self.root(*base)?.0, false)))
            }
            ExprKind::Select { base, .. } => Some((self.root(*base)?.0, false)),
            _ => None,
        }
    }

    /// How many bits `symbol` has, or `u64::MAX` where sema does not know.
    fn width(&self, symbol: SymbolRef) -> u64 {
        (self.elaboration.symbol_type(self.body, symbol))
            .bits()
            .unwrap_or(u64::MAX)
    }
}

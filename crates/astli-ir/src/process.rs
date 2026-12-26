//! Lowers a process to what drives each signal it writes, by running it
//! symbolically: a branch runs each of its arms from one state and joins
//! what they leave, and what a variable holds at the end is its data.
//!
//! Whatever has no exact lowering gives `None`, for the whole process, and
//! the values made on the way are the caller's to drop.

use std::ops::Range;

use astli_sema::typed::{self, Argument, Event, ExprId, ExprKind, How, StmtId, StmtKind, Timing};
use astli_sema::{
    self as sema, Bit, Bits, Driver, Hir, SymbolId, SymbolKind, SymbolRef, Ty, TypeKind,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::FxHashSet;

use crate::expr::{CLOCK_READ, Run, fixed};
use crate::held::{Branch, Held, Pin, Region, Seen, Start, Track, Variable, When, cut, split};
use crate::uses::{Gathered, names_within};
use crate::{Binary, Edge, NodeKind, Op, Reset, SignalId, Source, ValueId, Why};

/// What drives each part a process writes.
type Drives = Vec<(NodeKind, SignalId, Range<u64>)>;

/// What a call returns, and what it leaves in each argument it writes, of the
/// type it has there.
type Returned = (Option<ValueId>, Vec<(ExprId, ValueId, Ty)>);

/// How many iterations and calls a process, or an expression, may take
/// before it is given up as endless.
const MAX_STEPS: u32 = 1 << 16;

pub(crate) const STATIC: &str = "a static variable's initial value";

const VARYING_RESET: &str = "an asynchronous reset to a value that is no constant";

/// Why a process that waits for two edges is no register: it is one of
/// neither, or of both.
const UNTESTED: Why =
    Why::NotHardware("a process that waits for an edge of two signals and tests neither");

impl<'b> Run<'b, '_> {
    /// What `process` is as hardware.
    pub fn process(&mut self, process: &typed::Process) -> Option<Drives> {
        let body = process.body;
        self.driver = Driver::Process(self.typed[body].hir);
        let source = self.at_span(process.extent);
        match process.kind {
            ALWAYS_COMB_KW | ALWAYS_LATCH_KW => self.combinational(body, source),
            _ => {
                let StmtKind::Timed {
                    timing,
                    body: Some(body),
                } = &self.typed[body].kind
                else {
                    return self.unlowered("an `always` that waits within its body", source);
                };
                match timing {
                    Timing::Star => self.combinational(*body, source),
                    Timing::Events(events) => self.waiting(events, *body, source),
                    Timing::Delay(..) => {
                        self.stop(Why::NotHardware("a process that a delay runs"), source)
                    }
                    Timing::Repeat(..) => self.unlowered("a repeated event", source),
                }
            }
        }
    }

    // ---------------------------------------------- what the process waits for

    /// What the process, `clocked` if it waits for an edge, writes when it is
    /// run once from a state that is not known.
    fn run(
        &mut self,
        body: StmtId,
        clocked: bool,
        pin: Option<Pin>,
        barred: &[SignalId],
        source: Source,
    ) -> Option<Vec<(SignalId, Track)>> {
        self.stuck = false;
        self.held = Held::new(clocked, pin, barred.to_vec());
        self.stmt(body)?;
        let tested = self.held.tested();
        self.picked.extend(self.held.picked());
        let Some(written) = std::mem::take(&mut self.held).finish(self.values, source) else {
            let what = "a variable written both blocking and not, at an index";
            return self.unlowered(what, source);
        };
        if pin.is_some() && !tested && !written.is_empty() {
            return self.stop(UNTESTED, source);
        }
        // A level tested must be one the process does not change itself.
        let kept = |signal: SignalId| {
            barred.contains(&signal) || pin.is_some_and(|pin| pin.signal == signal)
        };
        if written.iter().any(|&(signal, _)| kept(signal)) {
            return self.unlowered("a process that writes a signal it waits for", source);
        }
        Some(written)
    }

    /// One that waits for no edge: what it leaves alone on some path is a
    /// latch.
    fn combinational(&mut self, body: StmtId, source: Source) -> Option<Drives> {
        let written = self.run(body, false, None, &[], source)?;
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
    fn waiting(&mut self, events: &[Event], body: StmtId, source: Source) -> Option<Drives> {
        if events.iter().any(|event| event.iff.is_some()) {
            return self.unlowered("an event with an `iff`", source);
        }
        if events.iter().all(|event| event.edge.is_none()) {
            // What a list leaves out is read all the same, as synthesis has
            // it. A named event is no value.
            for event in events {
                self.width(event.expr)?;
            }
            return self.combinational(body, source);
        }
        let edges = (events.iter())
            .map(|event| {
                let edge = match event.edge {
                    Some(POSEDGE_KW) => Edge::Pos,
                    Some(NEGEDGE_KW) => Edge::Neg,
                    Some(_) => {
                        return self.unlowered("a register of both edges of its clock", source);
                    }
                    None => {
                        let what = "a process that waits for an edge and for any change";
                        return self.unlowered(what, source);
                    }
                };
                // An edge is one of the lowest bit.
                let value = self.value(event.expr)?;
                Some((edge, self.values.extract(value, 0, 1, source)))
            })
            .collect::<Option<Vec<_>>>()?;
        match edges[..] {
            [(edge, clock)] => {
                let written = self.run(body, true, None, &[], source)?;
                Some(registers(written, edge, clock))
            }
            // The clock is the one the process does not read.
            [one, other] => {
                if let Some(drives) = self.resettable(one, other, body, source) {
                    return Some(drives);
                }
                self.left_out.clear();
                let first = self.stopped.take();
                if let Some(drives) = self.resettable(other, one, body, source) {
                    return Some(drives);
                }
                // Told is what stops it with the right one as its clock.
                let wrong = |why| why == CLOCK_READ || why == UNTESTED;
                if let Some(first) = first
                    && (!wrong(first.why)
                        || self.stopped.is_some_and(|other| other.why == UNTESTED))
                {
                    *self.stopped = Some(first);
                }
                None
            }
            _ => self.unlowered("a process that waits for more than two edges", source),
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
        source: Source,
    ) -> Option<Drives> {
        let &Op::Read { signal, low: bit } = &self.values.0[reset.index()].op else {
            return self.unlowered("an edge of what is no signal", source);
        };
        let mut barred = Vec::new();
        self.values.reads(clock, |signal, _| barred.push(signal));
        let level = reset_edge == Edge::Pos;
        let mut pin = Pin { signal, bit, level };
        let resets = self.run(body, true, Some(pin), &barred, source)?;
        pin.level = !level;
        let loads = self.run(body, true, Some(pin), &barred, source)?;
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
                    Some(piece) if piece.when != When::Always => {
                        return self.unlowered(VARYING_RESET, source);
                    }
                    Some(piece) => {
                        let value = cut(self.values, piece, &bits, source);
                        if !self.values.is_constant(value) {
                            return self.unlowered(VARYING_RESET, source);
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
        let source = self.at_span(self.hir()[self.typed[stmt].hir].span);
        match self.lowered(stmt, source) {
            Some(()) => Some(()),
            None => self.unlowered("this statement", source),
        }
    }

    fn lowered(&mut self, stmt: StmtId, source: Source) -> Option<()> {
        let typed = self.typed;
        match &typed[stmt].kind {
            StmtKind::Empty => {}
            StmtKind::Expr(expr) => self.expr(stmt, *expr, source)?,
            StmtKind::Block {
                join: None,
                locals,
                stmts,
            } => {
                for local in locals {
                    self.declare(local, false, source)?;
                }
                self.stmts(stmts)?;
                self.forget(locals);
            }
            StmtKind::If {
                qualifier,
                locals,
                condition,
                then_branch,
                else_branch,
            } => {
                if !locals.is_empty() {
                    return self.unlowered("a pattern's variable", source);
                }
                let complete = matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW));
                let mut arms = vec![(self.truth(*condition)?, *then_branch)];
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
                    arms.push((self.truth(*condition)?, *then_branch));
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
                if assigns(self.hir(), node) {
                    return self.unlowered("an assertion that writes a variable", source);
                }
                self.leave_out(source.span, &[node])?;
            }
            StmtKind::For {
                locals,
                init,
                condition,
                step,
                body,
            } => {
                for local in locals {
                    self.declare(local, true, source)?;
                }
                for &init in init {
                    self.expr(stmt, init, source)?;
                }
                self.repeat(source, |run, _| {
                    let goes_on = match condition {
                        Some(condition) => run.test(*condition, source)?,
                        None => true,
                    };
                    let goes_on = goes_on && run.iteration(*body, source)?;
                    if goes_on {
                        for &step in step {
                            run.expr(stmt, step, source)?;
                        }
                    }
                    Some(goes_on)
                })?;
                self.forget(locals);
            }
            StmtKind::Foreach {
                array,
                locals,
                body,
            } => self.foreach(*array, locals, *body, source)?,
            StmtKind::Loop {
                keyword,
                condition,
                body,
            } => match (keyword, condition) {
                (WHILE_KW, Some(condition)) => self.repeat(source, |run, _| {
                    Some(run.test(*condition, source)? && run.iteration(*body, source)?)
                })?,
                (DO_KW, Some(condition)) => self.repeat(source, |run, _| {
                    Some(run.iteration(*body, source)? && run.test(*condition, source)?)
                })?,
                (REPEAT_KW, Some(count)) => {
                    let signed = typed[*count].ty.packed()?.signed;
                    let count = self.value(*count)?;
                    let count = self.values.known(count)?.clone().with_signed(signed);
                    let count = count.to_i64()?;
                    self.repeat(source, |run, round| {
                        Some(round < count && run.iteration(*body, source)?)
                    })?;
                }
                (FOREVER_KW, None) => {
                    self.repeat(source, |run, _| run.iteration(*body, source))?;
                }
                _ => return None,
            },
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    let result = Variable::Local(*self.calls.last()?);
                    let value = self.value(*value)?;
                    let bits = 0..self.values.width(value);
                    self.write(result, Seen::Now, bits, value, source)?;
                }
                (self.held).leave(self.values, Region::Call, When::Always, source)?;
            }
            StmtKind::Break => {
                (self.held).leave(self.values, Region::Loop, When::Always, source)?;
            }
            StmtKind::Continue => {
                (self.held).leave(self.values, Region::Iteration, When::Always, source)?;
            }
            StmtKind::Block { .. } => return self.stop(Why::NotHardware("a `fork`"), source),
            StmtKind::Timed { .. } => {
                return self.unlowered("a wait within a process", source);
            }
            StmtKind::Wait { .. } => return self.stop(Why::NotHardware("a `wait`"), source),
            StmtKind::Disable(_) => return self.unlowered("a `disable`", source),
            StmtKind::Trigger(_) => {
                return self.stop(Why::NotHardware("a named event"), source);
            }
            StmtKind::ProceduralAssign { keyword, .. } => {
                return match keyword {
                    FORCE_KW => self.stop(Why::NotHardware("a `force`"), source),
                    RELEASE_KW => self.stop(Why::NotHardware("a `release`"), source),
                    _ => self.unlowered("an `assign` within a process", source),
                };
            }
            StmtKind::Opaque(region) => {
                let construct = self.hir()[*region].construct;
                return self.stop(Why::Unread(construct), source);
            }
        }
        Some(())
    }

    /// Runs `stmts` in turn, each on the paths the ones before it did not
    /// leave.
    fn stmts(&mut self, stmts: &[StmtId]) -> Option<()> {
        for (place, &stmt) in stmts.iter().enumerate() {
            if place > 0 && !self.held.goes_on() {
                break;
            }
            self.stmt(stmt)?;
        }
        Some(())
    }

    /// Counts what is run again and again; `None` once it is too much.
    fn count(&mut self, source: Source) -> Option<()> {
        self.steps += 1;
        match self.steps < MAX_STEPS {
            true => Some(()),
            false => self.unlowered("a loop that no constant ends within 65,536 turns", source),
        }
    }

    /// Runs the turns of a loop, each numbered, until one says that no path
    /// goes on to the next.
    fn repeat(
        &mut self,
        source: Source,
        mut turn: impl FnMut(&mut Self, i64) -> Option<bool>,
    ) -> Option<()> {
        self.held.begin(Region::Loop);
        let mut round = 0;
        while turn(self, round)? {
            self.count(source)?;
            round += 1;
        }
        self.held.end(self.values, source);
        Some(())
    }

    /// Leaves a loop where `condition` is 0; whether any path does not.
    fn test(&mut self, condition: ExprId, source: Source) -> Option<bool> {
        let holds = self.truth(condition)?;
        if let Some(known) = self.values.known(holds) {
            return Some(known.bit(0) == Bit::One);
        }
        let ends = When::If(self.held.inverse(self.values, holds, source));
        (self.held).leave(self.values, Region::Loop, ends, source)?;
        Some(self.held.goes_on())
    }

    /// Runs the body of a loop once; whether any path stays in the loop.
    fn iteration(&mut self, body: Option<StmtId>, source: Source) -> Option<bool> {
        self.held.begin(Region::Iteration);
        if let Some(body) = body {
            self.stmt(body)?;
        }
        self.held.end(self.values, source);
        Some(self.held.goes_on())
    }

    /// Walks each dimension of `array` that one of `locals` names, the first
    /// the outermost.
    fn foreach(
        &mut self,
        array: ExprId,
        locals: &[typed::Data],
        body: Option<StmtId>,
        source: Source,
    ) -> Option<()> {
        let mut dims = Vec::new();
        for local in locals {
            let SymbolKind::Variable(written) = &self.hir()[local.symbol].kind else {
                return None;
            };
            let TypeKind::Index { dim, .. } = written.ty.kind else {
                return None;
            };
            let dim = u32::try_from(dim).ok()?.checked_add(1)?;
            dims.push(self.typed[array].ty.dimension(dim)?);
            self.declare(local, true, source)?;
        }
        self.repeat(source, |run, mut round| {
            for (local, &(left, right)) in locals.iter().zip(&dims).rev() {
                let size = i64::try_from(left.abs_diff(right)).ok()?.checked_add(1)?;
                let step = round % size;
                round /= size;
                let index = if left <= right {
                    left + step
                } else {
                    left - step
                };
                let width = local.ty.packed()?.width;
                let index = (run.values).constant(Bits::from_i64(width, false, index), source);
                let symbol = run.symbol(local.symbol);
                run.write(
                    Variable::Local(symbol),
                    Seen::Now,
                    0..width.into(),
                    index,
                    source,
                )?;
            }
            Some(round == 0 && run.iteration(body, source)?)
        })?;
        self.forget(locals);
        Some(())
    }

    /// Runs `function` on `args`, a `statement` or part of an expression:
    /// what it returns, if anything. An outer `None` is one that has no
    /// lowering.
    pub fn call(
        &mut self,
        function: SymbolRef,
        args: &[Argument],
        statement: bool,
        source: Source,
    ) -> Option<Option<ValueId>> {
        // One that calls itself may never end.
        if self.calls.contains(&function) {
            return self.unlowered("a function that calls itself", source);
        }
        self.count(source)?;
        let outer = (self.at, self.typed, self.walked, self.driver, self.within);
        let depth = self.calls.len();
        self.within |= !statement;
        let result = self.called(function, args, source);
        self.calls.truncate(depth);
        (self.at, self.typed, self.walked, self.driver, self.within) = outer;
        self.stuck |= result.is_none();
        let (result, given_back) = result?;
        // An expression may be evaluated on some paths alone.
        if !statement && !given_back.is_empty() {
            let what = "a function that writes an argument within an expression";
            return self.unlowered(what, source);
        }
        for (target, value, ty) in given_back {
            let to = &self.typed[target].ty;
            let value = self.convert(value, &ty, to, How::Given, source)?;
            self.assign(target, Seen::Now, value, source)?;
        }
        Some(result)
    }

    /// [`call`](Self::call), but for giving `args` what it leaves in the
    /// arguments it writes; what it is run in is the caller's to restore.
    fn called(
        &mut self,
        function: SymbolRef,
        args: &[Argument],
        source: Source,
    ) -> Option<Returned> {
        let design = self.scopes.elaboration.design();
        if let SymbolKind::Subroutine {
            prototype: true, ..
        } = design.symbol(function).kind
        {
            return None;
        }
        let (at, walked, typed, called) =
            match (self.frames).subroutine(self.scopes, self.at, function) {
                Some(found) => found,
                None => {
                    let what = "a subroutine of a class or of another module";
                    return self.unlowered(what, source);
                }
            };
        let mut given = Vec::new();
        for formal in &called.formals {
            let symbol = SymbolRef {
                symbol: formal.symbol,
                ..function
            };
            let arg = args.iter().find(|arg| arg.formal == Some(symbol));
            let value = match (formal.direction, arg) {
                (INPUT_KW, None) => None,
                (INPUT_KW, Some(arg)) => Some(self.value(arg.value)?),
                (OUTPUT_KW, Some(_)) => None,
                (INOUT_KW, Some(arg)) => {
                    let (value, from) = (self.value(arg.value)?, &self.typed[arg.value].ty);
                    Some(self.convert(value, from, &formal.ty, How::Given, source)?)
                }
                _ => return None,
            };
            given.push((symbol, value, arg.map(|arg| arg.value)));
        }

        self.calls.push(function);
        (self.at, self.typed, self.walked) = (at, typed, walked);
        self.driver = Driver::Subroutine(function.symbol);
        self.held.begin(Region::Call);
        for (formal, &(symbol, value, _)) in called.formals.iter().zip(&given) {
            self.held.declare(symbol, start(&formal.ty));
            let value = match (value, formal.default, formal.direction) {
                (Some(value), ..) => value,
                (None, Some(default), INPUT_KW) => self.value(default)?,
                (None, _, OUTPUT_KW) => continue,
                _ => return None,
            };
            let bits = 0..self.values.width(value);
            self.write(Variable::Local(symbol), Seen::Now, bits, value, source)?;
        }
        if let Some(returns) = &called.returns {
            self.held.declare(function, start(returns));
        }
        for local in &called.locals {
            self.declare(local, true, source)?;
        }
        self.stmts(&called.body)?;
        self.held.end(self.values, source);
        let mut left = |symbol, ty| {
            let (bits, variable) = (0..fixed(ty)?, Variable::Local(symbol));
            self.hold(variable, Seen::Now, bits, source)
        };
        let result = match called.returns.as_ref().filter(|ty| fixed(ty).is_some()) {
            Some(returns) => Some(left(function, returns)?),
            None => None,
        };
        let mut given_back = Vec::new();
        for (formal, &(symbol, _, arg)) in called.formals.iter().zip(&given) {
            if formal.direction != INPUT_KW {
                given_back.push((arg?, left(symbol, &formal.ty)?, formal.ty.clone()));
            }
        }
        for (symbol, ..) in given {
            self.held.forget(symbol);
        }
        self.held.forget(function);
        self.forget(&called.locals);
        Some((result, given_back))
    }

    fn symbol(&self, symbol: SymbolId) -> SymbolRef {
        SymbolRef {
            file: self.typed.file(),
            symbol,
        }
    }

    /// Ends what declares `locals`.
    fn forget(&mut self, locals: &[typed::Data]) {
        for local in locals {
            let symbol = self.symbol(local.symbol);
            self.held.forget(symbol);
        }
    }

    /// Records `nodes`, which stand at `span`, as run by simulation alone;
    /// `None` where they write a signal.
    fn leave_out(&mut self, span: Span, nodes: &[sema::Node]) -> Option<()> {
        let mut names = FxHashSet::default();
        for &node in nodes {
            names_within(self.hir(), node, &mut names);
        }
        let mut found = Gathered::default();
        let file = self.typed.file();
        (self.scopes).gather(Some(self.at), file, self.driver, Some(&names), &mut found);
        if found.writes() {
            return None;
        }
        // Each level of a reset runs what stands outside its branches.
        let source = self.at_span(span);
        if self.left_out.iter().all(|&(at, _)| at != source) {
            self.left_out.push((source, found));
        }
        Some(())
    }

    /// Declares `local`, which is made anew each time where it is
    /// `automatic` though it does not say so.
    fn declare(&mut self, local: &typed::Data, automatic: bool, source: Source) -> Option<()> {
        let SymbolKind::Variable(written) = &self.hir()[local.symbol].kind else {
            return None;
        };
        // One that says nothing is static in a process, unless the module
        // says otherwise.
        let automatic = match written.lifetime {
            Some(lifetime) => lifetime == AUTOMATIC_KW,
            None => automatic,
        };
        let symbol = self.symbol(local.symbol);
        let init = match local.init {
            Some(init) => Some(self.value(init)?),
            None => None,
        };
        let starts = match init {
            _ if automatic => start(&local.ty),
            // A static one is given it once, before anything runs.
            Some(value) if self.values.is_constant(value) => Start::Given(value),
            Some(_) => return self.unlowered(STATIC, source),
            None => Start::Kept,
        };
        self.held.declare(symbol, starts);
        let Some(value) = init.filter(|_| automatic) else {
            return Some(());
        };
        let bits = 0..self.values.width(value);
        self.write(Variable::Local(symbol), Seen::Now, bits, value, source)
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
                        let span = self.hir()[typed[*delays.first()?].hir].span;
                        self.leave_out(span, &nodes)?;
                    }
                    Some(_) => {
                        return self.unlowered("a wait within an assignment", source);
                    }
                }
                let seen = match op {
                    LT_EQ => Seen::Later,
                    _ => Seen::Now,
                };
                let value = match sema::compound(*op) {
                    None => self.value(*rhs)?,
                    Some(op) => self.compound(op, *lhs, *rhs, source)?,
                };
                self.assign(*lhs, seen, value, source)
            }
            ExprKind::Unary { op, operand } | ExprKind::Postfix { op, operand } => {
                let value = self.step(*op, *operand, source)?;
                self.assign(*operand, Seen::Now, value, source)
            }
            ExprKind::Call {
                subroutine: Some(function),
                args,
                ..
            } => self.call(*function, args, true, source).map(|_| ()),
            // `void'(f(x))`
            ExprKind::Cast(call) | ExprKind::Convert { operand: call, .. } => {
                self.expr(stmt, *call, source)
            }
            ExprKind::Call { callee, .. } => match &typed[*callee].kind {
                ExprKind::System(name) if ignored(name) => {
                    self.leave_out(source.span, &[sema::Node::Stmt(typed[stmt].hir)])
                }
                _ => self.uncalled(*callee, source),
            },
            ExprKind::System(name) if ignored(name) => self.leave_out(source.span, &[]),
            _ => None,
        }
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
            return match typed[stmt].kind {
                StmtKind::Case {
                    keyword: RANDCASE_KW,
                    ..
                } => self.stop(Why::NotHardware("a `randcase`"), source),
                _ => self.unlowered("a `case` that matches patterns", source),
            };
        };
        if items.iter().any(|item| !item.locals.is_empty()) {
            return self.unlowered("a pattern's variable", source);
        }
        // A string has no bits to compare, so the constant ones are here.
        let text = self.text(*selector);
        let tested = match text {
            Some(_) => None,
            None => Some(self.value(*selector)?),
        };
        let (mut arms, mut default) = (Vec::new(), None);
        for item in items {
            if item.labels.is_empty() {
                default = Some(item.body);
                continue;
            }
            let mut matched: Option<ValueId> = None;
            for &label in &item.labels {
                let holds = match tested {
                    Some(tested) => self.label(*keyword, *inside, *selector, tested, label)?,
                    None => {
                        let label = self.text(label).or_else(|| {
                            self.width(label)?;
                            None
                        })?;
                        self.values.filled(text.as_ref() == Some(&label), 1, source)
                    }
                };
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
            .map(|(condition, body)| Some((condition, self.branch(body, source)?)))
            .collect::<Option<Vec<_>>>()?;
        let rest = self.branch(rest, source)?;
        (self.held).choose(self.values, &taken, &rest, complete, source);
        Some(())
    }

    fn branch(&mut self, body: Option<StmtId>, source: Source) -> Option<Branch> {
        let open = self.held.open();
        self.held.enter();
        if let Some(body) = body {
            self.stmt(body)?;
        }
        self.held.join_left(self.values, open, source);
        Some(self.held.leave_branch())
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

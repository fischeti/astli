//! Lowers expressions of a typed body to values: what each computes, bottom
//! up, and which bits of which signals a target names. Nothing here knows of
//! nodes. What the variables hold where an expression stands is [`Held`]:
//! outside a process, nothing but the signals.
//!
//! What has no lowering gives `None`, and the values made on the way are
//! the caller's to drop. What stopped it is recorded where it is met, the
//! innermost first, so that what gives up for it need say nothing.

use std::ops::Range;

use astli_sema::typed::{self, ExprId, ExprKind, How, SampledUnread, TypedBody};
use astli_sema::{
    self as sema, Bit, Bits, Construct, Driver, Hir, Holds, Packed, Reason, Shape, StructTy,
    SymbolRef, Ty, Walked,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::FxHashSet;

use crate::assertions::Sampling;
use crate::build::Values;
use crate::frames::{Body, Frames};
use crate::held::{Held, Seen, Track, Variable};
use crate::process::STATIC;
use crate::scopes::{At, Scopes};
use crate::uses::Gathered;
use crate::{Binary, SignalId, Source, Stopped, ValueId, Why};

/// Code as it is run symbolically: an expression by itself, or the
/// statements of a process and of what it calls.
pub(crate) struct Run<'b, 'a> {
    pub scopes: &'b Scopes<'b>,
    pub frames: &'b Frames<'a>,
    /// The scope what runs is seen from.
    pub at: At,
    /// The typed body it stands in: a called function's while that runs.
    pub typed: &'b TypedBody,
    pub walked: &'b Walked<'b>,
    pub values: &'b mut Values,
    /// The first thing that has no lowering, once something has none.
    pub stopped: &'b mut Option<Stopped>,
    pub held: Held,
    /// A signal that other processes write first, and what they leave there.
    pub after: Option<(SignalId, Track)>,
    /// What only simulation runs of it, and what that reads.
    pub left_out: Vec<(Source, Gathered)>,
    /// Signals it wrote bits of that an index picks, holding the rest.
    pub picked: FxHashSet<SignalId>,
    /// The frame it is run for, whose values are its own wherever the
    /// function that computes them stands.
    pub frame: usize,
    /// The process or the function whose statements it runs.
    pub driver: Driver,
    /// The functions being run, outermost first.
    pub calls: Vec<SymbolRef>,
    /// Whether what runs is part of an expression, and so may write only
    /// what it declares.
    pub within: bool,
    /// How many iterations and calls it has run.
    pub steps: u32,
    /// Whether a call was given up halfway, and so the whole run.
    pub stuck: bool,
    /// Where the sampled value functions of an assertion are kept, if what
    /// runs is one's expression; elsewhere they are calls like any other.
    pub sampling: Option<&'b mut Sampling>,
}

/// What an expression that names or selects something reads.
enum Read {
    /// Bits of a variable, which are known before anything runs.
    Bits(Variable, Range<u64>),
    Value(ValueId),
}

/// Where in what it is of a select or a member starts.
enum Start {
    Bit(i128),
    /// At the element an index, and whether that is signed, names.
    Element(ValueId, bool, Position),
}

/// Where a select's first element is, counted in elements from the base's
/// lowest bits: `offset` plus its index, or `offset` less it.
struct Position {
    offset: i128,
    reversed: bool,
    /// How many elements it takes.
    count: u64,
    /// How wide each is.
    element: u64,
}

impl Position {
    fn at(&self, index: i64) -> i128 {
        match self.reversed {
            true => self.offset - i128::from(index),
            false => self.offset + i128::from(index),
        }
    }
}

impl<'b, 'a> Run<'b, 'a> {
    /// What runs in `body`.
    pub fn new(
        scopes: &'b Scopes<'b>,
        body: &Body<'b, 'a>,
        values: &'b mut Values,
        stopped: &'b mut Option<Stopped>,
    ) -> Run<'b, 'a> {
        *stopped = None;
        Run {
            scopes,
            frames: body.frames,
            at: body.at,
            typed: body.typed,
            walked: body.walked,
            values,
            stopped,
            held: Held::default(),
            after: None,
            left_out: Vec::new(),
            picked: FxHashSet::default(),
            frame: body.typed.frame(),
            driver: Driver::Other,
            calls: Vec::new(),
            within: false,
            steps: 0,
            stuck: false,
            sampling: None,
        }
    }

    pub fn hir(&self) -> &'b Hir {
        &self.scopes.elaboration.design()[self.typed.file()]
    }

    pub fn source(&self, expr: ExprId) -> Source {
        self.at_span(self.hir()[self.typed[expr].hir].span)
    }

    pub fn at_span(&self, span: Span) -> Source {
        Source {
            frame: self.frame,
            file: self.typed.file(),
            span,
        }
    }

    /// Gives up for `why`, unless something within gave up before.
    pub fn stop<T>(&mut self, why: Why, source: Source) -> Option<T> {
        self.stopped.get_or_insert(Stopped { why, source });
        None
    }

    /// Gives up for `what`, which astli does not lower.
    pub fn unlowered<T>(&mut self, what: &'static str, source: Source) -> Option<T> {
        self.stop(Why::Unlowered(what), source)
    }

    /// How many bits `expr` has, where it is made of bits.
    pub fn width(&mut self, expr: ExprId) -> Option<u64> {
        let ty = &self.typed[expr].ty;
        match fixed(ty) {
            Some(width) => Some(width),
            None => self.stop(unfixed(self.scopes, ty), self.source(expr)),
        }
    }

    /// What `expr` computes, as wide as its type.
    pub fn value(&mut self, expr: ExprId) -> Option<ValueId> {
        let width = self.width(expr)?;
        // What may be a constant however it is written is asked first, and
        // the rest only where it does not lower, as a call or a real does
        // not: constants lowered fold by themselves.
        let constant = matches!(
            self.typed[expr].kind,
            ExprKind::Literal
                | ExprKind::Name(_)
                | ExprKind::Select { .. }
                | ExprKind::Member { .. }
                | ExprKind::Call { .. }
                | ExprKind::Pattern(_)
        );
        let value = match constant {
            true => self.constant(expr).or_else(|| self.computed(expr)),
            false => self.computed(expr).or_else(|| {
                let constant = self.constant(expr)?;
                // Nor does what stopped it within matter then.
                *self.stopped = None;
                Some(constant)
            }),
        };
        let Some(value) = value else {
            return self.unlowered("this expression", self.source(expr));
        };
        debug_assert_eq!(self.values.width(value), width, "{:?}", self.typed[expr]);
        (self.values.width(value) == width).then_some(value)
    }

    /// Whether `expr` is not zero, one bit.
    pub fn truth(&mut self, expr: ExprId) -> Option<ValueId> {
        let value = self.value(expr)?;
        let source = self.source(expr);
        Some(self.values.truth(value, source))
    }

    /// The value sema gives `expr`, if it is a constant.
    fn known(&self, expr: ExprId) -> Option<sema::Value> {
        if self.stuck {
            return None;
        }
        self.typed.value(self.walked, expr)
    }

    /// The text `expr` is, a constant `string`.
    pub fn text(&self, expr: ExprId) -> Option<Box<[u8]>> {
        match self.known(expr)? {
            sema::Value::String(text) => Some(text),
            _ => None,
        }
    }

    fn integer(&self, expr: ExprId) -> Option<i64> {
        self.known(expr)?.bits()?.to_i64()
    }

    fn constant(&mut self, expr: ExprId) -> Option<ValueId> {
        let value = self.known(expr)?;
        let source = self.source(expr);
        let ty = &self.typed[expr].ty;
        let constant = flat(self.values, &value, ty, source);
        if constant.is_none() && value.bits().is_some_and(floats) {
            return self.unlowered("a `z`", source);
        }
        constant
    }

    /// Gives up for calling what `callee` names, no subroutine of the
    /// module or of a package: a method of an object, or a system task.
    pub fn uncalled<T>(&mut self, callee: ExprId, source: Source) -> Option<T> {
        match &self.typed[callee].kind {
            ExprKind::System(name) if simulated(name) => {
                self.stop(Why::NotHardware("a call only simulation runs"), source)
            }
            ExprKind::System(_) => self.unlowered("this system call", source),
            ExprKind::Member { base, .. } => {
                self.width(*base)?;
                self.unlowered("this method", source)
            }
            _ => self.unlowered("this call", source),
        }
    }

    fn computed(&mut self, expr: ExprId) -> Option<ValueId> {
        let typed = self.typed;
        let at = &typed[expr];
        let source = self.source(expr);
        let width = self.width(expr)?;
        if self.sampling.is_some()
            && let Some(sampled) = typed.sampled(self.walked, expr)
        {
            return self.sample(sampled, width, source);
        }
        Some(match &at.kind {
            ExprKind::Name(_) | ExprKind::Select { .. } | ExprKind::Member { .. } => {
                match self.read(expr, Seen::Now)? {
                    Read::Bits(variable, bits) => self.hold(variable, Seen::Now, bits, source)?,
                    Read::Value(value) => value,
                }
            }
            ExprKind::Unary { op, operand } => {
                let of = self.value(*operand)?;
                self.unary(*op, of, source)?
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(expr, *op, *lhs, *rhs)?,
            ExprKind::Conditional {
                locals,
                condition,
                then_value,
                else_value,
            } => {
                if !locals.is_empty() {
                    return self.unlowered("a pattern's variable", source);
                }
                let select = self.truth(*condition)?;
                // The arm a constant rules out may not lower, as one that
                // selects what the parameters leave out.
                match self.values.known(select).map(|bits| bits.bit(0)) {
                    Some(Bit::One) => self.value(*then_value)?,
                    Some(_) => self.value(*else_value)?,
                    None => {
                        let then = self.value(*then_value)?;
                        let other = self.value(*else_value)?;
                        self.values.mux(select, then, other, source)
                    }
                }
            }
            ExprKind::Call {
                subroutine: Some(function),
                args,
                ..
            } => self.call(*function, args, false, source)??,
            ExprKind::Call { callee, args, .. } => {
                let (ExprKind::System(name), [arg]) = (&typed[*callee].kind, args.as_slice())
                else {
                    return self.uncalled(*callee, source);
                };
                match self.system(name, arg.value, width, source) {
                    Some(value) => value,
                    None => return self.uncalled(*callee, source),
                }
            }
            ExprKind::Concat(parts) => match &at.ty {
                Ty::Packed(_) => {
                    let mut values = Vec::new();
                    for &part in parts {
                        // A replication by zero stands for nothing.
                        if let ExprKind::Replication { count, .. } = typed[part].kind
                            && self.integer(count) == Some(0)
                        {
                            continue;
                        }
                        values.push(self.value(part)?);
                    }
                    self.beside(values, source)?
                }
                // An element each, the first in the lowest bits.
                Ty::Array(_) => {
                    let values = (parts.iter().rev())
                        .map(|&part| self.value(part))
                        .collect::<Option<Vec<_>>>()?;
                    self.beside(values, source)?
                }
                _ => return None,
            },
            ExprKind::Replication { count, concat } => {
                let count = usize::try_from(self.integer(*count)?).ok()?;
                let each = self.value(*concat)?;
                if self.values.width(each).checked_mul(count as u64) != Some(width) {
                    return None;
                }
                self.values.concat(vec![each; count], source)
            }
            ExprKind::Pattern(_) => {
                let mut slots = typed.slots(self.walked, expr)?;
                slots.sort_by_key(|&(low, _)| std::cmp::Reverse(low));
                let values = (slots.into_iter())
                    .map(|(_, value)| self.value(value))
                    .collect::<Option<Vec<_>>>()?;
                self.beside(values, source)?
            }
            // Converted already, but for what changes the signing alone.
            ExprKind::Cast(operand) => self.value(*operand)?,
            ExprKind::Inside { expr: tested, set } => {
                let tested_at = *tested;
                let tested = self.value(tested_at)?;
                let mut found = self.values.filled(false, 1, source);
                for (place, &item) in set.iter().enumerate() {
                    let holds = self.within(tested, tested_at, item)?;
                    found = match place {
                        0 => holds,
                        _ => self.values.binary(Binary::Or, found, holds, source),
                    };
                }
                found
            }
            ExprKind::Stream { op, slice, parts } => {
                self.stream(expr, *op, *slice, parts, source)?
            }
            ExprKind::Convert { operand, how, .. } => {
                let of = self.value(*operand)?;
                self.convert(of, &typed[*operand].ty, &at.ty, *how, source)?
            }
            ExprKind::System(_) => return self.uncalled(expr, source),
            ExprKind::Literal
            | ExprKind::Postfix { .. }
            | ExprKind::Range { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Dist { .. }
            | ExprKind::Constrained { .. }
            | ExprKind::Other(_) => return None,
        })
    }

    /// The call `expr` of a sampled value function, of which `sampled` says
    /// what it samples: a value of its own, that the assertion's list keeps
    /// the sample of.
    fn sample(
        &mut self,
        sampled: Result<typed::Sampled, SampledUnread>,
        width: u64,
        source: Source,
    ) -> Option<ValueId> {
        let sampled = match sampled {
            Ok(sampled) => sampled,
            Err(SampledUnread::ClockingEvent) => {
                return self.unlowered("a sampled value function with a clocking event", source);
            }
            Err(SampledUnread::Cycles) => {
                return self.unlowered(
                    "a sampled value function whose number of cycles is no constant of at least 1",
                    source,
                );
            }
            Err(SampledUnread::Arguments) => {
                return self.unlowered("a sampled value function with other arguments", source);
            }
        };
        let operand = self.value(sampled.operand)?;
        let gate = match sampled.gate {
            Some(gate) => Some(self.truth(gate)?),
            None => None,
        };
        let sampling = self.sampling.as_deref_mut()?;
        let place = sampling.samples.len();
        sampling.samples.push(crate::assertions::Sample {
            function: sampled.function,
            cycles: sampled.cycles,
            operand,
            gate,
            clock: sampling.clock(),
            declared: Vec::new(),
            source,
        });
        Some(self.values.sampled(place, width, source))
    }

    /// `parts` side by side, if there are any.
    fn beside(&mut self, parts: Vec<ValueId>, source: Source) -> Option<ValueId> {
        (!parts.is_empty()).then(|| self.values.concat(parts, source))
    }

    /// What `expr`, a name, a select or a member, reads, of what is `seen`
    /// where it stands. What it is selected by is always read as it is now.
    fn read(&mut self, expr: ExprId, seen: Seen) -> Option<Read> {
        if let Some(variable) = self.variable(expr) {
            return Some(Read::Bits(variable, self.whole(variable, expr)?));
        }
        let typed = self.typed;
        let (ExprKind::Select { base, .. } | ExprKind::Member { base, .. }) = &typed[expr].kind
        else {
            return match (self.constant(expr), &typed[expr].kind) {
                (Some(value), _) => Some(Read::Value(value)),
                (None, ExprKind::Name(symbol)) => {
                    let why = match symbol {
                        Some(_) => Why::Unlowered("a name from outside its module"),
                        // Sema finds nothing by that name.
                        None => Why::Unknown,
                    };
                    self.stop(why, self.source(expr))
                }
                (None, _) => self.value(expr).map(Read::Value),
            };
        };
        let source = self.source(expr);
        let width = fixed(&typed[expr].ty)?;
        let base = self.read(*base, seen)?;
        let start = self.start(expr)?;
        if let (Read::Bits(variable, bits), Start::Bit(low)) = (&base, &start)
            && let Some(low) = u64::try_from(*low).ok()
            && low + width <= bits.end - bits.start
        {
            let low = bits.start + low;
            return Some(Read::Bits(*variable, low..low + width));
        }
        let of = match base {
            Read::Bits(variable, bits) => self.hold(variable, seen, bits, source)?,
            Read::Value(of) => of,
        };
        let value = match (self.outside(expr, source)?, start) {
            (None, Start::Bit(low)) => self.values.window(of, low, width, source),
            (None, Start::Element(index, signed, position)) => {
                let row = position.element;
                let (of, index, _) = self.aim(of, index, signed, position, source)?;
                self.values.pick(of, index, row, width, source)
            }
            (Some(outside), start) => self.rows(of, &start, width, outside, source)?,
        };
        Some(Read::Value(match typed[expr].ty.four_state() {
            true => value,
            false => self.values.settled(value, source),
        }))
    }

    /// What a row that `expr` selects of an array holds where the array has
    /// none there, if a member declared with a value makes it more than an
    /// `x` or a 0; `None` within where it is no more, and around that where
    /// it is not known.
    fn outside(&mut self, expr: ExprId, source: Source) -> Option<Option<ValueId>> {
        let typed = self.typed;
        let ExprKind::Select { base, .. } = typed[expr].kind else {
            return Some(None);
        };
        match &typed[base].ty {
            Ty::Array(array) if array.element.holds_initial() => {
                let value = initial(self.values, &array.element, source);
                match value {
                    None => self.unlowered("a struct member's initial value", source),
                    value => Some(value),
                }
            }
            _ => Some(None),
        }
    }

    /// The `width` bits of the array `of` from `start` up, a row at a time,
    /// each `outside` where the array has none there.
    fn rows(
        &mut self,
        of: ValueId,
        start: &Start,
        width: u64,
        outside: ValueId,
        source: Source,
    ) -> Option<ValueId> {
        let row = self.values.width(outside);
        let mut rows = Vec::new();
        for k in (0..width / row).rev() {
            rows.push(match *start {
                Start::Bit(low) => {
                    let low = low + i128::from(k * row);
                    match 0 <= low && low < self.values.width(of).into() {
                        true => self.values.extract(of, low as u64, row, source),
                        false => outside,
                    }
                }
                Start::Element(index, signed, ref position) => {
                    let one = Position {
                        offset: position.offset + i128::from(k),
                        count: 1,
                        ..*position
                    };
                    let (of, index, _) = self.aim(of, index, signed, one, source)?;
                    let picked = self.values.pick(of, index, row, row, source);
                    let has = self.values.width(of) / row;
                    match self.values.inside(index, has, source) {
                        Some(inside) => self.values.mux(inside, picked, outside, source),
                        None => picked,
                    }
                }
            });
        }
        Some(self.values.concat(rows, source))
    }

    /// Where `expr`, a select or a member, starts in what it is of.
    fn start(&mut self, expr: ExprId) -> Option<Start> {
        let typed = self.typed;
        let (base, index, range) = match &typed[expr].kind {
            ExprKind::Member { base, name } => {
                return Some(Start::Bit(member(&typed[*base].ty, name)?.0.into()));
            }
            ExprKind::Select { base, index, range } => (*base, *index, *range),
            _ => return None,
        };
        let position = self.position(&typed[base].ty, &typed[expr].ty, range)?;
        let element = i128::from(position.element);
        if let Some((COLON, end)) = range {
            let first = self.integer(index)?.min(self.integer(end)?);
            return Some(Start::Bit(position.at(first) * element));
        }
        let signed = typed[index].ty.packed()?.signed;
        let at = self.value(index)?;
        let Some(known) = self.values.known(at) else {
            return Some(Start::Element(at, signed, position));
        };
        Some(Start::Bit(
            match known.clone().with_signed(signed).to_i64() {
                Some(index) => position.at(index) * element,
                // Too large for an index is past every bound.
                None => i64::MAX.into(),
            },
        ))
    }

    /// What the `bits` of `variable` hold, of what is `seen` there.
    pub fn hold(
        &mut self,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        let value = (self.held).read(self.values, variable, seen, bits, source);
        if value.is_none() {
            let why = match variable {
                Variable::Signal(_) => CLOCK_READ,
                _ => Why::Unlowered("a block's variable that is read before it is written"),
            };
            return self.stop(why, source);
        }
        value
    }

    /// All the bits of `variable`, which `expr` names.
    fn whole(&mut self, variable: Variable, expr: ExprId) -> Option<Range<u64>> {
        let width = self.width(expr)?;
        // An `extern` module's interface port may be of another body.
        if let Variable::Signal(signal) = variable
            && self.scopes.signals[signal.index()].width() != Some(width)
        {
            return None;
        }
        Some(0..width)
    }

    /// The variable `expr`, a name or an interface's member, is.
    fn variable(&self, expr: ExprId) -> Option<Variable> {
        match &self.typed[expr].kind {
            ExprKind::Name(Some(symbol)) if self.held.declares(*symbol) => {
                return Some(Variable::Local(*symbol));
            }
            ExprKind::Name(_) => {}
            ExprKind::Member { base, .. } if matches!(self.typed[*base].ty, Ty::Interface(_)) => {}
            _ => return None,
        }
        self.signal(expr).map(Variable::Signal)
    }

    fn signal(&self, expr: ExprId) -> Option<SignalId> {
        self.scopes
            .signal_at(self.at, self.typed.file(), self.typed[expr].hir)
    }

    // ----------------------------------------------------------- operators

    fn unary(&mut self, op: SyntaxKind, of: ValueId, source: Source) -> Option<ValueId> {
        let values = &mut *self.values;
        let width = values.width(of);
        let reduced = match op {
            PLUS => return Some(of),
            MINUS => {
                let zero = values.filled(false, width, source);
                return Some(values.binary(Binary::Sub, zero, of, source));
            }
            TILDE => return Some(values.not(of, source)),
            BANG | PIPE | TILDE_PIPE => values.truth(of, source),
            AMP | TILDE_AMP if width == 1 => of,
            AMP | TILDE_AMP => {
                let ones = values.filled(true, width, source);
                values.binary(Binary::Eq, of, ones, source)
            }
            CARET | TILDE_CARET | CARET_TILDE => values.parity(of, source),
            _ => return None,
        };
        Some(match op {
            BANG | TILDE_AMP | TILDE_PIPE | TILDE_CARET | CARET_TILDE => {
                values.not(reduced, source)
            }
            _ => reduced,
        })
    }

    fn binary(
        &mut self,
        expr: ExprId,
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    ) -> Option<ValueId> {
        let source = self.source(expr);
        match op {
            AMP_AMP | AMP_AMP_AMP | PIPE_PIPE | MINUS_GT | LT_MINUS_GT => {
                return self.logical(op, lhs, rhs, source);
            }
            LT_LT | LT_LT_LT | GT_GT | GT_GT_GT => {
                let signed = self.signed(lhs);
                let (of, amount) = (self.value(lhs)?, self.value(rhs)?);
                return self.shift(op, of, amount, signed, source);
            }
            STAR_STAR => {
                let signs = (self.signed(lhs), self.signed(rhs));
                let (of, power) = (self.value(lhs)?, self.value(rhs)?);
                return self.power(of, power, signs, source);
            }
            EQ_EQ_QUESTION | BANG_EQ_QUESTION => {
                let tested = self.value(lhs)?;
                let holds = self.matches(tested, rhs, source)?;
                return Some(match op {
                    EQ_EQ_QUESTION => holds,
                    _ => self.values.not(holds, source),
                });
            }
            EQ_EQ_EQ | BANG_EQ_EQ => {
                if let Some(holds) = self.same(lhs, rhs) {
                    // As with `$isunknown`: the reader has to see the test.
                    if self.sampling.is_some()
                        && (self.known(lhs).is_none() || self.known(rhs).is_none())
                    {
                        return self.unlowered(
                            "a comparison with an `x` or a `z`, which a graph without one cannot make",
                            source,
                        );
                    }
                    let bit = holds == (op == EQ_EQ_EQ);
                    return Some(self.values.filled(bit, 1, source));
                }
            }
            _ => {}
        }
        let signed = self.signed(lhs) && self.signed(rhs);
        let (left, right) = (self.value(lhs)?, self.value(rhs)?);
        self.operate(op, left, right, signed, source)
    }

    fn signed(&self, expr: ExprId) -> bool {
        self.typed[expr].ty.packed().is_some_and(|ty| ty.signed)
    }

    /// `op`, which is neither logical nor a shift, on two values, `signed`
    /// if both are.
    fn operate(
        &mut self,
        op: SyntaxKind,
        left: ValueId,
        right: ValueId,
        signed: bool,
        source: Source,
    ) -> Option<ValueId> {
        let pick = |unsigned, with_sign| if signed { with_sign } else { unsigned };
        // Each with whether its operands are swapped and its result inverted.
        let (op, swapped, inverted) = match op {
            EQ_EQ | EQ_EQ_EQ => (Binary::Eq, false, false),
            BANG_EQ | BANG_EQ_EQ => (Binary::Ne, false, false),
            PLUS => (Binary::Add, false, false),
            MINUS => (Binary::Sub, false, false),
            STAR => (Binary::Mul, false, false),
            SLASH => (pick(Binary::DivU, Binary::DivS), false, false),
            PERCENT => (pick(Binary::RemU, Binary::RemS), false, false),
            AMP => (Binary::And, false, false),
            PIPE => (Binary::Or, false, false),
            CARET => (Binary::Xor, false, false),
            CARET_TILDE | TILDE_CARET => (Binary::Xor, false, true),
            LT => (pick(Binary::LtU, Binary::LtS), false, false),
            LT_EQ => (pick(Binary::LeU, Binary::LeS), false, false),
            GT => (pick(Binary::LtU, Binary::LtS), true, false),
            GT_EQ => (pick(Binary::LeU, Binary::LeS), true, false),
            _ => return None,
        };
        if self.values.width(left) != self.values.width(right) {
            return None;
        }
        let (left, right) = if swapped {
            (right, left)
        } else {
            (left, right)
        };
        let value = self.values.binary(op, left, right, source);
        Some(match inverted {
            true => self.values.not(value, source),
            false => value,
        })
    }

    /// Whether `lhs === rhs`, where an `x` or a `z` one of them writes
    /// decides it: no signal holds one.
    fn same(&self, lhs: ExprId, rhs: ExprId) -> Option<bool> {
        let bits = |expr| self.known(expr).and_then(|it| it.bits().cloned());
        match (bits(lhs), bits(rhs)) {
            (Some(a), Some(b)) => Some(a.case_eq(&b)),
            (Some(it), None) | (None, Some(it)) if it.has_unknown() => Some(false),
            _ => None,
        }
    }

    fn logical(
        &mut self,
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
        source: Source,
    ) -> Option<ValueId> {
        let left = self.truth(lhs)?;
        // Where a constant decides, the other side may not lower.
        let known = self.values.known(left).map(|bits| bits.bit(0) == Bit::One);
        match (op, known) {
            (AMP_AMP | AMP_AMP_AMP, Some(false)) | (PIPE_PIPE, Some(true)) => return Some(left),
            (MINUS_GT, Some(false)) => return Some(self.values.filled(true, 1, source)),
            _ => {}
        }
        let right = self.truth(rhs)?;
        let values = &mut *self.values;
        // Nor does the other side matter where the right one decides.
        let known = values.known(right).map(|bits| bits.bit(0) == Bit::One);
        if let (AMP_AMP | AMP_AMP_AMP, Some(false)) | (PIPE_PIPE | MINUS_GT, Some(true)) =
            (op, known)
        {
            return Some(right);
        }
        Some(match op {
            PIPE_PIPE => values.binary(Binary::Or, left, right, source),
            MINUS_GT => {
                let left = values.not(left, source);
                values.binary(Binary::Or, left, right, source)
            }
            LT_MINUS_GT => values.binary(Binary::Eq, left, right, source),
            _ => values.binary(Binary::And, left, right, source),
        })
    }

    /// `of` to the power of `to`, each with whether it is signed.
    fn power(
        &mut self,
        of: ValueId,
        to: ValueId,
        signed: (bool, bool),
        source: Source,
    ) -> Option<ValueId> {
        let values = &mut *self.values;
        let width = values.width(of);
        let one = values.filled(true, 1, source);
        let one = values.resize(one, width, false, source);
        let base = values.known(of).map(|of| of.clone().with_signed(signed.0));
        if let Some(base) = base {
            if let Some(to) = values.known(to) {
                let raised = base.pow(&to.clone().with_signed(signed.1));
                return Some(match raised.has_unknown() {
                    true => values.undef(width, source),
                    false => values.constant(raised, source),
                });
            }
            if base.to_i64() == Some(2) {
                // A negative power is 0, as a shift by what its bits are is.
                let to = values.resize(to, width.max(values.width(to)), signed.1, source);
                return self.shift(LT_LT, one, to, false, source);
            }
        }
        // A factor for each bit of the exponent, squared from one to the next.
        let (mut square, mut raised) = (of, one);
        for bit in 0..values.width(to) {
            if bit > 0 {
                square = values.binary(Binary::Mul, square, square, source);
            }
            let taken = values.extract(to, bit, 1, source);
            let factor = values.mux(taken, square, one, source);
            raised = match (raised == one, factor == one) {
                (true, _) => factor,
                (_, true) => raised,
                _ => values.binary(Binary::Mul, raised, factor, source),
            };
        }
        if !signed.1 {
            return Some(raised);
        }
        // To a negative power 1 stays, -1 is 1 where that is even, and any
        // other is 0. That includes 0, of which the source defines none.
        let mut unit = values.binary(Binary::Eq, of, one, source);
        if signed.0 {
            let minus_one = values.filled(true, width, source);
            let is = values.binary(Binary::Eq, of, minus_one, source);
            unit = values.binary(Binary::Or, unit, is, source);
        }
        let odd = values.extract(to, 0, 1, source);
        let kept = values.mux(odd, of, one, source);
        let zero = values.filled(false, width, source);
        let inverse = values.mux(unit, kept, zero, source);
        let negative = values.extract(to, values.width(to) - 1, 1, source);
        Some(values.mux(negative, inverse, raised, source))
    }

    /// A shift, its amount brought to the width of what it shifts, `signed`
    /// if that is.
    fn shift(
        &mut self,
        op: SyntaxKind,
        of: ValueId,
        amount: ValueId,
        signed: bool,
        source: Source,
    ) -> Option<ValueId> {
        let signed = op == GT_GT_GT && signed;
        let op = match op {
            LT_LT | LT_LT_LT => Binary::Shl,
            _ if signed => Binary::ShrS,
            _ => Binary::ShrU,
        };
        let values = &mut *self.values;
        let width = values.width(of);
        if values.width(amount) <= width {
            let amount = values.resize(amount, width, false, source);
            return Some(values.binary(op, of, amount, source));
        }
        if let Some(known) = values.known(amount) {
            // Whatever does not fit shifts all of it out, as the most that
            // fits does.
            let kept = known.resize(u32::try_from(width).ok()?);
            let amount = match kept.needed() < known.needed() {
                true => values.filled(true, width, source),
                false => values.constant(kept, source),
            };
            return Some(values.binary(op, of, amount, source));
        }
        let wide = values.width(amount);
        let of = values.resize(of, wide, signed, source);
        let shifted = values.binary(op, of, amount, source);
        Some(values.extract(shifted, 0, width, source))
    }

    /// Whether `tested`, the selector of a `case` with `keyword`, or `case …
    /// inside`, matches `label`.
    pub fn label(
        &mut self,
        keyword: SyntaxKind,
        inside: bool,
        selector: ExprId,
        tested: ValueId,
        label: ExprId,
    ) -> Option<ValueId> {
        if inside {
            return self.within(tested, selector, label);
        }
        let source = self.source(label);
        let known = self.known(label).and_then(|it| it.bits().cloned());
        if let Some(bits) = known.filter(Bits::has_unknown) {
            // A bit no `casez` or `casex` lets be anything is one no signal
            // holds.
            let never = (0..bits.width()).any(|bit| match bits.bit(bit) {
                Bit::X => keyword != CASEX_KW,
                Bit::Z => !matches!(keyword, CASEX_KW | CASEZ_KW),
                _ => false,
            });
            if never {
                return Some(self.values.filled(false, 1, source));
            }
        }
        self.matches(tested, label, source)
    }

    /// Whether `tested` equals `pattern`, in which an `x` or a `z` matches
    /// any bit.
    fn matches(&mut self, tested: ValueId, pattern: ExprId, source: Source) -> Option<ValueId> {
        let known = self.known(pattern).and_then(|it| it.bits().cloned());
        let Some(bits) = known.filter(Bits::has_unknown) else {
            let pattern = self.value(pattern)?;
            if self.values.width(tested) != self.values.width(pattern) {
                return None;
            }
            return Some(self.values.binary(Binary::Eq, tested, pattern, source));
        };
        let of = |f: &dyn Fn(Bit) -> bool| {
            let bits: Vec<Bits> = (0..bits.width())
                .rev()
                .map(|index| Bits::bit_value(f(bits.bit(index)).into()))
                .collect();
            Bits::concat(&bits)
        };
        let mask = of(&|bit| matches!(bit, Bit::Zero | Bit::One));
        let wanted = of(&|bit| bit == Bit::One);
        if self.values.width(tested) != u64::from(mask.width()) {
            return None;
        }
        let mask = self.values.constant(mask, source);
        let wanted = self.values.constant(wanted, source);
        let kept = self.values.binary(Binary::And, tested, mask, source);
        Some(self.values.binary(Binary::Eq, kept, wanted, source))
    }

    /// Whether `tested`, the value of `tested_at`, is in `item` of an
    /// `inside` set.
    fn within(&mut self, tested: ValueId, tested_at: ExprId, item: ExprId) -> Option<ValueId> {
        let typed = self.typed;
        let source = self.source(item);
        let ty = &typed[tested_at].ty;
        match &typed[item].kind {
            ExprKind::Range { op: COLON, lo, hi } => {
                let op = match ty.packed()?.signed {
                    true => Binary::LeS,
                    false => Binary::LeU,
                };
                let mut bounds = Vec::new();
                for (bound, above) in [(*lo, true), (*hi, false)] {
                    if self.open(bound) {
                        continue;
                    }
                    let bound = self.value(bound)?;
                    let (a, b) = if above {
                        (bound, tested)
                    } else {
                        (tested, bound)
                    };
                    bounds.push(self.values.binary(op, a, b, source));
                }
                Some(match bounds[..] {
                    [] => self.values.filled(true, 1, source),
                    [only] => only,
                    [lo, hi, ..] => self.values.binary(Binary::And, lo, hi, source),
                })
            }
            ExprKind::Range { .. } => None,
            _ if matches!(typed[item].ty, Ty::Packed(_)) => self.matches(tested, item, source),
            // An array's elements, each compared as an item is.
            _ => {
                let Ty::Array(array) = &typed[item].ty else {
                    return None;
                };
                let element = array.element.packed()?;
                let (width, signed) = (u64::from(element.width), ty.packed()?.signed);
                let of = self.value(item)?;
                let values = &mut *self.values;
                let mut found = None;
                for low in (0..values.width(of)).step_by(width as usize) {
                    let member = values.extract(of, low, width, source);
                    let member = values.resize(member, values.width(tested), signed, source);
                    let holds = values.binary(Binary::Eq, tested, member, source);
                    found = Some(match found {
                        None => holds,
                        Some(found) => values.binary(Binary::Or, found, holds, source),
                    });
                }
                found
            }
        }
    }

    /// Whether `bound` is a `$`, which leaves a range open.
    fn open(&self, bound: ExprId) -> bool {
        let hir = self.hir();
        matches!(
            hir[self.typed[bound].hir].kind,
            sema::ExprKind::Keyword(DOLLAR)
        )
    }

    fn system(&mut self, name: &str, arg: ExprId, width: u64, source: Source) -> Option<ValueId> {
        // An assertion checks for an `x`, which no signal of a two-state graph
        // holds, and the test would be 0 for any signal: a reader could not
        // tell that it stood there.
        if name == "$isunknown" && self.sampling.is_some() {
            return self.unlowered(
                "`$isunknown`, which a graph without an `x` cannot test",
                source,
            );
        }
        let of = self.value(arg)?;
        let values = &mut *self.values;
        Some(match name {
            "$signed" | "$unsigned" => of,
            // No signal holds an `x`.
            "$isunknown" => values.filled(false, 1, source),
            "$countones" | "$onehot" | "$onehot0" => {
                let bits = values.width(of);
                let wide = match name {
                    "$countones" => width,
                    _ => u64::from(u64::BITS - bits.leading_zeros()).max(2),
                };
                let mut sum = values.filled(false, wide, source);
                for low in 0..bits {
                    let bit = values.extract(of, low, 1, source);
                    let bit = values.resize(bit, wide, false, source);
                    sum = match low {
                        0 => bit,
                        _ => values.binary(Binary::Add, sum, bit, source),
                    };
                }
                let op = match name {
                    "$countones" => return Some(sum),
                    "$onehot" => Binary::Eq,
                    _ => Binary::LeU,
                };
                let one = Bits::from_u64(u32::try_from(wide).ok()?, false, 1);
                let one = values.constant(one, source);
                values.binary(op, sum, one, source)
            }
            _ => return None,
        })
    }

    // ------------------------------------------------------------- selects

    /// Where `[index]` or `[index op end]` of a value of type `ty`, giving
    /// one of type `selected`, starts.
    fn position(
        &self,
        ty: &Ty,
        selected: &Ty,
        range: Option<(SyntaxKind, ExprId)>,
    ) -> Option<Position> {
        // The bound whose element has the lowest bits, and whether a greater
        // index has lower ones.
        let (lowest, reversed, element) = match ty {
            Ty::Packed(packed) => {
                let (left, right) = packed.range()?;
                (right, left < right, u64::from(packed.element().width))
            }
            Ty::Array(array) => (
                array.left,
                array.left >= array.right,
                fixed(&array.element)?,
            ),
            _ => return None,
        };
        let count = fixed(selected)? / element;
        // How far the lowest index taken is below the one written.
        let below = match range {
            Some((MINUS_COLON, _)) => i128::from(count) - 1,
            _ => 0,
        };
        let lowest = i128::from(lowest);
        let offset = match reversed {
            // The element of the highest index has the lowest bits.
            true => lowest + below - (i128::from(count) - 1),
            false => -lowest - below,
        };
        Some(Position {
            offset,
            reversed,
            count,
            element,
        })
    }

    /// Where the elements at `position` of the index `at` are in `of`: the
    /// index taken to the row it means at a width where none it can hold
    /// wraps around to a row `of` has, and `of` with as many undefined bits
    /// below it as is given last.
    fn aim(
        &mut self,
        mut of: ValueId,
        at: ValueId,
        signed: bool,
        mut position: Position,
        source: Source,
    ) -> Option<(ValueId, ValueId, u64)> {
        let mut under = 0;
        let values = &mut *self.values;
        let has = values.width(at);
        // The index's least and greatest value; one wider than any size is
        // taken for one that is not, at a width that holds it too.
        let bits = has.min(64) as u32;
        let (least, greatest) = match signed {
            true => (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1),
            false => (0, (1i128 << bits) - 1),
        };
        let reach = |position: &Position| match position.reversed {
            true => (position.offset - greatest, position.offset - least),
            false => (position.offset + least, position.offset + greatest),
        };
        // Elements below the first are undefined, but those a slice takes
        // beside them are not.
        if position.count > 1 && reach(&position).0 < 0 {
            let below = position.count - 1;
            under = below * position.element;
            let undefined = values.undef(under, source);
            of = values.concat(vec![of, undefined], source);
            position.offset += i128::from(below);
        }
        let (first, last) = reach(&position);
        let rows = i128::from(values.width(of) / position.element);
        // What is below the first must wrap to past the end.
        let wrapped = match first < 0 {
            true => rows - 1 - first,
            false => 0,
        };
        let most = wrapped.max(last).max(0);
        let needed = u64::from(i128::BITS - most.leading_zeros());
        let width = needed.max(has) + has.saturating_sub(64);
        let mut index = values.resize(at, width, signed, source);
        let small = u32::try_from(width).ok()?;
        let offset = i64::try_from(position.offset).ok()?;
        if position.reversed || offset != 0 {
            let offset = values.constant(Bits::from_i64(small, false, offset), source);
            index = match position.reversed {
                true => values.binary(Binary::Sub, offset, index, source),
                false => values.binary(Binary::Add, index, offset, source),
            };
        }
        Some((of, index, under))
    }

    // --------------------------------------------------------- conversions

    fn stream(
        &mut self,
        expr: ExprId,
        op: SyntaxKind,
        slice: Option<ExprId>,
        parts: &[ExprId],
        source: Source,
    ) -> Option<ValueId> {
        let mut values = Vec::new();
        for &part in parts {
            let of = self.value(part)?;
            values.push(streamed(self.values, of, &self.typed[part].ty, source)?);
        }
        let stream = self.beside(values, source)?;
        if op == GT_GT {
            return Some(stream);
        }
        let hir = self.hir();
        let written = match (&hir[self.typed[expr].hir].kind, slice) {
            (_, Some(slice)) => Some(self.typed[slice].hir),
            (sema::ExprKind::Stream { slice, .. }, None) => *slice,
            _ => None,
        };
        let size = match written {
            Some(slice) => self.walked.slice_size(slice)?,
            None => 1,
        };
        let width = self.values.width(stream);
        let blocks = (0..width)
            .step_by(usize::try_from(size).ok()?)
            .map(|low| {
                let size = size.min(width - low);
                self.values.extract(stream, low, size, source)
            })
            .collect();
        self.beside(blocks, source)
    }

    /// `of`, of type `from`, converted to `to`.
    pub fn convert(
        &mut self,
        of: ValueId,
        from: &Ty,
        to: &Ty,
        how: How,
        source: Source,
    ) -> Option<ValueId> {
        let width = fixed(to)?;
        let of = match from.four_state() && !to.four_state() {
            true => self.values.settled(of, source),
            false => of,
        };
        let has = self.values.width(of);
        match (from, to) {
            (Ty::Packed(from), Ty::Packed(to)) => match how {
                How::Operand => Some(self.values.resize(of, width, to.signed, source)),
                How::Given => Some(self.values.resize(of, width, from.signed, source)),
                How::Stream if has == width => Some(of),
                How::Stream if has < width => {
                    let zeros = self.values.filled(false, width - has, source);
                    Some(self.values.concat(vec![of, zeros], source))
                }
                // What it is unpacked into takes its leftmost bits.
                How::Unpacked if has >= width => {
                    Some(self.values.extract(of, has - width, width, source))
                }
                How::Stream | How::Unpacked => None,
            },
            _ if how == How::Unpacked || has != width => None,
            // A cast of an aggregate takes its bits as a stream does.
            (Ty::Array(_) | Ty::Struct(_), Ty::Packed(_)) => {
                streamed(self.values, of, from, source)
            }
            // Elements in order, whatever their indices.
            (Ty::Array(_), Ty::Array(_)) => Some(of),
            (Ty::Struct(from), Ty::Struct(to)) if from == to => Some(of),
            _ => None,
        }
    }

    /// What the compound assignment `lhs op= rhs`, whose operator is `op`,
    /// gives `lhs`.
    pub fn compound(
        &mut self,
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
        source: Source,
    ) -> Option<ValueId> {
        let typed = self.typed;
        let (target, given) = (typed[lhs].ty.packed()?, &typed[rhs].ty);
        let (left, right) = (self.value(lhs)?, self.value(rhs)?);
        if let LT_LT | LT_LT_LT | GT_GT | GT_GT_GT = op {
            return self.shift(op, left, right, target.signed, source);
        }
        // The right side is at the type both are computed at.
        let at = given.packed()?;
        if at.width < target.width {
            return None;
        }
        let left = self.convert(left, &typed[lhs].ty, given, How::Operand, source)?;
        let value = self.operate(op, left, right, at.signed, source)?;
        let width = u64::from(target.width);
        (self.values.width(value) >= width).then(|| self.values.extract(value, 0, width, source))
    }

    /// `of` and one more, or one less.
    pub fn step(&mut self, op: SyntaxKind, of: ExprId, source: Source) -> Option<ValueId> {
        let op = match op {
            PLUS_PLUS => Binary::Add,
            MINUS_MINUS => Binary::Sub,
            _ => return None,
        };
        let width = self.typed[of].ty.packed()?.width;
        let of = self.value(of)?;
        let one = self
            .values
            .constant(Bits::from_u64(width, false, 1), source);
        Some(self.values.binary(op, of, one, source))
    }

    // ------------------------------------------------------------- targets

    /// The bits `expr`, a target outside a process, names, the most
    /// significant first: `None` where an index is no constant or is outside
    /// its bounds, or it is no signal of the module.
    pub fn target(&mut self, expr: ExprId) -> Option<Vec<(SignalId, Range<u64>)>> {
        let mut target = Vec::new();
        for part in self.parts(expr)? {
            self.width(part)?;
            match self.read(part, Seen::Now)? {
                Read::Bits(Variable::Signal(signal), bits) => target.push((signal, bits)),
                _ => {
                    let what = "a target that an index picks outside a process";
                    return self.unlowered(what, self.source(part));
                }
            }
        }
        Some(target)
    }

    /// What `expr`, a target, is a concatenation of, or itself.
    fn parts(&self, expr: ExprId) -> Option<Vec<ExprId>> {
        let (ExprKind::Concat(parts)
        | ExprKind::Stream {
            op: GT_GT, parts, ..
        }) = &self.typed[expr].kind
        else {
            return Some(vec![expr]);
        };
        self.typed[expr].ty.packed()?;
        let parts = parts.iter().map(|&part| {
            self.typed[part].ty.packed()?;
            self.parts(part)
        });
        Some(parts.collect::<Option<Vec<_>>>()?.concat())
    }

    /// Gives `target` the value `value`.
    pub fn assign(
        &mut self,
        target: ExprId,
        seen: Seen,
        value: ValueId,
        source: Source,
    ) -> Option<()> {
        let parts = (self.parts(target)?.into_iter())
            .map(|part| Some((part, self.width(part)?)))
            .collect::<Option<Vec<_>>>()?;
        let mut low = self.values.width(value);
        if parts.iter().map(|(_, width)| width).sum::<u64>() != low {
            return None;
        }
        for (part, width) in parts {
            low -= width;
            let value = self.values.extract(value, low, width, source);
            self.give(part, seen, 0, value, source)?;
        }
        Some(())
    }

    /// Gives the bits of `target`, no concatenation, from `low` up the value
    /// `value`. Where an index picks its bits, what they are part of is given
    /// what it holds with them replaced.
    fn give(
        &mut self,
        target: ExprId,
        seen: Seen,
        low: u64,
        value: ValueId,
        source: Source,
    ) -> Option<()> {
        let width = self.values.width(value);
        if let Some(variable) = self.variable(target) {
            let first = self.whole(variable, target)?.start + low;
            return self.write(variable, seen, first..first + width, value, source);
        }
        let (ExprKind::Select { base, .. } | ExprKind::Member { base, .. }) =
            self.typed[target].kind
        else {
            return None;
        };
        let within = self.read(base, seen)?;
        let (index, signed, position) = match self.start(target)? {
            Start::Bit(at) => {
                // What is outside its bounds is not written.
                let (has, at) = (self.width(base)?.into(), at + i128::from(low));
                let from = at.clamp(0, has);
                let to = (at + i128::from(width)).clamp(0, has);
                if from == to {
                    return Some(());
                }
                let (skipped, taken) = ((from - at) as u64, (to - from) as u64);
                let value = self.values.extract(value, skipped, taken, source);
                return self.give(base, seen, from as u64, value, source);
            }
            Start::Element(index, signed, position) => (index, signed, position),
        };
        let of = match within {
            Read::Bits(variable, bits) => {
                match (self.held).around(self.values, variable, seen, bits.clone(), source) {
                    Some(value) => value,
                    None => {
                        let start = (index, signed, position);
                        return self.give_member(variable, seen, bits, start, low, value, source);
                    }
                }
            }
            Read::Value(of) => of,
        };
        let (has, row) = (self.values.width(of), position.element);
        let (of, index, under) = self.aim(of, index, signed, position, source)?;
        let put = self.values.put(of, index, row, low, value, source);
        let value = self.values.extract(put, under, has, source);
        self.give(base, seen, 0, value, source)
    }

    /// Gives the bits from `low` up of the element of `bits` that an index
    /// picks the value `value`, where only those bits of each element are
    /// written so far. The others, as another member of a struct, are left
    /// to what else drives them.
    #[allow(clippy::too_many_arguments)]
    fn give_member(
        &mut self,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        (index, signed, mut position): (ValueId, bool, Position),
        low: u64,
        value: ValueId,
        source: Source,
    ) -> Option<()> {
        let width = self.values.width(value);
        let mut rows = Vec::new();
        if position.count == 1 && low + width <= position.element {
            let starts = bits.step_by(position.element as usize);
            rows.extend(starts.map(|start| start + low..start + low + width));
        }
        let held = (rows.iter().rev())
            .map(|bits| (self.held).around(self.values, variable, seen, bits.clone(), source))
            .collect::<Option<Vec<_>>>();
        let Some(held) = held.filter(|held| !held.is_empty()) else {
            let what = "a write to bits that an index picks where no clock holds the rest";
            return self.unlowered(what, source);
        };
        let of = self.values.concat(held, source);
        position.element = width;
        let (of, index, _) = self.aim(of, index, signed, position, source)?;
        let put = self.values.put(of, index, width, 0, value, source);
        for (row, bits) in (0..).zip(rows) {
            let value = self.values.extract(put, row * width, width, source);
            self.write(variable, seen, bits, value, source)?;
        }
        Some(())
    }

    pub fn write(
        &mut self,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        value: ValueId,
        source: Source,
    ) -> Option<()> {
        let allowed = match variable {
            // What a block's own variable holds after the process is seen by
            // its next run alone.
            Variable::Local(_) => seen == Seen::Now,
            _ => !self.within,
        };
        if !allowed {
            let what = match variable {
                Variable::Local(_) => "a nonblocking assignment to a block's variable",
                _ => "a function that writes a signal within an expression",
            };
            return self.unlowered(what, source);
        }
        if self.held.keeps(variable) {
            return self.unlowered(STATIC, source);
        }
        (self.held).write(self.values, variable, seen, bits, value, source);
        Some(())
    }
}

/// How many bits a value of type `ty` has, where it is made of bits: not a
/// real, nor what has no fixed size.
pub(crate) fn fixed(ty: &Ty) -> Option<u64> {
    fn integral(ty: &Ty) -> bool {
        match ty {
            Ty::Packed(_) => true,
            Ty::Array(array) => integral(&array.element),
            Ty::Struct(ty) => ty.members.iter().all(|member| integral(&member.ty)),
            _ => false,
        }
    }
    ty.bits().filter(|&bits| bits > 0 && integral(ty))
}

/// Why the process does not lower as run for one of two edges as its clock:
/// it reads that signal, so it may be the other.
pub(crate) const CLOCK_READ: Why = Why::Unlowered("a clock that its process reads");

/// Why what is of type `ty`, which is not [`fixed`], is not lowered.
fn unfixed(scopes: &Scopes, ty: &Ty) -> Why {
    match ty {
        Ty::Real { .. } => Why::NotHardware("a real number"),
        Ty::String => Why::NotHardware("a string"),
        Ty::Dynamic(ty) if ty.queue => Why::NotHardware("a queue"),
        Ty::Dynamic(_) => Why::NotHardware("a dynamic array"),
        Ty::Associative(_) => Why::NotHardware("an associative array"),
        Ty::Class(_) | Ty::Null => Why::NotHardware("a handle to an object"),
        Ty::Array(array) if fixed(&array.element).is_none() => unfixed(scopes, &array.element),
        Ty::Struct(of) => (of.members.iter().find(|member| fixed(&member.ty).is_none()))
            .map_or(UNSIZED, |member| unfixed(scopes, &member.ty)),
        Ty::Unknown(unknown) => match unknown.reason() {
            Reason::Opaque(file, region)
                if scopes.elaboration.design()[file][region].holds == Holds::Code =>
            {
                Why::Unknown
            }
            Reason::Unresolved | Reason::Twice(_) | Reason::Unset => Why::Unknown,
            Reason::Unmodelled(Construct::Syntax(EVENT_KW)) => Why::NotHardware("a named event"),
            _ => Why::Unlowered("what astli gives no type"),
        },
        Ty::Packed(_) | Ty::Array(_) | Ty::Interface(_) => UNSIZED,
    }
}

const UNSIZED: Why = Why::Unlowered("what has no size in bits");

/// Whether the system function `name` gives what only a simulation has: its
/// time, a file, a random number or a flag it is run with.
fn simulated(name: &str) -> bool {
    matches!(
        name,
        "$time"
            | "$stime"
            | "$realtime"
            | "$random"
            | "$urandom"
            | "$urandom_range"
            | "$fopen"
            | "$fgetc"
            | "$fgets"
            | "$fscanf"
            | "$fread"
            | "$ftell"
            | "$feof"
            | "$test$plusargs"
            | "$value$plusargs"
    )
}

fn floats(bits: &Bits) -> bool {
    (0..bits.width()).any(|bit| bits.bit(bit) == Bit::Z)
}

/// The first bit and the width of the member `name` of a struct or union of
/// type `ty`.
fn member(ty: &Ty, name: &str) -> Option<(u64, u64)> {
    let (of, packed): (&StructTy, bool) = match ty {
        Ty::Packed(Packed {
            shape: Shape::Struct(of),
            ..
        }) => (of, true),
        Ty::Struct(of) => (of, false),
        _ => return None,
    };
    let place = (of.members.iter()).position(|member| &*member.name == name)?;
    // A packed struct's first member is its most significant.
    let below = match (of.union, packed) {
        (true, _) => &[][..],
        (false, true) => &of.members[place + 1..],
        (false, false) => &of.members[..place],
    };
    let low = below
        .iter()
        .map(|member| fixed(&member.ty))
        .sum::<Option<u64>>()?;
    Some((low, fixed(&of.members[place].ty)?))
}

/// `of`, of type `ty`, as a stream has its bits: an aggregate's first
/// element or member most significant, where a signal has it least.
fn streamed(values: &mut Values, of: ValueId, ty: &Ty, source: Source) -> Option<ValueId> {
    let parts: Vec<(&Ty, u64)> = match ty {
        Ty::Packed(_) => return Some(of),
        Ty::Array(array) => {
            let width = fixed(&array.element)?;
            let count = values.width(of) / width;
            vec![(&array.element, width); usize::try_from(count).ok()?]
        }
        Ty::Struct(of) if !of.union => (of.members.iter())
            .map(|member| Some((&member.ty, fixed(&member.ty)?)))
            .collect::<Option<_>>()?,
        _ => return None,
    };
    let mut low = 0;
    let mut found = Vec::new();
    for (ty, width) in parts {
        let part = values.extract(of, low, width, source);
        found.push(streamed(values, part, ty, source)?);
        low += width;
    }
    Some(values.concat(found, source))
}

/// What a variable of type `ty` holds before anything writes it: undefined
/// if it has four states and 0 if two, but for a struct's member declared
/// with a value, which holds that. `None` where that is not made of bits, or
/// not known.
pub(crate) fn initial(values: &mut Values, ty: &Ty, source: Source) -> Option<ValueId> {
    match ty {
        Ty::Packed(ty) if ty.four_state => Some(values.undef(ty.width.into(), source)),
        Ty::Packed(ty) => Some(values.filled(false, ty.width.into(), source)),
        Ty::Array(array) => {
            let element = initial(values, &array.element, source)?;
            let count = array.left.abs_diff(array.right) + 1;
            let width = values.width(element).checked_mul(count)?;
            if values.is_undef(element) {
                return Some(values.undef(width, source));
            }
            if !array.element.holds_initial() && values.known(element).is_some() {
                return Some(values.filled(false, width, source));
            }
            Some(values.concat(vec![element; usize::try_from(count).ok()?], source))
        }
        // All of a union's members start at its lowest bit, and what the
        // first of them has none of is nothing the standard gives a value.
        Ty::Struct(of) if of.union => {
            let first = initial(values, &of.members.first()?.ty, source)?;
            Some(values.resize(first, fixed(ty)?, false, source))
        }
        Ty::Struct(of) => {
            let members = (of.members.iter().rev())
                .map(|member| match &member.initial {
                    Some(value) => flat(values, value, &member.ty, source),
                    None => initial(values, &member.ty, source),
                })
                .collect::<Option<Vec<_>>>()?;
            Some(values.concat(members, source))
        }
        _ => None,
    }
}

/// The constant `value` of type `ty`, an `x` in it undefined: `None` where
/// it holds a `z`, or what is no bits.
pub(crate) fn flat(
    values: &mut Values,
    value: &sema::Value,
    ty: &Ty,
    source: Source,
) -> Option<ValueId> {
    // Most are one known word, with nothing to join or to tell apart.
    if let (sema::Value::Bits(bits), Ty::Packed(ty)) = (value, ty)
        && bits.width() == ty.width
        && !bits.has_unknown()
    {
        return Some(values.constant(bits.clone(), source));
    }
    let mut leaves = Vec::new();
    leaves_of(value, ty, &mut leaves)?;
    let mut parts = Vec::new();
    // Runs of whole leaves, joined up to the widest constant there is.
    let mut run: Vec<Bits> = Vec::new();
    let mut held = 0;
    let end = |run: &mut Vec<Bits>, values: &mut Values, parts: &mut Vec<ValueId>| {
        if !run.is_empty() {
            parts.push(values.constant(Bits::concat(run.iter()), source));
            run.clear();
        }
    };
    for bits in leaves {
        if held + u64::from(bits.width()) > u64::from(Bits::MAX_WIDTH) {
            end(&mut run, values, &mut parts);
            held = 0;
        }
        if !bits.has_unknown() {
            held += u64::from(bits.width());
            run.push(bits);
            continue;
        }
        end(&mut run, values, &mut parts);
        held = 0;
        let mut high = bits.width();
        while high > 0 {
            let unknown = matches!(bits.bit(high - 1), Bit::X | Bit::Z);
            let mut low = high;
            while low > 0 && matches!(bits.bit(low - 1), Bit::X | Bit::Z) == unknown {
                if bits.bit(low - 1) == Bit::Z {
                    return None;
                }
                low -= 1;
            }
            parts.push(match unknown {
                true => values.undef(u64::from(high - low), source),
                false => values.constant(bits.slice(i64::from(low), high - low), source),
            });
            high = low;
        }
    }
    end(&mut run, values, &mut parts);
    (!parts.is_empty()).then(|| values.concat(parts, source))
}

/// The packed values `value` is made of, those in its highest bits first.
fn leaves_of(value: &sema::Value, ty: &Ty, found: &mut Vec<Bits>) -> Option<()> {
    match (value, ty) {
        (sema::Value::Bits(bits), Ty::Packed(ty)) if bits.width() == ty.width => {
            found.push(bits.clone());
        }
        (sema::Value::Bits(bits), Ty::Struct(of)) if of.shared() == Some(bits.width()) => {
            found.push(bits.clone());
        }
        (sema::Value::Array(elements), Ty::Array(array)) => {
            for element in elements.iter().rev() {
                leaves_of(element, &array.element, found)?;
            }
        }
        (sema::Value::Struct(members), Ty::Struct(of)) if !of.union => {
            for (member, of) in members.iter().zip(&of.members).rev() {
                leaves_of(member, &of.ty, found)?;
            }
        }
        _ => return None,
    }
    Some(())
}

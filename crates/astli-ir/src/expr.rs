//! Lowers expressions of a typed body to values: what each computes, bottom
//! up, and which bits of which signals a target names. Nothing here knows of
//! nodes, so whatever holds statements may lower its expressions so: what
//! the variables hold where the expression stands, it gives as [`Held`].
//!
//! What has no lowering gives `None`, and the values made on the way are
//! the caller's to drop.

use std::ops::Range;

use astli_sema::typed::{ExprId, ExprKind, How, TypedBody};
use astli_sema::{self as sema, Bit, Bits, Packed, Shape, StructTy, Ty, Walked};
use astli_syntax::SyntaxKind::{self, *};

use crate::build::Values;
use crate::held::{Held, Variable};
use crate::scopes::{At, Scopes};
use crate::{Binary, SignalId, Source, ValueId};

/// The expressions of one typed body, as seen from the scope `at`.
pub(crate) struct Exprs<'b> {
    pub scopes: &'b Scopes<'b>,
    pub at: At,
    pub typed: &'b TypedBody,
    pub walked: &'b Walked<'b>,
    pub values: &'b mut Values,
    /// What the statements before the expression gave the variables it
    /// reads; `None` outside a process.
    pub held: Option<&'b Held>,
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

impl Exprs<'_> {
    pub fn source(&self, expr: ExprId) -> Source {
        let hir = &self.scopes.elaboration.design()[self.typed.file()];
        Source {
            frame: self.typed.frame(),
            file: self.typed.file(),
            span: hir[self.typed[expr].hir].span,
        }
    }

    /// What `expr` computes, as wide as its type.
    pub fn value(&mut self, expr: ExprId) -> Option<ValueId> {
        let width = fixed(&self.typed[expr].ty)?;
        if let Some(value) = self.part(expr, width) {
            return value;
        }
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
            false => self.computed(expr).or_else(|| self.constant(expr)),
        }?;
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
        self.typed.value(self.walked, expr)
    }

    fn integer(&self, expr: ExprId) -> Option<i64> {
        self.known(expr)?.bits()?.to_i64()
    }

    fn constant(&mut self, expr: ExprId) -> Option<ValueId> {
        let value = self.known(expr)?;
        let source = self.source(expr);
        flat(self.values, &value, &self.typed[expr].ty, source)
    }

    fn computed(&mut self, expr: ExprId) -> Option<ValueId> {
        let typed = self.typed;
        let at = &typed[expr];
        let source = self.source(expr);
        let width = fixed(&at.ty)?;
        Some(match &at.kind {
            ExprKind::Name(_) => self.read(expr, width)?,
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
                    return None;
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
            ExprKind::Select { base, index, range } => self.select(expr, *base, *index, *range)?,
            ExprKind::Member { base, name } => match &typed[*base].ty {
                Ty::Interface(_) => self.read(expr, width)?,
                ty => {
                    let (low, width) = member(ty, name)?;
                    let of = self.value(*base)?;
                    self.values.extract(of, low, width, source)
                }
            },
            ExprKind::Call { callee, args, .. } => {
                let ExprKind::System(name) = &typed[*callee].kind else {
                    return None;
                };
                let [arg] = args.as_slice() else {
                    return None;
                };
                self.system(name, arg.value, width, source)?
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
            ExprKind::Literal
            | ExprKind::System(_)
            | ExprKind::Postfix { .. }
            | ExprKind::Range { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Other(_) => return None,
        })
    }

    /// `parts` side by side, if there are any.
    fn beside(&mut self, parts: Vec<ValueId>, source: Source) -> Option<ValueId> {
        (!parts.is_empty()).then(|| self.values.concat(parts, source))
    }

    /// All of the variable `expr` names, `width` bits.
    fn read(&mut self, expr: ExprId, width: u64) -> Option<ValueId> {
        let variable = self.variable(expr)?;
        // An `extern` module's interface port may be of another body.
        if let Variable::Signal(signal) = variable
            && self.scopes.signals[signal.index()].width() != Some(width)
        {
            return None;
        }
        let source = self.source(expr);
        self.hold(variable, 0..width, source)
    }

    fn hold(&mut self, variable: Variable, bits: Range<u64>, source: Source) -> Option<ValueId> {
        match (self.held, variable) {
            (Some(held), _) => held.read(self.values, variable, bits, source),
            (None, Variable::Signal(signal)) => Some(self.values.read(signal, bits, source)),
            (None, Variable::Local(_)) => None,
        }
    }

    /// What `expr` reads, where it is a part of a variable the process has
    /// written that is known before it runs: that part alone, as the rest
    /// may hold what is not known. `None` for any other expression.
    fn part(&mut self, expr: ExprId, width: u64) -> Option<Option<ValueId>> {
        let held = self.held?;
        if !matches!(
            self.typed[expr].kind,
            ExprKind::Select { .. } | ExprKind::Member { .. }
        ) {
            return None;
        }
        let variable = self.root(expr).filter(|&it| held.has(it))?;
        let bits = self.reach(expr).filter(|it| it.end - it.start == width)?;
        let source = self.source(expr);
        Some(self.hold(variable, bits, source))
    }

    /// The variable `expr`, a name or an interface's member, is.
    fn variable(&self, expr: ExprId) -> Option<Variable> {
        if let (Some(held), ExprKind::Name(Some(symbol))) = (self.held, &self.typed[expr].kind)
            && symbol.file == self.typed.file()
            && held.declares(symbol.symbol)
        {
            return Some(Variable::Local(symbol.symbol));
        }
        self.signal(expr).map(Variable::Signal)
    }

    /// The variable `expr`, a name or a select or a member of one, is of.
    fn root(&self, mut expr: ExprId) -> Option<Variable> {
        loop {
            match &self.typed[expr].kind {
                ExprKind::Name(_) => return self.variable(expr),
                ExprKind::Member { base, .. } => match self.typed[*base].ty {
                    Ty::Interface(_) => return self.variable(expr),
                    _ => expr = *base,
                },
                ExprKind::Select { base, .. } => expr = *base,
                _ => return None,
            }
        }
    }

    /// The bits of its variable that `expr` is, where they are known before
    /// anything runs.
    fn reach(&self, expr: ExprId) -> Option<Range<u64>> {
        let (body, hir) = (self.typed.body(), self.typed[expr].hir);
        self.scopes.elaboration.reach(body, hir)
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
        let hir = &self.scopes.elaboration.design()[self.typed.file()];
        matches!(
            hir[self.typed[bound].hir].kind,
            sema::ExprKind::Keyword(DOLLAR)
        )
    }

    fn system(&mut self, name: &str, arg: ExprId, width: u64, source: Source) -> Option<ValueId> {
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

    fn select(
        &mut self,
        expr: ExprId,
        base: ExprId,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    ) -> Option<ValueId> {
        let typed = self.typed;
        let source = self.source(expr);
        let position = self.position(&typed[base].ty, &typed[expr].ty, range)?;
        let width = position.count * position.element;
        let of = self.value(base)?;
        if let Some((COLON, end)) = range {
            let first = self.integer(index)?.min(self.integer(end)?);
            let low = position.at(first) * i128::from(position.element);
            return Some(self.values.window(of, low, width, source));
        }
        let signed = typed[index].ty.packed()?.signed;
        let at = self.value(index)?;
        if let Some(known) = self.values.known(at) {
            // Too large for an index is past every bound.
            let Some(index) = known.clone().with_signed(signed).to_i64() else {
                return Some(self.values.undef(width, source));
            };
            let low = position.at(index) * i128::from(position.element);
            return Some(self.values.window(of, low, width, source));
        }
        self.pick(of, at, signed, position, source)
    }

    /// The elements of `of` at `position` of the index `at`: the index
    /// taken to the bit it means at a width where none it can hold wraps
    /// around to a bit `of` has.
    fn pick(
        &mut self,
        mut of: ValueId,
        at: ValueId,
        signed: bool,
        mut position: Position,
        source: Source,
    ) -> Option<ValueId> {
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
            let undefined = values.undef(below * position.element, source);
            of = values.concat(vec![of, undefined], source);
            position.offset += i128::from(below);
        }
        let (first, last) = reach(&position);
        let element = i128::from(position.element);
        // What is below the first must wrap to past the end.
        let wrapped = match first < 0 {
            true => i128::from(values.width(of)) - 1 - first * element,
            false => 0,
        };
        let most = wrapped.max(last * element).max(0);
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
        if position.element != 1 {
            let element = Bits::from_u64(small, false, position.element);
            let element = values.constant(element, source);
            index = values.binary(Binary::Mul, index, element, source);
        }
        let taken = position.count * position.element;
        Some(values.pick(of, index, taken, source))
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
        let hir = &self.scopes.elaboration.design()[self.typed.file()];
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

    /// The bits `expr`, a target outside a process, names, as
    /// [`places`](Self::places) gives them.
    pub fn target(&self, expr: ExprId) -> Option<Vec<(SignalId, Range<u64>)>> {
        (self.places(expr)?.into_iter())
            .map(|(variable, bits)| match variable {
                Variable::Signal(signal) => Some((signal, bits)),
                Variable::Local(_) => None,
            })
            .collect()
    }

    /// The bits `expr`, a target, names, the most significant first: `None`
    /// where an index is no constant or is outside its bounds, or it is
    /// neither a signal of the module nor a variable of the process.
    pub fn places(&self, expr: ExprId) -> Option<Vec<(Variable, Range<u64>)>> {
        let parts = match &self.typed[expr].kind {
            ExprKind::Concat(parts) => Some(parts),
            ExprKind::Stream {
                op: GT_GT, parts, ..
            } => Some(parts),
            _ => None,
        };
        if let Some(parts) = parts {
            self.typed[expr].ty.packed()?;
            let parts = parts.iter().map(|&part| {
                self.typed[part].ty.packed()?;
                self.places(part)
            });
            return Some(parts.collect::<Option<Vec<_>>>()?.concat());
        }
        let variable = self.root(expr)?;
        let bits = self.reach(expr)?;
        let within = match variable {
            Variable::Signal(signal) => bits.end <= self.scopes.signals[signal.index()].width()?,
            // As wide as its type, which the bits are counted by.
            Variable::Local(_) => true,
        };
        let whole = fixed(&self.typed[expr].ty) == Some(bits.end - bits.start);
        (within && whole && !bits.is_empty()).then(|| vec![(variable, bits)])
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

/// The constant `value` of type `ty`, an `x` in it undefined: `None` where
/// it holds a `z`, or what is no bits.
pub(crate) fn flat(
    values: &mut Values,
    value: &sema::Value,
    ty: &Ty,
    source: Source,
) -> Option<ValueId> {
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

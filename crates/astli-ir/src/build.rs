//! The values of a module as they are made: each operation on constants
//! folded, and nothing else simplified but a choice between equal values and
//! an order that the known bits of two decide.

use std::ops::Range;

use astli_sema::{Bit, Bits};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Arm, Binary, Op, SignalId, Source, Value, ValueId};

/// The values made so far, each after those it is made of.
#[derive(Default)]
pub(crate) struct Values(
    pub Vec<Value>,
    /// Those [`settled`](Self::settled) has been through, to do each once.
    FxHashSet<ValueId>,
);

impl Values {
    pub fn width(&self, id: ValueId) -> u64 {
        self.0[id.index()].width
    }

    /// Gives `f` each read of a signal `value` is computed from, and the bits
    /// it reads.
    pub fn reads(&mut self, value: ValueId, mut f: impl FnMut(SignalId, Range<u64>)) {
        for value in self.below(value) {
            let Value { op, width, .. } = &self.0[value.index()];
            if let Op::Read { signal, low } = *op {
                f(signal, low..low + width);
            }
        }
    }

    /// `value` and each value it is made of, once.
    pub fn below(&mut self, value: ValueId) -> Vec<ValueId> {
        let mut seen = FxHashSet::default();
        let mut found = Vec::new();
        let mut open = vec![value];
        while let Some(value) = open.pop() {
            if seen.insert(value) {
                found.push(value);
                (self.0[value.index()].op).operands(|operand| open.push(*operand));
            }
        }
        found
    }

    /// Whether `value` is made of constants alone.
    pub fn is_constant(&mut self, value: ValueId) -> bool {
        let mut constant = true;
        self.reads(value, |_, _| constant = false);
        constant
    }

    /// The constant `id` is, if it is one.
    pub fn known(&self, id: ValueId) -> Option<&Bits> {
        match &self.0[id.index()].op {
            Op::Constant(bits) => Some(bits),
            _ => None,
        }
    }

    /// Whether nothing defines any bit of `id`.
    pub fn is_undef(&self, id: ValueId) -> bool {
        self.0[id.index()].op == Op::Undef
    }

    fn push(&mut self, op: Op, width: u64, source: Source) -> ValueId {
        debug_assert!(width > 0, "a value has at least one bit");
        self.0.push(Value { op, width, source });
        ValueId::new(self.0.len() - 1)
    }

    /// `bits`, none of them an `x` or a `z`.
    pub fn constant(&mut self, bits: Bits, source: Source) -> ValueId {
        debug_assert!(!bits.has_unknown(), "an unknown bit is undefined");
        let width = u64::from(bits.width());
        self.push(Op::Constant(bits.with_signed(false)), width, source)
    }

    /// `width` bits, each `bit`.
    pub fn filled(&mut self, bit: bool, width: u64, source: Source) -> ValueId {
        match narrow(width) {
            Some(width) => self.constant(Bits::filled(width, false, bit.into()), source),
            // Wider than a constant may be.
            None => {
                let part = self.filled(bit, u64::from(Bits::MAX_WIDTH), source);
                let rest = self.filled(bit, width - u64::from(Bits::MAX_WIDTH), source);
                self.concat(vec![rest, part], source)
            }
        }
    }

    pub fn undef(&mut self, width: u64, source: Source) -> ValueId {
        self.push(Op::Undef, width, source)
    }

    pub fn read(&mut self, signal: SignalId, bits: Range<u64>, source: Source) -> ValueId {
        let low = bits.start;
        self.push(Op::Read { signal, low }, bits.end - low, source)
    }

    pub fn not(&mut self, of: ValueId, source: Source) -> ValueId {
        match self.known(of) {
            Some(bits) => self.constant(bits.not(), source),
            None => self.push(Op::Not(of), self.width(of), source),
        }
    }

    pub fn parity(&mut self, of: ValueId, source: Source) -> ValueId {
        match self.known(of) {
            Some(bits) => self.constant(Bits::bit_value(bits.reduce_xor()), source),
            None if self.width(of) == 1 => of,
            None => self.push(Op::Parity(of), 1, source),
        }
    }

    pub fn binary(&mut self, op: Binary, lhs: ValueId, rhs: ValueId, source: Source) -> ValueId {
        debug_assert_eq!(self.width(lhs), self.width(rhs), "operands of {op:?}");
        let width = match op.compares() {
            true => 1,
            false => self.width(lhs),
        };
        if let (Some(a), Some(b)) = (self.known(lhs), self.known(rhs)) {
            let folded = fold(op, a, b);
            // By zero.
            return match folded.has_unknown() {
                true => self.undef(width, source),
                false => self.constant(folded, source),
            };
        }
        if let Some(holds) = self.ordered(op, lhs, rhs) {
            return self.filled(holds, 1, source);
        }
        self.push(Op::Binary { op, lhs, rhs }, width, source)
    }

    /// What `op` gives where it orders two values and the bits known of them
    /// decide it, as three bits extended to 32 are below 8.
    fn ordered(&self, op: Binary, lhs: ValueId, rhs: ValueId) -> Option<bool> {
        if !matches!(op, Binary::LtU | Binary::LeU | Binary::LtS | Binary::LeS) {
            return None;
        }
        let ((least, most), (low, high)) = (self.bounds(lhs)?, self.bounds(rhs)?);
        // Values of both signs are not in the order of their bits.
        if matches!(op, Binary::LtS | Binary::LeS) {
            let sign = |bits: &Bits| bits.bit(bits.width() - 1);
            if sign(&least) != sign(&most) || sign(&low) != sign(&high) {
                return None;
            }
        }
        let holds = |a, b| fold(op, a, b).bit(0) == Bit::One;
        let always = holds(&most, &low);
        (always || !holds(&least, &high)).then_some(always)
    }

    /// `of` with each bit that is not known 0, and with each 1: the least and
    /// the greatest it may be.
    fn bounds(&self, of: ValueId) -> Option<(Bits, Bits)> {
        let parts = match &self.0[of.index()].op {
            Op::Concat(parts) => parts.as_slice(),
            _ => &[of],
        };
        narrow(self.width(of))?;
        let filled = |bit: Bit| {
            let parts: Vec<_> = (parts.iter())
                .map(|&part| match self.known(part) {
                    Some(bits) => bits.clone(),
                    None => Bits::filled(self.width(part) as u32, false, bit),
                })
                .collect();
            Bits::concat(parts.iter())
        };
        Some((filled(Bit::Zero), filled(Bit::One)))
    }

    pub fn mux(
        &mut self,
        select: ValueId,
        then: ValueId,
        other: ValueId,
        source: Source,
    ) -> ValueId {
        self.choose(vec![Arm { select, then }], other, false, source)
    }

    /// What the first of `arms` whose condition is 1 gives, or `other` where
    /// none is. `unique` is what the source says of all of them, and so of
    /// the ones that are left.
    pub fn choose(
        &mut self,
        arms: Vec<Arm>,
        mut other: ValueId,
        unique: bool,
        source: Source,
    ) -> ValueId {
        let mut taken = Vec::with_capacity(arms.len());
        for arm in arms {
            debug_assert_eq!(self.width(arm.select), 1);
            debug_assert_eq!(self.width(arm.then), self.width(other), "arms of a mux");
            match self.known(arm.select).map(|bits| bits.bit(0)) {
                Some(Bit::One) => {
                    other = arm.then;
                    break;
                }
                Some(_) => {}
                None => taken.push(arm),
            }
        }
        while let Some(last) = taken.pop_if(|arm| self.same(arm.then, other)) {
            other = last.then;
        }
        if taken.is_empty() {
            return other;
        }
        let width = self.width(other);
        let op = Op::Mux {
            unique: unique && taken.len() > 1,
            arms: taken,
            other,
        };
        self.push(op, width, source)
    }

    /// What `op` makes of its operands, once some of them are known: folded,
    /// and an arm of a mux that is not defined taken to be another.
    pub fn folded(&mut self, op: Op, width: u64, source: Source) -> ValueId {
        let undefined = |id: ValueId| self.is_undef(id);
        match op {
            Op::Not(of) => self.not(of, source),
            Op::Parity(of) => self.parity(of, source),
            Op::Binary { op, lhs, rhs } => self.binary(op, lhs, rhs, source),
            Op::Mux {
                mut arms,
                mut other,
                unique,
            } => {
                arms.retain(|arm| !undefined(arm.then));
                if undefined(other)
                    && let Some(last) = arms.pop()
                {
                    other = last.then;
                }
                self.choose(arms, other, unique, source)
            }
            Op::Extract { of, low } => self.extract(of, low, width, source),
            Op::Concat(parts) => self.concat(parts, source),
            op => self.push(op, width, source),
        }
    }

    /// Whether `a` and `b` are one value, or the same operation on the same
    /// values, as the same bits read twice are.
    pub fn same(&self, a: ValueId, b: ValueId) -> bool {
        let (one, other) = (&self.0[a.index()], &self.0[b.index()]);
        a == b || one.width == other.width && one.op == other.op
    }

    /// `width` bits of `of` from `low` up, which it has: of a signal, those
    /// bits of the signal, and of values side by side, those of each.
    pub fn extract(&mut self, of: ValueId, low: u64, width: u64, source: Source) -> ValueId {
        debug_assert!(low + width <= self.width(of), "bits a value has");
        if low == 0 && width == self.width(of) {
            return of;
        }
        match &self.0[of.index()].op {
            Op::Constant(bits) => {
                let bits = bits.slice(low as i64, width as u32);
                self.constant(bits, source)
            }
            Op::Undef => self.undef(width, source),
            &Op::Read { signal, low: from } => {
                self.read(signal, from + low..from + low + width, source)
            }
            &Op::Extract { of, low: from } => {
                let low = from + low;
                self.push(Op::Extract { of, low }, width, source)
            }
            Op::Concat(parts) => {
                let mut above = self.width(of);
                let mut taken = Vec::new();
                for &part in parts {
                    let has = self.width(part);
                    above -= has;
                    let (from, to) = (low.max(above), (low + width).min(above + has));
                    if from < to {
                        taken.push((part, from - above, to - from));
                    }
                    if above <= low {
                        break;
                    }
                }
                let taken = (taken.into_iter())
                    .map(|(part, low, width)| self.extract(part, low, width, source))
                    .collect();
                self.concat(taken, source)
            }
            _ => self.push(Op::Extract { of, low }, width, source),
        }
    }

    /// `width` bits of `of` from bit `low` up, undefined where it has none.
    pub fn window(&mut self, of: ValueId, low: i128, width: u64, source: Source) -> ValueId {
        let has = i128::from(self.width(of));
        let end = low + i128::from(width);
        let (from, to) = (low.clamp(0, has), end.clamp(0, has));
        if from >= to {
            return self.undef(width, source);
        }
        let mut parts = Vec::new();
        if end > to {
            parts.push(self.undef((end - to) as u64, source));
        }
        parts.push(self.extract(of, from as u64, (to - from) as u64, source));
        if from > low {
            parts.push(self.undef((from - low) as u64, source));
        }
        self.concat(parts, source)
    }

    /// `parts` side by side, the first most significant.
    pub fn concat(&mut self, parts: Vec<ValueId>, source: Source) -> ValueId {
        if let [part] = parts[..] {
            return part;
        }
        let width = parts.iter().map(|&part| self.width(part)).sum();
        if narrow(width).is_some()
            && let Some(known) =
                (parts.iter().map(|&part| self.known(part))).collect::<Option<Vec<&Bits>>>()
        {
            let bits = Bits::concat(known.iter().copied());
            return self.constant(bits, source);
        }
        self.push(Op::Concat(parts), width, source)
    }

    /// `width` bits of `of` from row `at` up, each row `row` bits.
    pub fn pick(
        &mut self,
        of: ValueId,
        at: ValueId,
        row: u64,
        width: u64,
        source: Source,
    ) -> ValueId {
        self.push(Op::Pick { of, at, row }, width, source)
    }

    /// `of`, its bits from bit `low` of row `at` up replaced by `with`'s.
    pub fn put(
        &mut self,
        of: ValueId,
        at: ValueId,
        row: u64,
        low: u64,
        with: ValueId,
        source: Source,
    ) -> ValueId {
        let op = Op::Put {
            of,
            at,
            row,
            low,
            with,
        };
        self.push(op, self.width(of), source)
    }

    /// `value` given to a two-state type: 0 where it is an `x`, written or
    /// read past the end, but not where arithmetic makes one.
    pub fn settled(&mut self, value: ValueId, source: Source) -> ValueId {
        let mut open = vec![value];
        let mut found = Vec::new();
        let mut settled = FxHashMap::default();
        while let Some(id) = open.pop() {
            if settled.insert(id, id).is_some() || self.1.contains(&id) {
                continue;
            }
            found.push(id);
            match &self.0[id.index()].op {
                Op::Concat(parts) => open.extend(parts),
                Op::Mux { arms, other, .. } => {
                    open.extend(arms.iter().map(|arm| arm.then));
                    open.push(*other);
                }
                Op::Extract { of, .. } | Op::Pick { of, .. } => open.push(*of),
                _ => {}
            }
        }
        // Each after those it is made of.
        found.sort_unstable();
        for id in found {
            let width = self.width(id);
            let was = |id: ValueId| settled[&id] == id;
            let made = match self.0[id.index()].op.clone() {
                Op::Undef => self.filled(false, width, source),
                Op::Concat(parts) if !parts.iter().all(|&it| was(it)) => {
                    self.concat(parts.iter().map(|it| settled[it]).collect(), source)
                }
                Op::Extract { of, low } if !was(of) => {
                    self.extract(settled[&of], low, width, source)
                }
                Op::Mux {
                    mut arms,
                    other,
                    unique,
                } if !was(other) || !arms.iter().all(|arm| was(arm.then)) => {
                    for arm in &mut arms {
                        arm.then = settled[&arm.then];
                    }
                    self.choose(arms, settled[&other], unique, source)
                }
                Op::Pick { of, at, row } => self.within(id, (of, settled[&of]), (at, row), source),
                _ => id,
            };
            settled.insert(id, made);
            self.1.insert(made);
        }
        settled[&value]
    }

    /// What `id` picks, row `at` of `of`, now `settled`, with 0 for what is
    /// past the end.
    fn within(
        &mut self,
        id: ValueId,
        (of, settled): (ValueId, ValueId),
        (at, row): (ValueId, u64),
        source: Source,
    ) -> ValueId {
        let (width, has) = (self.width(id), self.width(at));
        let rows = self.width(of) / row;
        let beyond = width.div_ceil(row) - 1;
        // The first row past the last that `at` can be.
        let end = 1u64.checked_shl(has as u32).filter(|_| has < 64);
        if settled == of && end.is_some_and(|end| end + beyond <= rows) {
            return id;
        }
        // A slice that starts within may end beyond.
        let padded = match beyond {
            0 => settled,
            _ => {
                let zeros = self.filled(false, beyond * row, source);
                self.concat(vec![zeros, settled], source)
            }
        };
        let picked = self.pick(padded, at, row, width, source);
        let Some(inside) = self.inside(at, rows, source) else {
            return picked;
        };
        let zero = self.filled(false, width, source);
        self.mux(inside, picked, zero, source)
    }

    /// Whether the row `at` is one of the first `rows`, unless it always is.
    pub fn inside(&mut self, at: ValueId, rows: u64, source: Source) -> Option<ValueId> {
        let width = self.width(at);
        if width < 64 && 1 << width <= rows {
            return None;
        }
        let rows = self.constant(Bits::from_u64(narrow(width)?, false, rows), source);
        Some(self.binary(Binary::LtU, at, rows, source))
    }

    /// `of`, truncated or extended on the left to `width`: by its sign bit
    /// if `signed`, by zeros if not.
    pub fn resize(&mut self, of: ValueId, width: u64, signed: bool, source: Source) -> ValueId {
        let has = self.width(of);
        if width <= has {
            return self.extract(of, 0, width, source);
        }
        let mut parts = match signed {
            true => {
                let sign = self.extract(of, has - 1, 1, source);
                vec![sign; (width - has) as usize]
            }
            false => vec![self.filled(false, width - has, source)],
        };
        parts.push(of);
        self.concat(parts, source)
    }

    /// Whether `of` is not zero, one bit: itself where it is one.
    pub fn truth(&mut self, of: ValueId, source: Source) -> ValueId {
        match self.width(of) {
            1 => of,
            width => {
                let zero = self.filled(false, width, source);
                self.binary(Binary::Ne, of, zero, source)
            }
        }
    }
}

/// `width`, if a constant may be so wide.
fn narrow(width: u64) -> Option<u32> {
    (u32::try_from(width).ok()).filter(|&width| width <= Bits::MAX_WIDTH)
}

fn fold(op: Binary, a: &Bits, b: &Bits) -> Bits {
    let signed = matches!(
        op,
        Binary::DivS | Binary::RemS | Binary::ShrS | Binary::LtS | Binary::LeS
    );
    let (a, b) = (a.clone().with_signed(signed), b.clone().with_signed(signed));
    let bit = |holds: bool| Bits::bit_value(holds.into());
    let order = || a.compare(&b).expect("constants are known");
    match op {
        Binary::And => a.and(&b),
        Binary::Or => a.or(&b),
        Binary::Xor => a.xor(&b),
        Binary::Add => a.add(&b),
        Binary::Sub => a.sub(&b),
        Binary::Mul => a.mul(&b),
        Binary::DivU | Binary::DivS => a.div(&b),
        Binary::RemU | Binary::RemS => a.rem(&b),
        Binary::Shl => a.shl(&b),
        Binary::ShrU => a.shr(&b.with_signed(false), false),
        Binary::ShrS => a.shr(&b.with_signed(false), true),
        Binary::Eq => bit(a.case_eq(&b)),
        Binary::Ne => bit(!a.case_eq(&b)),
        Binary::LtU | Binary::LtS => bit(order().is_lt()),
        Binary::LeU | Binary::LeS => bit(order().is_le()),
    }
}

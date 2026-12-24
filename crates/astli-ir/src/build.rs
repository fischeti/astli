//! The values of a module as they are made: each operation on constants
//! folded, and nothing else simplified but a choice between equal values.

use std::ops::Range;

use astli_sema::{Bit, Bits};
use rustc_hash::FxHashSet;

use crate::{Binary, Op, SignalId, Source, Value, ValueId};

/// The values made so far, each after those it is made of.
#[derive(Default)]
pub(crate) struct Values(pub Vec<Value>);

impl Values {
    pub fn width(&self, id: ValueId) -> u64 {
        self.0[id.index()].width
    }

    /// Gives `f` each read of a signal `value` is computed from, and the bits
    /// it reads.
    pub fn reads(&mut self, value: ValueId, mut f: impl FnMut(SignalId, Range<u64>)) {
        let mut seen = FxHashSet::default();
        let mut open = vec![value];
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            let Value { op, width, .. } = &mut self.0[value.index()];
            if let Op::Read { signal, low } = *op {
                f(signal, low..low + *width);
            }
            op.operands(|operand| open.push(*operand));
        }
    }

    /// The constant `id` is, if it is one.
    pub fn known(&self, id: ValueId) -> Option<&Bits> {
        match &self.0[id.index()].op {
            Op::Constant(bits) => Some(bits),
            _ => None,
        }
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
        self.push(Op::Binary { op, lhs, rhs }, width, source)
    }

    pub fn mux(
        &mut self,
        select: ValueId,
        then: ValueId,
        other: ValueId,
        source: Source,
    ) -> ValueId {
        debug_assert_eq!(self.width(select), 1);
        debug_assert_eq!(self.width(then), self.width(other), "arms of a mux");
        match self.known(select) {
            Some(bits) if bits.bit(0) == Bit::One => then,
            Some(_) => other,
            None if self.same(then, other) => then,
            None => {
                let op = Op::Mux {
                    select,
                    then,
                    other,
                };
                self.push(op, self.width(then), source)
            }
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

    /// `width` bits of `of` from the one `at` names up.
    pub fn pick(&mut self, of: ValueId, at: ValueId, width: u64, source: Source) -> ValueId {
        self.push(Op::Pick { of, at }, width, source)
    }

    /// `of`, its bits from the one `at` names up replaced by `with`'s.
    pub fn put(&mut self, of: ValueId, at: ValueId, with: ValueId, source: Source) -> ValueId {
        self.push(Op::Put { of, at, with }, self.width(of), source)
    }

    /// [`put`](Self::put) at a bit known.
    pub fn replace(&mut self, of: ValueId, low: i128, with: ValueId, source: Source) -> ValueId {
        let has = i128::from(self.width(of));
        let end = low + i128::from(self.width(with));
        let (from, to) = (low.clamp(0, has), end.clamp(0, has));
        let mut parts = Vec::new();
        if to < has {
            parts.push(self.extract(of, to as u64, (has - to) as u64, source));
        }
        if from < to {
            parts.push(self.extract(with, (from - low) as u64, (to - from) as u64, source));
        }
        if from > 0 {
            parts.push(self.extract(of, 0, from as u64, source));
        }
        self.concat(parts, source)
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

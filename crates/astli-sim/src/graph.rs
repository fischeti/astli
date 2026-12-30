//! One graph of values for a whole design. Equal operations on equal
//! operands are one value, and what is known while the graph is built is
//! folded: a module alone does not show what its instance ties off.

use std::ops::Index;

use astli_ir::Binary;
use astli_sema::{Bit, Bits};
use rustc_hash::FxHashMap;

/// A [`Value`] of a [`Graph`]. Each is made after its operands, so their
/// order is one to compute them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(u32);

impl Id {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Something that holds its value from one cycle to the next, by its place
/// in [`Design::states`](crate::flat::Design::states).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateId(pub u32);

impl StateId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Value {
    pub op: Op,
    pub width: u32,
}

/// As [`astli_ir::Op`], but for what a signal of a module becomes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Op {
    Constant(Bits),
    /// Any value. Each is one of its own, as two that are not defined are
    /// seldom equal.
    Undef(u32),
    State(StateId),
    Not(Id),
    Parity(Id),
    Binary {
        op: Binary,
        lhs: Id,
        rhs: Id,
    },
    Mux {
        select: Id,
        then: Id,
        other: Id,
    },
    Extract {
        of: Id,
        low: u32,
    },
    /// The least significant first, as nothing else of the simulator is
    /// written by a person.
    Concat(Box<[Id]>),
    Pick {
        of: Id,
        at: Id,
        row: u32,
    },
    Put {
        of: Id,
        at: Id,
        row: u32,
        low: u32,
        with: Id,
    },
    /// Gives a child of the unit this is in one of its inputs. Nothing reads
    /// it.
    Give {
        child: u32,
        input: StateId,
        of: Id,
    },
}

impl Op {
    pub fn operands(&self, mut f: impl FnMut(Id)) {
        match self {
            Op::Constant(_) | Op::Undef(_) | Op::State(_) => {}
            Op::Not(of) | Op::Parity(of) | Op::Extract { of, .. } | Op::Give { of, .. } => f(*of),
            Op::Binary { lhs, rhs, .. } => [*lhs, *rhs].into_iter().for_each(f),
            Op::Mux {
                select,
                then,
                other,
            } => [*select, *then, *other].into_iter().for_each(f),
            Op::Concat(parts) => parts.iter().copied().for_each(f),
            Op::Pick { of, at, .. } => [*of, *at].into_iter().for_each(f),
            Op::Put { of, at, with, .. } => [*of, *at, *with].into_iter().for_each(f),
        }
    }
}

#[derive(Debug, Default)]
pub struct Graph {
    values: Vec<Value>,
    ids: FxHashMap<Value, Id>,
}

impl Index<Id> for Graph {
    type Output = Value;

    fn index(&self, id: Id) -> &Value {
        &self.values[id.index()]
    }
}

impl Graph {
    pub fn ids(&self) -> impl ExactSizeIterator<Item = Id> + use<> {
        (0..self.values.len() as u32).map(Id)
    }

    pub fn width(&self, id: Id) -> u32 {
        self[id].width
    }

    pub fn known(&self, id: Id) -> Option<&Bits> {
        match &self[id].op {
            Op::Constant(bits) => Some(bits),
            _ => None,
        }
    }

    /// Whether every bit of `id` is known to be `bit`.
    pub fn is(&self, id: Id, bit: Bit) -> bool {
        self.known(id).is_some_and(|known| match bit {
            Bit::Zero => known.truth() == Bit::Zero,
            _ => known.reduce_and() == Bit::One,
        })
    }

    fn is_undef(&self, id: Id) -> bool {
        matches!(self[id].op, Op::Undef(_))
    }

    fn push(&mut self, op: Op, width: u32) -> Id {
        debug_assert!(width > 0, "a value has at least one bit");
        let next = Id(u32::try_from(self.values.len()).expect("fewer than 2^32 values"));
        let value = Value { op, width };
        *self.ids.entry(value).or_insert_with_key(|value| {
            self.values.push(value.clone());
            next
        })
    }

    pub fn constant(&mut self, bits: Bits) -> Id {
        let width = bits.width();
        self.push(Op::Constant(bits.with_signed(false)), width)
    }

    pub fn filled(&mut self, bit: Bit, width: u32) -> Id {
        self.constant(Bits::filled(width, false, bit))
    }

    pub fn undef(&mut self, width: u32) -> Id {
        self.push(Op::Undef(self.values.len() as u32), width)
    }

    pub fn state(&mut self, state: StateId, width: u32) -> Id {
        self.push(Op::State(state), width)
    }

    pub fn give(&mut self, child: u32, input: StateId, of: Id) -> Id {
        self.push(Op::Give { child, input, of }, self.width(of))
    }

    pub fn not(&mut self, of: Id) -> Id {
        match &self[of].op {
            Op::Constant(bits) => self.constant(bits.not()),
            Op::Not(of) => *of,
            _ => self.push(Op::Not(of), self.width(of)),
        }
    }

    pub fn parity(&mut self, of: Id) -> Id {
        match self.known(of) {
            Some(bits) => self.constant(Bits::bit_value(bits.reduce_xor())),
            None if self.width(of) == 1 => of,
            None => self.push(Op::Parity(of), 1),
        }
    }

    pub fn binary(&mut self, op: Binary, lhs: Id, rhs: Id) -> Id {
        use Binary::*;
        let width = match op.compares() {
            true => 1,
            false => self.width(lhs),
        };
        if let (Some(a), Some(b)) = (self.known(lhs), self.known(rhs)) {
            // Only a division by zero is none.
            let zero = || Bits::from_u64(width, false, 0);
            return self.constant(op.of(a, b).unwrap_or_else(zero));
        }
        // Where the operands may trade places, a constant is the second.
        let (lhs, rhs) = match op {
            And | Or | Xor | Add | Mul | Eq | Ne
                if self.known(lhs).is_some() || self.known(rhs).is_none() && rhs < lhs =>
            {
                (rhs, lhs)
            }
            _ => (lhs, rhs),
        };
        let (zero, ones) = (self.is(rhs, Bit::Zero), self.is(rhs, Bit::One));
        let one_bit = self.width(lhs) == 1;
        match op {
            And if ones || lhs == rhs => lhs,
            And if zero => rhs,
            Or if zero || lhs == rhs => lhs,
            Or if ones => rhs,
            Xor if ones => self.not(lhs),
            Xor if lhs == rhs => self.filled(Bit::Zero, width),
            Xor | Add | Sub | Shl | ShrU | ShrS if zero => lhs,
            Eq if one_bit && ones => lhs,
            Eq if one_bit && zero => self.not(lhs),
            Ne if one_bit && zero => lhs,
            Ne if one_bit && ones => self.not(lhs),
            Eq | LeU | LeS if lhs == rhs => self.filled(Bit::One, 1),
            Ne | LtU | LtS if lhs == rhs => self.filled(Bit::Zero, 1),
            And if one_bit => {
                if let Some(rest) = self.given(rhs, lhs) {
                    self.binary(And, lhs, rest)
                } else if let Some(rest) = self.given(lhs, rhs) {
                    self.binary(And, rhs, rest)
                } else {
                    self.push(Op::Binary { op, lhs, rhs }, width)
                }
            }
            _ => self.push(Op::Binary { op, lhs, rhs }, width),
        }
    }

    /// What the bit `of` is where `holds` is 1, if `of` is made of that: a
    /// gated clock gated again is.
    fn given(&mut self, of: Id, holds: Id) -> Option<Id> {
        match self[of].op {
            Op::Mux { select, then, .. } if select == holds => Some(then),
            Op::Binary { op, lhs, rhs } if matches!(op, Binary::And | Binary::Or) => {
                let (same, rest) = match () {
                    _ if lhs == holds => (true, rhs),
                    _ if rhs == holds => (true, lhs),
                    _ if self[lhs].op == Op::Not(holds) => (false, rhs),
                    _ if self[rhs].op == Op::Not(holds) => (false, lhs),
                    _ => return None,
                };
                // Either operand decides the operation or leaves the other.
                Some(match (op, same) {
                    (Binary::And, true) | (Binary::Or, false) => rest,
                    (_, same) => self.filled(Bit::from(same), 1),
                })
            }
            _ => None,
        }
    }

    pub fn mux(&mut self, select: Id, then: Id, other: Id) -> Id {
        if then == other || self.is_undef(other) || self.is(select, Bit::One) {
            return then;
        }
        if self.is_undef(then) || self.is(select, Bit::Zero) {
            return other;
        }
        if let Op::Not(of) = self[select].op {
            return self.mux(of, other, then);
        }
        // The same choice made again within an arm.
        if let Op::Mux {
            select: again,
            then: inner,
            ..
        } = self[then].op
            && again == select
        {
            return self.mux(select, inner, other);
        }
        if let Op::Mux {
            select: again,
            other: inner,
            ..
        } = self[other].op
            && again == select
        {
            return self.mux(select, then, inner);
        }
        let width = self.width(then);
        if width == 1 {
            if self.is(then, Bit::One) {
                return self.binary(Binary::Or, select, other);
            }
            if self.is(other, Bit::Zero) {
                return self.binary(Binary::And, select, then);
            }
            if self.is(then, Bit::Zero) {
                let select = self.not(select);
                return self.binary(Binary::And, select, other);
            }
            if self.is(other, Bit::One) {
                let select = self.not(select);
                return self.binary(Binary::Or, select, then);
            }
        }
        let op = Op::Mux {
            select,
            then,
            other,
        };
        self.push(op, width)
    }

    pub fn extract(&mut self, of: Id, low: u32, width: u32) -> Id {
        debug_assert!(low + width <= self.width(of), "bits a value has");
        if width == self.width(of) {
            return of;
        }
        match &self[of].op {
            Op::Constant(bits) => self.constant(bits.slice(low.into(), width)),
            Op::Undef(_) => self.undef(width),
            &Op::Extract { of, low: from } => self.extract(of, from + low, width),
            Op::Concat(parts) => {
                let mut at = 0;
                let mut taken = Vec::new();
                for &part in parts {
                    let end = at + self.width(part);
                    let (from, to) = (low.max(at), (low + width).min(end));
                    if from < to {
                        taken.push((part, from - at, to - from));
                    }
                    at = end;
                }
                let taken = taken
                    .into_iter()
                    .map(|(part, low, width)| self.extract(part, low, width))
                    .collect();
                self.concat(taken)
            }
            _ => self.push(Op::Extract { of, low }, width),
        }
    }

    /// `parts` side by side, the least significant first.
    pub fn concat(&mut self, parts: Vec<Id>) -> Id {
        let mut joined: Vec<Id> = Vec::with_capacity(parts.len());
        let mut open: Vec<Id> = parts.into_iter().rev().collect();
        while let Some(part) = open.pop() {
            if let Op::Concat(parts) = &self[part].op {
                open.extend(parts.iter().rev());
                continue;
            }
            match joined.last().and_then(|&last| self.joined(last, part)) {
                Some(both) => *joined.last_mut().expect("it was just read") = both,
                None => joined.push(part),
            }
        }
        if let [one] = joined[..] {
            return one;
        }
        let width = joined.iter().map(|&part| self.width(part)).sum();
        self.push(Op::Concat(joined.into()), width)
    }

    /// `low` and `high` beside each other, where that is again one value: two
    /// constants, or neighbouring bits of one value.
    fn joined(&mut self, low: Id, high: Id) -> Option<Id> {
        let width = self.width(low) + self.width(high);
        match (&self[low].op, &self[high].op) {
            (Op::Constant(a), Op::Constant(b)) if width <= Bits::MAX_WIDTH => {
                let bits = Bits::concat([b, a]);
                Some(self.constant(bits))
            }
            (Op::Undef(_), Op::Undef(_)) => Some(self.undef(width)),
            (&Op::Extract { of, low: from }, &Op::Extract { of: too, low: next })
                if of == too && from + self.width(low) == next =>
            {
                Some(self.extract(of, from, width))
            }
            _ => None,
        }
    }

    /// `width` bits of `of` from bit `low` up, undefined past its end.
    fn window(&mut self, of: Id, low: u128, width: u32) -> Id {
        let has = self.width(of);
        let low = low.min(has.into()) as u32;
        let within = width.min(has - low);
        let mut parts = Vec::new();
        if within > 0 {
            parts.push(self.extract(of, low, within));
        }
        if within < width {
            parts.push(self.undef(width - within));
        }
        self.concat(parts)
    }

    pub fn pick(&mut self, of: Id, at: Id, row: u32, width: u32) -> Id {
        if let Some(low) = self.row(at, row) {
            return self.window(of, low, width);
        }
        self.push(Op::Pick { of, at, row }, width)
    }

    pub fn put(&mut self, of: Id, at: Id, row: u32, low: u32, with: Id) -> Id {
        let width = self.width(of);
        let Some(start) = self.row(at, row) else {
            let op = Op::Put {
                of,
                at,
                row,
                low,
                with,
            };
            return self.push(op, width);
        };
        let start = (start + u128::from(low)).min(width.into()) as u32;
        let taken = self.width(with).min(width - start);
        if taken == 0 {
            return of;
        }
        let mut parts = Vec::new();
        if start > 0 {
            parts.push(self.extract(of, 0, start));
        }
        parts.push(self.extract(with, 0, taken));
        let end = start + taken;
        if end < width {
            parts.push(self.extract(of, end, width - end));
        }
        self.concat(parts)
    }

    /// Where row `at` begins, if `at` is a constant.
    fn row(&self, at: Id, row: u32) -> Option<u128> {
        // One past 64 bits is past the end of anything.
        let at = self.known(at)?.to_u64().unwrap_or(u64::MAX);
        Some(u128::from(at) * u128::from(row))
    }
}

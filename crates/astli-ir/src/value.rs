//! What a module computes.

use astli_sema::Bits;

use crate::{SignalId, Source};

/// A [`Value`] of a [`Module`](crate::Module).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValueId(u32);

impl ValueId {
    /// The value at `index` of [`Module::values`](crate::Module::values),
    /// for a module made by hand.
    pub fn new(index: usize) -> ValueId {
        ValueId(u32::try_from(index).expect("fewer than 2^32 values"))
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A word computed from others. It has no sign: an operation that depends
/// on one says so, and an operand is extended before it is used.
#[derive(Debug, Clone)]
pub struct Value {
    pub op: Op,
    /// How many bits it has, at least one.
    pub width: u64,
    pub source: Source,
}

/// How a value is computed. A bit of a word is counted from 0, its least
/// significant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Op {
    /// A constant without an `x` or a `z`.
    Constant(Bits),
    /// Any value: one the source does not define.
    Undef,
    /// The bits of a signal from `low` up, counted as
    /// [`Bits`](crate::Bits) counts them.
    Read { signal: SignalId, low: u64 },
    /// Each bit inverted.
    Not(ValueId),
    /// One bit: whether an odd number of the operand's are 1.
    Parity(ValueId),
    /// Of two operands of one width.
    Binary {
        op: Binary,
        lhs: ValueId,
        rhs: ValueId,
    },
    /// The value of the first of `arms`, of which there is one at least,
    /// whose condition is 1, or `other` where none is. A `case` is one, with
    /// an arm for each item, and an `if` has one arm.
    ///
    /// Where it is `unique`, the source says by that keyword or `unique0`
    /// that no two of the conditions are 1 at once. Nothing has checked it,
    /// and in a branch that is not taken they may be. So a reader may take
    /// any value where two are 1, but not that this never happens.
    Mux {
        arms: Vec<Arm>,
        other: ValueId,
        unique: bool,
    },
    /// The bits of `of` from `low` up, all of them bits it has.
    Extract { of: ValueId, low: u64 },
    /// The operands side by side, the most significant first.
    Concat(Vec<ValueId>),
    /// The bits of `of` from row `at` up, each row `row` bits. Those it does
    /// not have are [`Undef`](Op::Undef).
    Pick { of: ValueId, at: ValueId, row: u64 },
    /// `of`, the bits from bit `low` of row `at` up, each row `row` bits,
    /// replaced by `with`'s. A bit `of` does not have is dropped.
    Put {
        of: ValueId,
        at: ValueId,
        row: u64,
        low: u64,
        with: ValueId,
    },
}

/// A choice of a [`Mux`](Op::Mux).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Arm {
    /// One bit: whether it is chosen, where no arm before it is.
    pub select: ValueId,
    pub then: ValueId,
}

/// An operation on two words of one width. It gives as many bits, a
/// comparison one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Binary {
    And,
    Or,
    Xor,
    /// Without its carry, as `Sub` and `Mul` are.
    Add,
    Sub,
    Mul,
    /// Unsigned division, rounded down; [`Undef`](Op::Undef) by zero, as
    /// each of these four is.
    DivU,
    /// Signed division, rounded towards zero.
    DivS,
    RemU,
    /// The remainder with the sign of `lhs`.
    RemS,
    /// By `rhs`, unsigned, as the other shifts are; all of it shifted out
    /// where that is its width or more.
    Shl,
    ShrU,
    /// Filled with the sign bit.
    ShrS,
    Eq,
    Ne,
    LtU,
    LtS,
    LeU,
    LeS,
}

impl Op {
    /// Gives `f` each value it is made of.
    pub(crate) fn operands(&mut self, mut f: impl FnMut(&mut ValueId)) {
        match self {
            Op::Constant(_) | Op::Undef | Op::Read { .. } => {}
            Op::Not(of) | Op::Parity(of) | Op::Extract { of, .. } => f(of),
            Op::Binary { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Op::Mux { arms, other, .. } => {
                for arm in arms {
                    f(&mut arm.select);
                    f(&mut arm.then);
                }
                f(other);
            }
            Op::Concat(parts) => parts.iter_mut().for_each(f),
            Op::Pick { of, at, .. } => {
                f(of);
                f(at);
            }
            Op::Put { of, at, with, .. } => {
                f(of);
                f(at);
                f(with);
            }
        }
    }
}

impl Binary {
    /// Whether a bit of it is made of none of its operands' above that bit.
    pub(crate) fn is_bottom_up(self) -> bool {
        use Binary::*;
        matches!(self, And | Or | Xor | Add | Sub | Mul)
    }

    /// What it gives for two constants of one width; `None` where that is
    /// [`Undef`](Op::Undef).
    pub fn of(self, lhs: &Bits, rhs: &Bits) -> Option<Bits> {
        use Binary::*;
        let signed = matches!(self, DivS | RemS | ShrS | LtS | LeS);
        let a = lhs.clone().with_signed(signed);
        let b = rhs.clone().with_signed(signed);
        let bit = |holds: bool| Bits::bit_value(holds.into());
        let order = || a.compare(&b).expect("constants are known");
        let made = match self {
            And => a.and(&b),
            Or => a.or(&b),
            Xor => a.xor(&b),
            Add => a.add(&b),
            Sub => a.sub(&b),
            Mul => a.mul(&b),
            DivU | DivS => a.div(&b),
            RemU | RemS => a.rem(&b),
            Shl => a.shl(&b),
            ShrU => a.shr(&b.with_signed(false), false),
            ShrS => a.shr(&b.with_signed(false), true),
            Eq => bit(a.case_eq(&b)),
            Ne => bit(!a.case_eq(&b)),
            LtU | LtS => bit(order().is_lt()),
            LeU | LeS => bit(order().is_le()),
        };
        (!made.has_unknown()).then_some(made)
    }

    /// Whether it gives one bit, whatever its operands' width.
    pub fn compares(self) -> bool {
        use Binary::*;
        matches!(self, Eq | Ne | LtU | LtS | LeU | LeS)
    }

    /// Its name in a dump.
    pub fn name(self) -> &'static str {
        match self {
            Binary::And => "and",
            Binary::Or => "or",
            Binary::Xor => "xor",
            Binary::Add => "add",
            Binary::Sub => "sub",
            Binary::Mul => "mul",
            Binary::DivU => "divu",
            Binary::DivS => "divs",
            Binary::RemU => "remu",
            Binary::RemS => "rems",
            Binary::Shl => "shl",
            Binary::ShrU => "shru",
            Binary::ShrS => "shrs",
            Binary::Eq => "eq",
            Binary::Ne => "ne",
            Binary::LtU => "ltu",
            Binary::LtS => "lts",
            Binary::LeU => "leu",
            Binary::LeS => "les",
        }
    }
}

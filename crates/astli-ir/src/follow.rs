//! Which bits of a module's signals the bits of a value follow, and how.

use std::ops::Range;

use astli_sema::Bit;
use rustc_hash::FxHashSet;

use crate::{Binary, Edge, Module, Op, SignalId, ValueId};

/// How one bit follows another, over all the ways it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct How(u8);

impl How {
    /// It rises where the other rises.
    const SAME: How = How(1);
    /// It rises where the other falls.
    const INVERTED: How = How(2);
    pub const LOGIC: How = How(4);
    pub const MUX: How = How(8);
    /// Through a register or a latch.
    pub const STATE: How = How(16);
    pub const OPAQUE: How = How(32);
    /// It changes because the other does, not only because the other selects
    /// what it is.
    pub const CARRIED: How = How(64);

    pub const COPY: How = Self::SAME.and(Self::CARRIED);
    pub const NOT: How = Self::INVERTED.and(Self::CARRIED);
    const GATE: How = Self::COPY.and(Self::LOGIC);
    const ARM: How = Self::COPY.and(Self::MUX);
    const SELECT: How = Self::SAME.and(Self::INVERTED).and(Self::MUX);
    /// In a way that keeps no direction.
    pub const ANY: How = Self::GATE.and(Self::INVERTED);
    /// As a register's output follows its clock: at one of its edges, but to
    /// either level, so it says nothing of a way beside it. The enable of a
    /// clock gate changes with the clock, and the gated clock still rises
    /// where that does.
    pub const CLOCKED: How = Self::CARRIED.and(Self::STATE);

    /// Either way of the two, or both.
    pub const fn and(self, other: How) -> How {
        How(self.0 | other.0)
    }

    /// How `a` follows `c`, where it follows `b` as `self` says and `b`
    /// follows `c` as `next` does.
    pub fn then(self, next: How) -> How {
        let (same, inverted) = (self.has(How::SAME), self.has(How::INVERTED));
        let (kept, turned) = (next.has(How::SAME), next.has(How::INVERTED));
        let mut how = (self.0 | next.0) & !(How::SAME.0 | How::INVERTED.0 | How::CARRIED.0);
        if same && kept || inverted && turned {
            how |= How::SAME.0;
        }
        if same && turned || inverted && kept {
            how |= How::INVERTED.0;
        }
        How(how | self.0 & next.0 & How::CARRIED.0)
    }

    pub fn has(self, what: How) -> bool {
        self.0 & what.0 == what.0
    }

    /// Whether it is the other, or its inverse, whatever else changes.
    pub fn carries(self) -> bool {
        self.0 & (How::LOGIC.0 | How::MUX.0 | How::STATE.0 | How::OPAQUE.0) == 0
    }

    /// Whether it is the other, or its inverse, or a gate that lets it
    /// through or holds it at one level.
    pub fn gated(self) -> bool {
        self.edge().is_some() && self.0 & (How::MUX.0 | How::STATE.0 | How::OPAQUE.0) == 0
    }

    /// How what acts at `edge` follows its signal.
    pub fn at(edge: Edge) -> How {
        match edge {
            Edge::Pos => How::COPY,
            Edge::Neg => How::NOT,
        }
    }

    /// The edge of the other at which it rises, if it is one and known.
    pub fn edge(self) -> Option<Edge> {
        match (self.has(How::SAME), self.has(How::INVERTED)) {
            (true, false) => Some(Edge::Pos),
            (false, true) => Some(Edge::Neg),
            _ => None,
        }
    }
}

/// The bits that `a` and `b` share, if any.
pub(crate) fn overlap(a: &Range<u64>, b: &Range<u64>) -> Option<Range<u64>> {
    let both = a.start.max(b.start)..a.end.min(b.end);
    (!both.is_empty()).then_some(both)
}

/// Which bits of part of a value are constant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fixed {
    None,
    /// All of them this.
    All(bool),
    Some,
}

/// Which of `bits` of `value` are constant, where that shows without
/// computing anything.
pub(crate) fn fixed(module: &Module, value: ValueId, bits: &Range<u64>) -> Fixed {
    match &module[value].op {
        Op::Constant(known) => {
            let first = known.bit(bits.start as u32);
            match bits.clone().all(|bit| known.bit(bit as u32) == first) {
                true => Fixed::All(first == Bit::One),
                false => Fixed::Some,
            }
        }
        Op::Extract { of, low } => fixed(module, *of, &(low + bits.start..low + bits.end)),
        Op::Concat(parts) => {
            let mut found =
                pieces(module, parts, bits).map(|(part, bits)| fixed(module, part, &bits));
            let first = found.next().expect("a part has bits");
            match found.all(|it| it == first) {
                true => first,
                false => Fixed::Some,
            }
        }
        _ => Fixed::None,
    }
}

/// The bits `bits` of what `parts` make side by side, as bits of each.
fn pieces(
    module: &Module,
    parts: &[ValueId],
    bits: &Range<u64>,
) -> impl Iterator<Item = (ValueId, Range<u64>)> {
    let mut low = 0;
    parts.iter().rev().filter_map(move |&part| {
        let from = low;
        low += module[part].width;
        let within = overlap(&(from..low), bits)?;
        Some((part, within.start - from..within.end - from))
    })
}

/// The bit of a signal that a bit of `value` is, or is the inverse of.
pub(crate) fn copied(module: &Module, mut value: ValueId, mut bit: u64) -> Option<(SignalId, u64)> {
    loop {
        (value, bit) = match &module[value].op {
            Op::Read { signal, low } => return Some((*signal, low + bit)),
            Op::Not(of) => (*of, bit),
            Op::Extract { of, low } => (*of, low + bit),
            Op::Concat(parts) => {
                let (part, bits) = pieces(module, parts, &(bit..bit + 1)).next()?;
                (part, bits.start)
            }
            _ => return None,
        };
    }
}

/// Bits of a signal that a value follows.
pub(crate) struct Behind {
    pub signal: SignalId,
    pub bits: Range<u64>,
    pub how: How,
    /// The outermost operation between that does more than copy or invert.
    pub logic: Option<ValueId>,
}

/// The bits of signals that `bits` of `value` follow.
pub(crate) fn behind(module: &Module, value: ValueId, bits: Range<u64>) -> Vec<Behind> {
    let mut found = Vec::new();
    // A value is shared by what uses it, so a chain of choices has more ways
    // through it than values.
    let mut seen = FxHashSet::default();
    let mut open = vec![(value, bits, How::COPY, None)];
    while let Some(step) = open.pop() {
        if !seen.insert(step.clone()) {
            continue;
        }
        let (at, bits, how, logic) = step;
        let whole = |value: ValueId| 0..module[value].width;
        let mut go = |value, bits, through: How| {
            let logic = logic.or((!through.carries()).then_some(at));
            open.push((value, bits, how.then(through), logic));
        };
        match &module[at].op {
            Op::Constant(_) | Op::Undef => {}
            Op::Read { signal, low } => {
                found.push(Behind {
                    signal: *signal,
                    bits: low + bits.start..low + bits.end,
                    how,
                    logic,
                });
            }
            Op::Not(of) => go(*of, bits, How::NOT),
            Op::Extract { of, low } => go(*of, low + bits.start..low + bits.end, How::COPY),
            Op::Concat(parts) => {
                pieces(module, parts, &bits).for_each(|(part, bits)| go(part, bits, How::COPY));
            }
            Op::Mux { arms, other, .. } => {
                // What an arm gives is chosen by each arm before it too.
                let mut reached = How::COPY;
                for (at, arm) in arms.iter().enumerate() {
                    // A constant arm makes it a gate, or the select itself.
                    let then = fixed(module, arm.then, &bits);
                    let rest = match at + 1 == arms.len() {
                        true => fixed(module, *other, &bits),
                        false => Fixed::None,
                    };
                    let selects = match [then, rest] {
                        [Fixed::None, Fixed::None] => How::SELECT,
                        [Fixed::All(true), Fixed::All(false)] => How::COPY,
                        [Fixed::All(false), Fixed::All(true)] => How::NOT,
                        [Fixed::All(true), Fixed::None] | [Fixed::None, Fixed::All(false)] => {
                            How::GATE
                        }
                        [Fixed::All(false), Fixed::None] | [Fixed::None, Fixed::All(true)] => {
                            How::NOT.and(How::LOGIC)
                        }
                        _ => How::ANY,
                    };
                    go(arm.select, 0..1, reached.then(selects));
                    reached = reached.then(match selects {
                        How::SELECT => How::ARM,
                        _ => How::GATE,
                    });
                    go(arm.then, bits.clone(), reached);
                }
                go(*other, bits, reached);
            }
            Op::Pick { of, at, .. } => {
                go(*at, whole(*at), selects(module, &[*of]));
                go(*of, whole(*of), How::ARM);
            }
            Op::Put { of, at, with, .. } => {
                go(*at, whole(*at), selects(module, &[*of, *with]));
                go(*of, bits, How::ARM);
                go(*with, whole(*with), How::ARM);
            }
            Op::Parity(of) => go(*of, whole(*of), How::ANY),
            Op::Binary { op, lhs, rhs } => {
                for (of, other) in [(*lhs, *rhs), (*rhs, *lhs)] {
                    let single = module[of].width == 1;
                    let (bits, how) = match (op, fixed(module, other, &bits)) {
                        // It is the other operand's constant.
                        (Binary::And, Fixed::All(false)) | (Binary::Or, Fixed::All(true)) => {
                            continue;
                        }
                        (Binary::And, Fixed::All(true))
                        | (Binary::Or | Binary::Xor, Fixed::All(false)) => {
                            (bits.clone(), How::COPY)
                        }
                        (Binary::Xor, Fixed::All(true)) => (bits.clone(), How::NOT),
                        (Binary::And | Binary::Or, _) => (bits.clone(), How::GATE),
                        (Binary::Xor, _) => (bits.clone(), How::ANY),
                        (Binary::Eq, Fixed::All(true)) | (Binary::Ne, Fixed::All(false))
                            if single =>
                        {
                            (0..1, How::COPY)
                        }
                        (Binary::Eq, Fixed::All(false)) | (Binary::Ne, Fixed::All(true))
                            if single =>
                        {
                            (0..1, How::NOT)
                        }
                        // Nothing above a bit has a part in it.
                        (Binary::Add | Binary::Sub | Binary::Mul, _) => (0..bits.end, How::ANY),
                        _ => (whole(of), How::ANY),
                    };
                    go(of, bits, how);
                }
            }
        }
    }
    found
}

/// How a word follows an index into, or in, the words `from`: a constant
/// among them is changed by the index alone.
fn selects(module: &Module, from: &[ValueId]) -> How {
    match (from.iter()).all(|&of| fixed(module, of, &(0..module[of].width)) == Fixed::None) {
        true => How::SELECT,
        false => How::ANY,
    }
}

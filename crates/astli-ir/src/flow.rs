//! Which bits of a module's signals each bit of a value depends on, and
//! what stands between.

use std::ops::Range;

use astli_sema::Bit;
use rustc_hash::FxHashSet;

use crate::{Binary, Edge, Module, Op, SignalId, ValueId};

/// How one bit follows another, over all the ways it does.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    /// It changes because the other does, not only because the other
    /// selects what it is.
    pub const CARRIED: How = How(64);

    pub const COPY: How = Self::SAME.and(Self::CARRIED);
    pub const NOT: How = Self::INVERTED.and(Self::CARRIED);
    /// In a way that keeps no direction.
    pub const EITHER: How = Self::COPY.and(Self::INVERTED);
    pub const ANY: How = Self::EITHER.and(Self::LOGIC);
    /// As what a register gives follows its clock: at one of its edges, but
    /// to either level, so it says nothing of a way beside it. A clock gate's
    /// enable changes with the clock, and the clock it gates still rises where
    /// that does.
    pub const CLOCKED: How = Self::CARRIED.and(Self::STATE);
    pub const SELECT: How = How(Self::SAME.0 | Self::INVERTED.0 | Self::MUX.0);
    /// As what is not lowered may.
    pub const UNKNOWN: How = Self::ANY.and(Self::OPAQUE);

    /// Either way of the two, or both.
    pub const fn and(self, other: How) -> How {
        How(self.0 | other.0)
    }

    /// How `a` follows `c`, where it follows `b` as `self` says and `b`
    /// follows `c` as `next` does.
    pub fn then(self, next: How) -> How {
        const DIRECTION: u8 = How::SAME.0 | How::INVERTED.0;
        let swapped = (self.0 & How::SAME.0) << 1 | (self.0 & How::INVERTED.0) >> 1;
        let mut direction = 0;
        if next.has(How::SAME) {
            direction |= self.0 & DIRECTION;
        }
        if next.has(How::INVERTED) {
            direction |= swapped;
        }
        let carried = self.0 & next.0 & How::CARRIED.0;
        let through = (self.0 | next.0) & !(DIRECTION | How::CARRIED.0);
        How(direction | carried | through)
    }

    pub fn has(self, what: How) -> bool {
        self.0 & what.0 == what.0
    }

    /// Whether anything but wires and inverters stands between.
    pub fn is_logic(self) -> bool {
        self.0 & (How::LOGIC.0 | How::MUX.0 | How::OPAQUE.0) != 0
    }

    /// How what acts at `edge` follows its signal.
    pub fn at(edge: Edge) -> How {
        match edge {
            Edge::Pos => How::COPY,
            Edge::Neg => How::NOT,
        }
    }

    /// The edge of the other at which it rises; `None` where that is either
    /// one, or it only follows a register clocked by it.
    pub fn edge(self) -> Option<Edge> {
        match (self.has(How::SAME), self.has(How::INVERTED)) {
            (true, false) => Some(Edge::Pos),
            (false, true) => Some(Edge::Neg),
            _ => None,
        }
    }
}

/// The bits `to` of a word follow the bits `from` of a signal.
#[derive(Debug, Clone)]
pub(crate) struct Flow {
    pub to: Range<u64>,
    pub signal: SignalId,
    pub from: Range<u64>,
    /// Whether each bit follows the one at its own place alone, rather than
    /// all of them.
    pub aligned: bool,
    pub how: How,
}

impl std::fmt::Debug for How {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:07b}", self.0)
    }
}

impl Flow {
    /// The bits followed by those of `to` that `bits` overlaps, if any.
    pub fn behind(&self, bits: &Range<u64>) -> Option<Range<u64>> {
        let (low, high) = (bits.start.max(self.to.start), bits.end.min(self.to.end));
        if low >= high {
            return None;
        }
        Some(match self.aligned {
            true => {
                let at = |bit| self.from.start + (bit - self.to.start);
                at(low)..at(high)
            }
            false => self.from.clone(),
        })
    }
}

/// Where the bits being followed go.
#[derive(Clone, PartialEq, Eq, Hash)]
enum To {
    /// Each to its own place, the first here.
    From(u64),
    /// All to each of these.
    Each(Range<u64>),
}

/// The constant bits of part of a value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixed {
    None,
    /// All of them this.
    All(bool),
    Some,
}

/// What the bits `bits` of `value` follow, the first of them counted as
/// bit `at`.
pub(crate) fn flows(module: &Module, value: ValueId, bits: Range<u64>, at: u64) -> Vec<Flow> {
    let mut walk = Walk {
        module,
        seen: FxHashSet::default(),
        open: Vec::new(),
        found: Vec::new(),
    };
    walk.follow(value, bits, To::From(at), How::COPY);
    while let Some((value, bits, to, how)) = walk.open.pop() {
        walk.visit(value, bits, to, how);
    }
    walk.found
}

type Step = (ValueId, Range<u64>, To, How);

struct Walk<'m> {
    module: &'m Module,
    /// A value is shared by what uses it, so without this a chain of
    /// choices would be walked once for each path through it.
    seen: FxHashSet<Step>,
    open: Vec<Step>,
    found: Vec<Flow>,
}

impl Walk<'_> {
    fn follow(&mut self, value: ValueId, bits: Range<u64>, to: To, how: How) {
        if bits.is_empty() {
            return;
        }
        let step = (value, bits, to, how);
        if self.seen.insert(step.clone()) {
            self.open.push(step);
        }
    }

    fn visit(&mut self, value: ValueId, bits: Range<u64>, to: To, how: How) {
        let module = self.module;
        let each = match &to {
            To::From(at) => To::Each(*at..at + (bits.end - bits.start)),
            To::Each(_) => to.clone(),
        };
        let whole = |value: ValueId| 0..module[value].width;
        match &module[value].op {
            Op::Constant(_) | Op::Undef => {}
            Op::Read { signal, low } => {
                let from = low + bits.start..low + bits.end;
                let (to, aligned) = match to {
                    To::From(at) => (at..at + (bits.end - bits.start), true),
                    To::Each(to) => {
                        let aligned = to.end - to.start == 1 && from.end - from.start == 1;
                        (to, aligned)
                    }
                };
                self.found.push(Flow {
                    to,
                    signal: *signal,
                    from,
                    aligned,
                    how,
                });
            }
            Op::Not(of) => self.follow(*of, bits, to, how.then(How::NOT)),
            Op::Parity(of) => self.follow(*of, whole(*of), each, how.then(How::ANY)),
            Op::Binary { op, lhs, rhs } => {
                self.binary(*op, [*lhs, *rhs], bits, to, each, how);
            }
            Op::Mux {
                select,
                then,
                other,
            } => {
                let fixed = [then, other].map(|arm| self.fixed(*arm, &bits));
                let selects = match fixed {
                    [Fixed::None, Fixed::None] => How::SELECT,
                    // The select itself, or its inverse.
                    [Fixed::All(true), Fixed::All(false)] => How::COPY,
                    [Fixed::All(false), Fixed::All(true)] => How::NOT,
                    // A gate written as a choice.
                    [Fixed::All(true), Fixed::None] | [Fixed::None, Fixed::All(false)] => {
                        How::COPY.and(How::LOGIC)
                    }
                    [Fixed::All(false), Fixed::None] | [Fixed::None, Fixed::All(true)] => {
                        How::NOT.and(How::LOGIC)
                    }
                    _ => How::ANY,
                };
                self.follow(*select, 0..1, each, how.then(selects));
                let arm = how.then(How::COPY.and(match selects == How::SELECT {
                    true => How::MUX,
                    false => How::LOGIC,
                }));
                self.follow(*then, bits.clone(), to.clone(), arm);
                self.follow(*other, bits, to, arm);
            }
            Op::Extract { of, low } => {
                self.follow(*of, low + bits.start..low + bits.end, to, how);
            }
            Op::Concat(parts) => {
                let mut low = 0;
                for run in parts.chunk_by(|a, b| a == b).rev() {
                    let has = module[run[0]].width;
                    let high = low + has * run.len() as u64;
                    // A bit repeated, as an extended sign is.
                    if has == 1 && run.len() > 1 {
                        let (from, end) = (low.max(bits.start), high.min(bits.end));
                        if from < end {
                            let to = match &to {
                                To::From(at) => {
                                    To::Each(at + (from - bits.start)..at + (end - bits.start))
                                }
                                each => each.clone(),
                            };
                            self.follow(run[0], 0..1, to, how);
                        }
                        low = high;
                        continue;
                    }
                    for &part in run {
                        let (from, end) = (low.max(bits.start), (low + has).min(bits.end));
                        if from < end {
                            let to = match &to {
                                To::From(at) => To::From(at + (from - bits.start)),
                                each => each.clone(),
                            };
                            self.follow(part, from - low..end - low, to, how);
                        }
                        low += has;
                    }
                }
            }
            Op::Pick { of, at } => {
                let selects = self.selects(&[*of]);
                self.follow(*at, whole(*at), each.clone(), how.then(selects));
                let how = how.then(How::COPY.and(How::MUX));
                self.follow(*of, whole(*of), each, how);
            }
            Op::Put { of, at, with } => {
                let selects = self.selects(&[*of, *with]);
                self.follow(*at, whole(*at), each.clone(), how.then(selects));
                let how = how.then(How::COPY.and(How::MUX));
                self.follow(*with, whole(*with), each, how);
                self.follow(*of, bits, to, how);
            }
        }
    }

    fn binary(
        &mut self,
        op: Binary,
        operands: [ValueId; 2],
        bits: Range<u64>,
        to: To,
        each: To,
        how: How,
    ) {
        let [lhs, rhs] = operands;
        let width = self.module[lhs].width;
        match op {
            Binary::And | Binary::Or | Binary::Xor => {
                for (operand, other) in [(lhs, rhs), (rhs, lhs)] {
                    let through = match (op, self.fixed(other, &bits)) {
                        // It is the other operand's constant.
                        (Binary::And, Fixed::All(false)) | (Binary::Or, Fixed::All(true)) => {
                            continue;
                        }
                        (Binary::And, Fixed::All(true))
                        | (Binary::Or | Binary::Xor, Fixed::All(false)) => How::COPY,
                        (Binary::Xor, Fixed::All(true)) => How::NOT,
                        (Binary::Xor, _) => How::ANY,
                        _ => How::COPY.and(How::LOGIC),
                    };
                    self.follow(operand, bits.clone(), to.clone(), how.then(through));
                }
            }
            Binary::Eq | Binary::Ne => {
                for (operand, other) in [(lhs, rhs), (rhs, lhs)] {
                    let through = match self.fixed(other, &(0..width)) {
                        Fixed::All(bit) if bit == (op == Binary::Eq) => How::COPY,
                        Fixed::All(_) => How::NOT,
                        _ => How::EITHER,
                    };
                    let through = match width {
                        1 if through != How::EITHER => through,
                        _ => through.and(How::LOGIC),
                    };
                    self.follow(operand, 0..width, each.clone(), how.then(through));
                }
            }
            // Nothing above a bit has a part in it.
            Binary::Add | Binary::Sub | Binary::Mul => {
                for operand in operands {
                    self.follow(operand, 0..bits.end, each.clone(), how.then(How::ANY));
                }
            }
            Binary::Shl | Binary::ShrU | Binary::ShrS => {
                let from = match op {
                    Binary::Shl => 0..bits.end,
                    _ => bits.start..width,
                };
                let shifted = How::COPY.and(How::LOGIC);
                self.follow(lhs, from, each.clone(), how.then(shifted));
                self.follow(rhs, 0..width, each, how.then(How::ANY));
            }
            Binary::DivU
            | Binary::DivS
            | Binary::RemU
            | Binary::RemS
            | Binary::LtU
            | Binary::LtS
            | Binary::LeU
            | Binary::LeS => {
                for operand in operands {
                    self.follow(operand, 0..width, each.clone(), how.then(How::ANY));
                }
            }
        }
    }

    /// How a word follows what selects from, or in, the words `from`: a
    /// constant among them is changed by the select alone.
    fn selects(&self, from: &[ValueId]) -> How {
        let none = (from.iter())
            .all(|&value| self.fixed(value, &(0..self.module[value].width)) == Fixed::None);
        if none { How::SELECT } else { How::ANY }
    }

    fn fixed(&self, value: ValueId, bits: &Range<u64>) -> Fixed {
        fixed(self.module, value, bits)
    }
}

/// What each bit of `value` is, where they are all one constant.
pub(crate) fn constant(module: &Module, value: ValueId) -> Option<bool> {
    match fixed(module, value, &(0..module[value].width)) {
        Fixed::All(bit) => Some(bit),
        Fixed::None | Fixed::Some => None,
    }
}

/// Which of `bits` of `value` are constant, where that shows without
/// looking through an operation.
fn fixed(module: &Module, value: ValueId, bits: &Range<u64>) -> Fixed {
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
            let mut low = 0;
            let mut found = None;
            for &part in parts.iter().rev() {
                let high = low + module[part].width;
                let (from, end) = (low.max(bits.start), high.min(bits.end));
                if from < end {
                    let fixed = fixed(module, part, &(from - low..end - low));
                    if found.is_some_and(|found| found != fixed) {
                        return Fixed::Some;
                    }
                    found = Some(fixed);
                }
                low = high;
            }
            found.expect("a part has bits")
        }
        _ => Fixed::None,
    }
}

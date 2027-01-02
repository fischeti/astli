//! The values of two versions in one place, and whether two of them are the
//! same: the same operations, or else compared with random inputs.

use std::collections::HashMap;

use astli_sema::{Bit, Bits as Word};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::build::Values;
use crate::{Binary, Op, SignalId, Source, Value, ValueId};

/// How many random inputs two values are compared with at most, and how many
/// operations on 64 bits that may take, past which there are fewer.
const INPUTS: u64 = 500;
const WORK: u64 = 1_000_000;

/// Up to how many bits of input all are tried.
const ALL: u64 = 12;

/// The values of both versions, each made once, so that two are the same
/// where their ids are.
#[derive(Default)]
pub struct Joint {
    pub values: Values,
    known: FxHashMap<(Op, u64), ValueId>,
    settled: FxHashSet<ValueId>,
    /// What values read: a signal both have, or what only one has and cannot
    /// be looked through. Whether anything is known of what it holds.
    leaves: Vec<(String, bool)>,
    of_name: HashMap<String, SignalId>,
    compared: FxHashMap<(ValueId, ValueId), Same>,
}

/// Whether two values are one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Same {
    Yes,
    No,
    /// They are not the same operations, but gave the same.
    Maybe,
}

impl Joint {
    pub fn leaf(&mut self, name: String, known: bool) -> SignalId {
        if let Some(&leaf) = self.of_name.get(&name) {
            return leaf;
        }
        let leaf = SignalId::new(self.leaves.len());
        self.leaves.push((name.clone(), known));
        self.of_name.insert(name, leaf);
        leaf
    }

    /// The one value that does what `id` does.
    pub fn settle(&mut self, id: ValueId) -> ValueId {
        if self.settled.contains(&id) {
            return id;
        }
        let Value {
            mut op,
            width,
            source,
        } = self.values.0[id.index()].clone();
        let mut operands = Vec::new();
        op.operands(|it| operands.push(*it));
        let mut operands = (operands.into_iter())
            .map(|it| self.settle(it))
            .collect::<Vec<_>>()
            .into_iter();
        op.operands(|it| *it = operands.next().expect("as many as there were"));
        match &mut op {
            Op::Binary { op, lhs, rhs } => {
                use Binary::{Add, And, Eq, Mul, Ne, Or, Xor};
                if matches!(op, And | Or | Xor | Add | Mul | Eq | Ne) && rhs < lhs {
                    std::mem::swap(lhs, rhs);
                }
            }
            Op::Concat(parts) => {
                let parts = std::mem::take(parts);
                let joined = self.joined(parts, source);
                if let [one] = joined[..] {
                    return one;
                }
                op = Op::Concat(joined);
            }
            _ => {}
        }
        if let Some(&known) = self.known.get(&(op.clone(), width)) {
            return known;
        }
        self.values.0.push(Value {
            op: op.clone(),
            width,
            source,
        });
        let id = ValueId::new(self.values.0.len() - 1);
        self.known.insert((op, width), id);
        self.settled.insert(id);
        id
    }

    /// `parts` without one that is parts itself, and with those that are next
    /// to each other in one value as one.
    fn joined(&mut self, parts: Vec<ValueId>, source: Source) -> Vec<ValueId> {
        let mut flat = Vec::new();
        for part in parts {
            match &self.values.0[part.index()].op {
                Op::Concat(inner) => flat.extend(inner.iter().copied()),
                _ => flat.push(part),
            }
        }
        let mut joined: Vec<ValueId> = Vec::new();
        for part in flat {
            let above = joined.last().map(|it| &self.values.0[it.index()]);
            let value = &self.values.0[part.index()];
            let width = above.map_or(0, |it| it.width) + value.width;
            let one = match (above.map(|it| &it.op), &value.op) {
                (Some(&Op::Read { signal, low: high }), &Op::Read { signal: of, low })
                    if signal == of && high == low + value.width =>
                {
                    Some(Op::Read { signal, low })
                }
                (Some(&Op::Extract { of, low: high }), &Op::Extract { of: also, low })
                    if of == also && high == low + value.width =>
                {
                    Some(Op::Extract { of, low })
                }
                (Some(Op::Undef), Op::Undef) => Some(Op::Undef),
                (Some(Op::Constant(high)), Op::Constant(low))
                    if width <= u64::from(Word::MAX_WIDTH) =>
                {
                    Some(Op::Constant(Word::concat([high, low])))
                }
                _ => None,
            };
            let Some(op) = one else {
                joined.push(part);
                continue;
            };
            let whole = match op {
                Op::Extract { of, low: 0 } if self.values.width(of) == width => of,
                _ => {
                    self.values.0.push(Value { op, width, source });
                    self.settle(ValueId::new(self.values.0.len() - 1))
                }
            };
            *joined.last_mut().expect("it was joined with one") = whole;
        }
        joined
    }

    /// Some text for `value`.
    pub fn show(&self, value: ValueId) -> String {
        match &self.values.0[value.index()].op {
            Op::Constant(bits) => bits.to_string(),
            Op::Read { signal, .. } => {
                let name = &self.leaves[signal.index()].0;
                let name = name
                    .strip_prefix("old ")
                    .or(name.strip_prefix("new "))
                    .unwrap_or(name);
                format!("`{name}`")
            }
            Op::Not(of) => match &self.values.0[of.index()].op {
                Op::Read { .. } => format!("not {}", self.show(*of)),
                _ => "logic".to_string(),
            },
            _ => "logic".to_string(),
        }
    }

    pub fn same(&mut self, a: ValueId, b: ValueId) -> Same {
        if a == b {
            return Same::Yes;
        }
        if self.values.width(a) != self.values.width(b) {
            return Same::No;
        }
        if let Some(&same) = self.compared.get(&(a, b)) {
            return same;
        }
        let same = self.tried(a, b);
        self.compared.insert((a, b), same);
        same
    }

    /// Tries inputs on `a` and `b`: all of them where they are few.
    fn tried(&mut self, a: ValueId, b: ValueId) -> Same {
        let mut below: Vec<_> = self.values.below(a);
        below.extend(self.values.below(b));
        below.sort_unstable();
        below.dedup();
        // How wide each signal that is read is as far as it is, and what of it
        // is read.
        let mut leaves: Vec<(SignalId, u64)> = Vec::new();
        let mut reads = Vec::new();
        let mut constants: FxHashMap<u64, Vec<Word>> = FxHashMap::default();
        let mut work = 0;
        for &id in &below {
            let Value { op, width, .. } = &self.values.0[id.index()];
            work += 4 + width / 64;
            match op {
                &Op::Read { signal, low } => {
                    match leaves.iter_mut().find(|it| it.0 == signal) {
                        Some(leaf) => leaf.1 = leaf.1.max(low + width),
                        None => leaves.push((signal, low + width)),
                    }
                    reads.push((signal, low, *width));
                }
                Op::Constant(bits) => constants.entry(*width).or_default().push(bits.clone()),
                _ => {}
            }
        }
        if work > WORK {
            return Same::Maybe;
        }
        let known = leaves.iter().all(|it| self.leaves[it.0.index()].1);
        let inputs: u64 = leaves.iter().map(|it| it.1).sum();
        let all = known && inputs <= ALL && work << inputs <= WORK;
        let tries = match all {
            true => 1 << inputs,
            false => INPUTS.min(WORK / work),
        };
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut equal = true;
        for at in 0..tries {
            let mut given: FxHashMap<SignalId, Word> = FxHashMap::default();
            let mut left = at;
            for &(leaf, width) in &leaves {
                let word = match (self.leaves[leaf.index()].1, all) {
                    (false, _) => Word::filled(width as u32, false, Bit::X),
                    (true, true) => {
                        let word = Word::from_u64(width as u32, false, left);
                        left >>= width;
                        word
                    }
                    (true, false) => random.word(width as u32),
                };
                given.insert(leaf, word);
            }
            if !all {
                // What is compared with a constant is rarely it by chance.
                for &(signal, low, width) in &reads {
                    if let Some(some) = constants.get(&width)
                        && self.leaves[signal.index()].1
                        && random.below(4) == 0
                    {
                        let word = given.get_mut(&signal).expect("it is read");
                        word.write(low as i64, &some[random.below(some.len())]);
                    }
                }
            }
            let mut results: FxHashMap<ValueId, Word> = FxHashMap::default();
            for &id in &below {
                let result = self.result(id, &given, &results);
                results.insert(id, result);
            }
            let (a, b) = (&results[&a], &results[&b]);
            if a != b {
                equal = false;
                // A bit that is not known is no difference.
                let differ = a.xor(b);
                if (0..differ.width()).any(|at| differ.bit(at) == Bit::One) {
                    return Same::No;
                }
            }
        }
        match all && equal {
            true => Same::Yes,
            false => Same::Maybe,
        }
    }

    /// What `id` is where the signals hold `given`, and the values before it
    /// are `results`.
    fn result(
        &self,
        id: ValueId,
        given: &FxHashMap<SignalId, Word>,
        results: &FxHashMap<ValueId, Word>,
    ) -> Word {
        let Value { op, width, .. } = &self.values.0[id.index()];
        let width = *width as u32;
        let unknown = || Word::filled(width, false, Bit::X);
        // A row past the end, or one that is not known, is none.
        let place = |at: &ValueId, row: u64| {
            let low = results[at].to_u64()?.checked_mul(row)?;
            i64::try_from(low).ok()
        };
        match op {
            Op::Constant(bits) => bits.clone(),
            Op::Undef => unknown(),
            Op::Read { signal, low } => given[signal].slice(*low as i64, width),
            Op::Not(of) => results[of].not(),
            Op::Parity(of) => Word::bit_value(results[of].reduce_xor()),
            Op::Binary { op, lhs, rhs } => {
                let (a, b) = (&results[lhs], &results[rhs]);
                match op {
                    Binary::And => a.and(b),
                    Binary::Or => a.or(b),
                    Binary::Xor => a.xor(b),
                    _ if a.has_unknown() || b.has_unknown() => unknown(),
                    _ => op.of(a, b).unwrap_or_else(unknown),
                }
            }
            Op::Mux { arms, other, .. } => {
                let mut result = results[other].clone();
                for arm in arms.iter().rev() {
                    match results[&arm.select].bit(0) {
                        Bit::One => result = results[&arm.then].clone(),
                        Bit::Zero => {}
                        Bit::X | Bit::Z => result = result.merge(&results[&arm.then]),
                    }
                }
                result
            }
            Op::Extract { of, low } => results[of].slice(*low as i64, width),
            Op::Concat(parts) => Word::concat(parts.iter().map(|it| &results[it])),
            Op::Pick { of, at, row } => match place(at, *row) {
                Some(low) => results[of].slice(low, width),
                None => unknown(),
            },
            Op::Put {
                of,
                at,
                row,
                low,
                with,
            } => match place(at, *row) {
                Some(at) => {
                    let mut result = results[of].clone();
                    result.write(at.saturating_add(*low as i64), &results[with]);
                    result
                }
                None if results[at].has_unknown() => unknown(),
                None => results[of].clone(),
            },
        }
    }
}

/// xorshift64*: the same inputs each time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        ((self.next() >> 16) % bound as u64) as usize
    }

    /// Any word, but more often than by chance one with few bits set, or few
    /// that are not.
    fn word(&mut self, width: u32) -> Word {
        let how = self.below(4);
        let words: Vec<u64> = (0..width.div_ceil(64))
            .map(|_| match how {
                0 => self.next() & self.next() & self.next(),
                1 => self.next() | self.next() | self.next(),
                _ => self.next(),
            })
            .collect();
        Word::from_words(width, &words)
    }
}

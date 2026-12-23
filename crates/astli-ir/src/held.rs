//! What the variables of a process hold as it is run symbolically: for each
//! bit written so far, its value, and whether every path wrote it.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;

use astli_sema::SymbolId;
use rustc_hash::FxHashMap;

use crate::build::Values;
use crate::{Binary, SignalId, Source, ValueId};

/// A variable a process may write: a signal of the module, or one a block
/// of the process declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Variable {
    Signal(SignalId),
    Local(SymbolId),
}

/// When an assignment is seen: by the statements after it, or once the
/// process is done, as a nonblocking one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Seen {
    Now,
    Later,
}

/// On which of the paths to a point something was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum When {
    Always,
    /// On those where this one-bit value is 1.
    If(ValueId),
}

/// Bits of a variable written together.
#[derive(Debug, Clone)]
pub(crate) struct Piece {
    pub bits: Range<u64>,
    /// What they hold on the paths that wrote them.
    pub value: ValueId,
    pub when: When,
}

/// The bits of a variable some path wrote, lowest first and apart.
pub(crate) type Track = Vec<Piece>;

/// What a variable of a block holds before it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// An automatic variable of four states: nothing defined.
    Undefined,
    /// An automatic variable of two states.
    Zero,
    /// What the process left there when it last ran, which is a state no
    /// signal shows.
    Kept,
}

/// A bit held at one level, as an asynchronous reset is where the process
/// is run for each of its levels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pin {
    pub signal: SignalId,
    pub bit: u64,
    pub level: bool,
}

type Key = (Variable, Seen);

#[derive(Default)]
pub(crate) struct Held {
    tracks: FxHashMap<Key, Track>,
    /// For each branch around the point, outermost first, what each
    /// variable written in it held before it.
    saved: Vec<FxHashMap<Key, Option<Track>>>,
    locals: FxHashMap<SymbolId, Start>,
    pin: Option<Pin>,
    /// Whether the pinned bit was read.
    tested: Cell<bool>,
    /// Signals the process must not read.
    barred: Vec<SignalId>,
    /// The conditions made so far, so that bits written on the same paths
    /// have the same one.
    met: FxHashMap<(ValueId, Option<When>, Option<When>), Option<When>>,
    inverted: FxHashMap<ValueId, ValueId>,
}

/// What each variable a branch wrote holds after it.
pub(crate) type Branch = BTreeMap<Key, Track>;

impl Held {
    /// Before a process that sees `pin` at its level, and reads none of
    /// `barred`.
    pub fn new(pin: Option<Pin>, barred: Vec<SignalId>) -> Held {
        Held {
            pin,
            barred,
            ..Held::default()
        }
    }

    pub fn declares(&self, local: SymbolId) -> bool {
        self.locals.contains_key(&local)
    }

    pub fn declare(&mut self, local: SymbolId, start: Start) {
        self.locals.insert(local, start);
    }

    /// Ends the block that declares `local`.
    pub fn forget(&mut self, local: SymbolId) {
        self.locals.remove(&local);
        let key = (Variable::Local(local), Seen::Now);
        self.tracks.remove(&key);
    }

    /// Whether the pinned bit was read.
    pub fn tested(&self) -> bool {
        self.tested.get()
    }

    /// Whether `variable` may hold anything but what the signal does.
    pub fn has(&self, variable: Variable) -> bool {
        match variable {
            Variable::Local(_) => true,
            Variable::Signal(signal) => {
                self.tracks.contains_key(&(variable, Seen::Now))
                    || self.pin.is_some_and(|pin| pin.signal == signal)
            }
        }
    }

    /// The `bits` of `variable`; `None` where a path has not written them
    /// and what they hold is not known.
    pub fn read(
        &self,
        values: &mut Values,
        variable: Variable,
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        let track = self.tracks.get(&(variable, Seen::Now));
        let mut parts = Vec::new();
        let mut low = bits.start;
        for piece in track.into_iter().flatten() {
            let (from, to) = (piece.bits.start.max(low), piece.bits.end.min(bits.end));
            if from >= to {
                continue;
            }
            if low < from {
                parts.push(self.before(values, variable, low..from, source)?);
            }
            let within = from - piece.bits.start;
            let mut value = values.extract(piece.value, within, to - from, source);
            if let When::If(written) = piece.when {
                let before = self.before(values, variable, from..to, source)?;
                value = values.mux(written, value, before, source);
            }
            parts.push(value);
            low = to;
        }
        if low < bits.end {
            parts.push(self.before(values, variable, low..bits.end, source)?);
        }
        parts.reverse();
        Some(values.concat(parts, source))
    }

    /// The `bits` of `variable` before the process.
    fn before(
        &self,
        values: &mut Values,
        variable: Variable,
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        let signal = match variable {
            Variable::Signal(signal) => signal,
            Variable::Local(local) => {
                let width = bits.end - bits.start;
                return match self.locals.get(&local)? {
                    Start::Undefined => Some(values.undef(width, source)),
                    Start::Zero => Some(values.filled(false, width, source)),
                    Start::Kept => None,
                };
            }
        };
        if self.barred.contains(&signal) {
            return None;
        }
        let pinned = (self.pin).filter(|pin| pin.signal == signal && bits.contains(&pin.bit));
        let Some(pin) = pinned else {
            return Some(values.read(signal, bits, source));
        };
        self.tested.set(true);
        let mut parts = Vec::new();
        if pin.bit + 1 < bits.end {
            parts.push(values.read(signal, pin.bit + 1..bits.end, source));
        }
        parts.push(values.filled(pin.level, 1, source));
        if bits.start < pin.bit {
            parts.push(values.read(signal, bits.start..pin.bit, source));
        }
        Some(values.concat(parts, source))
    }

    /// The track of `key`, which is about to change.
    fn edit(&mut self, key: Key) -> &mut Track {
        if let Some(saved) = self.saved.last_mut() {
            saved
                .entry(key)
                .or_insert_with(|| self.tracks.get(&key).cloned());
        }
        self.tracks.entry(key).or_default()
    }

    /// Gives `bits` of `variable` the value `value`.
    pub fn write(
        &mut self,
        values: &mut Values,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        value: ValueId,
        source: Source,
    ) {
        let piece = Piece {
            bits,
            value,
            when: When::Always,
        };
        put(values, self.edit((variable, seen)), piece, source);
    }

    /// Enters a branch: what is written from here on is taken back by
    /// [`leave`](Self::leave).
    pub fn enter(&mut self) {
        self.saved.push(FxHashMap::default());
    }

    /// Leaves the branch last entered, with what it wrote.
    pub fn leave(&mut self) -> Branch {
        let saved = self.saved.pop().expect("a branch was entered");
        let mut branch = Branch::new();
        for (key, before) in saved {
            let after = match before {
                Some(before) => self.tracks.insert(key, before),
                None => self.tracks.remove(&key),
            };
            // A variable the branch declares is gone by its end.
            if let Some(after) = after {
                branch.insert(key, after);
            }
        }
        branch
    }

    /// Goes on from the first of `arms` whose condition is 1, or from `rest`
    /// where none is. Where that cannot be, as `complete` says, bits that
    /// every arm writes are undefined there rather than left alone.
    pub fn choose(
        &mut self,
        values: &mut Values,
        arms: &[(ValueId, Branch)],
        rest: &Branch,
        complete: bool,
        source: Source,
    ) {
        let mut keys: Vec<Key> = (arms.iter().map(|(_, arm)| arm).chain([rest]))
            .flat_map(|arm| arm.keys().copied())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            let base = self.tracks.get(&key).cloned().unwrap_or_default();
            let of = |branch: &Branch| branch.get(&key).cloned();
            let mut after = of(rest).unwrap_or_else(|| base.clone());
            if complete {
                let each = arms.iter().map(|(_, arm)| arm.get(&key).unwrap_or(&base));
                fill(values, &mut after, each, source);
            }
            for (condition, arm) in arms.iter().rev() {
                let arm = arm.get(&key).unwrap_or(&base);
                after = self.join(values, *condition, arm, &after, source);
            }
            *self.edit(key) = after;
        }
    }

    /// `then` where `condition` is 1, else `other`.
    fn join(
        &mut self,
        values: &mut Values,
        condition: ValueId,
        then: &Track,
        other: &Track,
        source: Source,
    ) -> Track {
        let mut joined = Track::new();
        for (bits, then, other) in split(then, other) {
            let mut value = |piece: Option<&Piece>| Some(cut(values, piece?, &bits, source));
            let (one, two) = (value(then), value(other));
            let value = match (one, two) {
                (Some(one), Some(two)) => values.mux(condition, one, two, source),
                (one, two) => one.or(two).expect("a piece of either"),
            };
            let when = |piece: Option<&Piece>| piece.map(|piece| piece.when);
            // Neither condition is a constant 0, but what they make may be.
            if let Some(when) = self.met(values, condition, when(then), when(other), source) {
                joined.push(Piece { bits, value, when });
            }
        }
        joined
    }

    fn inverse(&mut self, values: &mut Values, of: ValueId, source: Source) -> ValueId {
        *(self.inverted.entry(of)).or_insert_with(|| values.not(of, source))
    }

    /// The paths of `then` where `condition` is 1, and those of `other`
    /// where it is not.
    fn met(
        &mut self,
        values: &mut Values,
        condition: ValueId,
        then: Option<When>,
        other: Option<When>,
        source: Source,
    ) -> Option<When> {
        use When::*;
        if then == other {
            return then;
        }
        let key = (condition, then, other);
        if let Some(&met) = self.met.get(&key) {
            return met;
        }
        let made = match (then, other) {
            (Some(If(then)), Some(If(other))) => values.mux(condition, then, other, source),
            (Some(Always), None) => condition,
            (Some(Always), Some(If(other))) => values.binary(Binary::Or, condition, other, source),
            (Some(If(then)), None) => values.binary(Binary::And, condition, then, source),
            (then, other) => {
                let not = self.inverse(values, condition, source);
                match (then, other) {
                    (None, Some(If(other))) => values.binary(Binary::And, not, other, source),
                    (Some(If(then)), _) => values.binary(Binary::Or, not, then, source),
                    _ => not,
                }
            }
        };
        let met = when(values, made);
        self.met.insert(key, met);
        met
    }

    /// What each signal written holds once the process is done, bits
    /// written on the same paths in one piece where they touch.
    pub fn finish(mut self, values: &mut Values, source: Source) -> Vec<(SignalId, Track)> {
        let mut keys: Vec<Key> = self.tracks.keys().copied().collect();
        keys.sort_unstable();
        let mut finished: Vec<(SignalId, Track)> = Vec::new();
        for (variable, seen) in keys {
            let Variable::Signal(signal) = variable else {
                continue;
            };
            let track = std::mem::take(self.edit((variable, seen)));
            match finished.last_mut() {
                // What was not blocking is written over the rest.
                Some((last, now)) if *last == signal => {
                    *now = self.over(values, track, now, source);
                }
                _ => finished.push((signal, track)),
            }
        }
        for (_, track) in &mut finished {
            *track = merged(values, std::mem::take(track), source);
        }
        finished.retain(|(_, track)| !track.is_empty());
        finished
    }

    /// `later` written over `now`.
    fn over(&mut self, values: &mut Values, later: Track, now: &Track, source: Source) -> Track {
        let mut track = now.clone();
        for piece in later {
            let When::If(condition) = piece.when else {
                put(values, &mut track, piece, source);
                continue;
            };
            let always = vec![Piece {
                when: When::Always,
                ..piece
            }];
            // Of the rest of the variable only `now` has any.
            let within: Track = (split(&always, now).into_iter())
                .filter(|(_, then, _)| then.is_some())
                .filter_map(|(bits, _, now)| {
                    let now = now?;
                    let value = cut(values, now, &bits, source);
                    let when = now.when;
                    Some(Piece { bits, value, when })
                })
                .collect();
            for piece in self.join(values, condition, &always, &within, source) {
                put(values, &mut track, piece, source);
            }
        }
        track
    }
}

/// `condition` as the paths where it is 1: none where it is a constant 0.
fn when(values: &Values, condition: ValueId) -> Option<When> {
    match values.known(condition) {
        None => Some(When::If(condition)),
        Some(bits) if bits.bit(0) == astli_sema::Bit::One => Some(When::Always),
        Some(_) => None,
    }
}

/// `bits` of `piece`, which has them.
pub(crate) fn cut(
    values: &mut Values,
    piece: &Piece,
    bits: &Range<u64>,
    source: Source,
) -> ValueId {
    let low = bits.start - piece.bits.start;
    values.extract(piece.value, low, bits.end - bits.start, source)
}

/// Puts `piece` over what `track` has of its bits.
fn put(values: &mut Values, track: &mut Track, piece: Piece, source: Source) {
    let first = track.partition_point(|it| it.bits.end <= piece.bits.start);
    let last = track.partition_point(|it| it.bits.start < piece.bits.end);
    let mut kept = Vec::with_capacity(3);
    if let Some(it) = track[first..last].first()
        && it.bits.start < piece.bits.start
    {
        let bits = it.bits.start..piece.bits.start;
        let value = cut(values, it, &bits, source);
        let when = it.when;
        kept.push(Piece { bits, value, when });
    }
    let end = piece.bits.end;
    kept.push(piece);
    if let Some(it) = track[first..last].last()
        && end < it.bits.end
    {
        let bits = end..it.bits.end;
        let value = cut(values, it, &bits, source);
        let when = it.when;
        kept.push(Piece { bits, value, when });
    }
    track.splice(first..last, kept);
}

/// The bits either of two tracks has, cut where a piece of one of them
/// starts or ends, with the piece each has there.
pub(crate) fn split<'t>(
    one: &'t [Piece],
    two: &'t [Piece],
) -> Vec<(Range<u64>, Option<&'t Piece>, Option<&'t Piece>)> {
    let mut cuts: Vec<u64> = (one.iter().chain(two))
        .flat_map(|piece| [piece.bits.start, piece.bits.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let (mut one, mut two) = (one.iter().peekable(), two.iter().peekable());
    let mut found = Vec::with_capacity(cuts.len());
    for ends in cuts.windows(2) {
        let bits = ends[0]..ends[1];
        let at = |pieces: &mut std::iter::Peekable<std::slice::Iter<'t, Piece>>| {
            while pieces.next_if(|it| it.bits.end <= bits.start).is_some() {}
            pieces.peek().copied().filter(|it| it.bits.start < bits.end)
        };
        let (first, second) = (at(&mut one), at(&mut two));
        if first.is_some() || second.is_some() {
            found.push((bits, first, second));
        }
    }
    found
}

/// Makes the bits that each of `arms` writes on every path, and `after` does
/// not, undefined on those it leaves them alone.
fn fill<'t>(
    values: &mut Values,
    after: &mut Track,
    arms: impl Iterator<Item = &'t Track>,
    source: Source,
) {
    let sure = |track: &Track| -> Track {
        (track.iter().filter(|it| it.when == When::Always))
            .cloned()
            .collect()
    };
    let every = arms.map(sure).reduce(|every, arm| {
        (split(&every, &arm).into_iter())
            .filter_map(|(bits, one, two)| {
                two?;
                Some(Piece {
                    bits,
                    ..one?.clone()
                })
            })
            .collect()
    });
    let held = after.clone();
    for (bits, needed, has) in split(&every.unwrap_or_default(), &held) {
        if needed.is_none() || has.is_some_and(|it| it.when == When::Always) {
            continue;
        }
        let mut value = values.undef(bits.end - bits.start, source);
        if let Some(it) = has
            && let When::If(written) = it.when
        {
            let held = cut(values, it, &bits, source);
            value = values.mux(written, held, value, source);
        }
        let when = When::Always;
        put(values, after, Piece { bits, value, when }, source);
    }
}

/// `track` with its pieces that touch, and are written on the same paths, in
/// one.
fn merged(values: &mut Values, track: Track, source: Source) -> Track {
    (track.chunk_by(|a, b| a.bits.end == b.bits.start && a.when == b.when))
        .map(|group| {
            let parts = group.iter().rev().map(|piece| piece.value).collect();
            Piece {
                bits: group[0].bits.start..group[group.len() - 1].bits.end,
                value: values.concat(parts, source),
                when: group[0].when,
            }
        })
        .collect()
}

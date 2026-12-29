//! What the variables of a process hold as it is run symbolically: for each
//! bit written so far, its value, and whether every path wrote it.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;

use astli_sema::SymbolRef;
use astli_syntax::SyntaxKind::{self, *};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::build::Values;
use crate::{Arm, Binary, SignalId, Source, ValueId};

/// A variable a process may write: a signal of the module, or one that a
/// block of the process, or a function it calls, declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Variable {
    Signal(SignalId),
    Local(SymbolRef),
    /// Whether the [`Region`] at this depth was left: written, always as 1,
    /// on the paths that leave it.
    Left(usize),
}

/// What a statement may leave before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Region {
    /// By a `return`.
    Call,
    /// By a `break`.
    Loop,
    /// By a `continue`.
    Iteration,
}

/// What a `unique`, `unique0` or `priority` says of the conditions of a
/// choice.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Promise {
    /// One of them is 1.
    pub complete: bool,
    /// No two of them are.
    pub unique: bool,
}

impl Promise {
    pub fn of(qualifier: Option<SyntaxKind>) -> Promise {
        Promise {
            complete: matches!(qualifier, Some(UNIQUE_KW | PRIORITY_KW)),
            unique: matches!(qualifier, Some(UNIQUE_KW | UNIQUE0_KW)),
        }
    }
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
    /// What an automatic variable's type gives it.
    Anew(ValueId),
    /// A static variable's initial value, which it keeps as long as nothing
    /// writes it.
    Given(ValueId),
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
    locals: FxHashMap<SymbolRef, Start>,
    pin: Option<Pin>,
    /// Whether the pinned bit was read.
    tested: Cell<bool>,
    /// Signals the process must not read.
    barred: Vec<SignalId>,
    /// Whether the process waits for an edge, so that a signal it has not
    /// written holds what it did before.
    clocked: bool,
    /// Signals of which bits that an index picks were written, and so the
    /// rest as it was. From there on a path that writes nothing is one that
    /// writes what they hold, so that each write is in their data once.
    picked: FxHashSet<SignalId>,
    /// What is run now, outermost first, and how many branches were open
    /// before each.
    regions: Vec<(Region, usize)>,
    /// The branches [`goes_on`](Self::goes_on) entered, innermost last: the
    /// condition of the paths left behind, and the outermost region they
    /// all left, up to whose end they stay apart.
    open: Vec<(ValueId, usize)>,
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
    pub fn new(clocked: bool, pin: Option<Pin>, barred: Vec<SignalId>) -> Held {
        Held {
            clocked,
            pin,
            barred,
            ..Held::default()
        }
    }

    /// Starts with `track` in `signal`, as other processes leave it once they
    /// are done: what is read of it is still what it held before them, and
    /// what is left alone is theirs. Only nonblocking assignments may write it.
    pub fn goes_after(&mut self, signal: SignalId, track: Track) {
        self.tracks
            .insert((Variable::Signal(signal), Seen::Later), track);
        self.picked.insert(signal);
    }

    pub fn declares(&self, local: SymbolRef) -> bool {
        self.locals.contains_key(&local)
    }

    pub fn declare(&mut self, local: SymbolRef, start: Start) {
        self.locals.insert(local, start);
    }

    /// Whether `variable` keeps the value it is given before anything runs.
    pub fn keeps(&self, variable: Variable) -> bool {
        let Variable::Local(local) = variable else {
            return false;
        };
        matches!(self.locals.get(&local), Some(Start::Given(_)))
    }

    /// Ends the block that declares `local`.
    pub fn forget(&mut self, local: SymbolRef) {
        self.locals.remove(&local);
        let key = (Variable::Local(local), Seen::Now);
        self.tracks.remove(&key);
    }

    /// Whether the pinned bit was read.
    pub fn tested(&self) -> bool {
        self.tested.get()
    }

    /// The `bits` of `variable`, of what is `seen` there; `None` where a
    /// path has not written them and what they hold is not known.
    pub fn read(
        &self,
        values: &mut Values,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        let track = self.tracks.get(&(variable, seen));
        let track = track.map_or(&[][..], |track| track);
        self.read_of(values, variable, track, bits, source)
    }

    /// [`read`](Self::read), where `track` is what was written.
    fn read_of(
        &self,
        values: &mut Values,
        variable: Variable,
        track: &[Piece],
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        let mut parts = Vec::new();
        let mut low = bits.start;
        for piece in track {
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

    /// The `bits` of `variable`, some of which are about to be written and
    /// the rest left as they are: `None` where no edge holds that rest.
    pub fn around(
        &mut self,
        values: &mut Values,
        variable: Variable,
        seen: Seen,
        bits: Range<u64>,
        source: Source,
    ) -> Option<ValueId> {
        if let Variable::Signal(signal) = variable {
            let mut low = bits.start;
            for piece in self.tracks.get(&(variable, seen)).into_iter().flatten() {
                if piece.bits.start <= low && piece.when == When::Always {
                    low = low.max(piece.bits.end);
                }
            }
            if low < bits.end {
                if !self.clocked {
                    return None;
                }
                self.picked.insert(signal);
            }
        }
        self.read(values, variable, seen, bits, source)
    }

    pub fn picked(&self) -> impl Iterator<Item = SignalId> {
        self.picked.iter().copied()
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
            Variable::Left(_) => return None,
            Variable::Local(local) => {
                let width = bits.end - bits.start;
                return match *self.locals.get(&local)? {
                    Start::Anew(value) | Start::Given(value) => {
                        Some(values.extract(value, bits.start, width, source))
                    }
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
    /// [`leave_branch`](Self::leave_branch).
    pub fn enter(&mut self) {
        self.saved.push(FxHashMap::default());
    }

    /// Leaves the branch last entered, with what it wrote.
    pub fn leave_branch(&mut self) -> Branch {
        let saved = self.saved.pop().expect("a branch was entered");
        let mut branch = Branch::new();
        for (key, before) in saved {
            let after = match before {
                Some(before) => self.tracks.insert(key, before),
                None => self.tracks.remove(&key),
            };
            // What the branch declares or enters is gone by its end.
            let gone = match key.0 {
                Variable::Signal(_) => false,
                Variable::Local(local) => !self.declares(local),
                Variable::Left(depth) => depth >= self.regions.len(),
            };
            if gone {
                self.tracks.remove(&key);
            } else if let Some(after) = after {
                branch.insert(key, after);
            }
        }
        branch
    }

    /// Enters a region, until [`end`](Self::end).
    pub fn begin(&mut self, region: Region) {
        self.regions.push((region, self.open.len()));
    }

    /// Ends the region last entered, joining the paths that left no more
    /// than it.
    pub fn end(&mut self, values: &mut Values, source: Source) {
        let (_, before) = self.regions.pop().expect("a region was entered");
        let depth = self.regions.len();
        let mut within = self.open[before..].iter();
        if let Some(first) = within.position(|&(_, left)| left >= depth) {
            self.join_left(values, before + first, source);
        }
        self.tracks.remove(&(Variable::Left(depth), Seen::Now));
    }

    /// Leaves the innermost `region`, and what is in it, `when`; `None`
    /// where there is none in the function being run.
    pub fn leave(
        &mut self,
        values: &mut Values,
        region: Region,
        when: When,
        source: Source,
    ) -> Option<()> {
        let innermost = |region| self.regions.iter().rposition(|it| it.0 == region);
        let (called, depth) = (innermost(Region::Call), innermost(region)?);
        if called.is_some_and(|called| depth < called) {
            return None;
        }
        let value = values.filled(true, 1, source);
        for depth in depth..self.regions.len() {
            let key = (Variable::Left(depth), Seen::Now);
            *self.edit(key) = vec![Piece {
                bits: 0..1,
                value,
                when,
            }];
        }
        Some(())
    }

    /// Whether something still runs in the innermost region. Where that
    /// depends, a branch is entered for the paths on which it does.
    pub fn goes_on(&mut self) -> bool {
        let Some(innermost) = self.regions.len().checked_sub(1) else {
            return true;
        };
        let left = |depth| {
            let track = self.tracks.get(&(Variable::Left(depth), Seen::Now));
            Some(track?.first()?.when)
        };
        let when = left(innermost);
        let Some(When::If(condition)) = when else {
            return when.is_none();
        };
        let all = (0..innermost)
            .rev()
            .take_while(|&depth| left(depth) == when);
        self.open.push((condition, innermost - all.count()));
        self.enter();
        // What leaves a region leaves those in it, so none is left.
        for depth in 0..=innermost {
            self.edit((Variable::Left(depth), Seen::Now)).clear();
        }
        true
    }

    /// How many branches are open, for [`join_left`](Self::join_left).
    pub fn open(&self) -> usize {
        self.open.len()
    }

    /// Joins the paths [`goes_on`](Self::goes_on) told apart, but for the
    /// first `kept` times.
    pub fn join_left(&mut self, values: &mut Values, kept: usize, source: Source) {
        for (left, _) in self.open.split_off(kept).into_iter().rev() {
            let rest = self.leave_branch();
            self.choose(
                values,
                &[(left, Branch::new())],
                &rest,
                Promise::default(),
                source,
            );
        }
    }

    /// Goes on from the first of `arms` whose condition is 1, or from `rest`
    /// where none is. Where that cannot be, as `promise` says, bits that
    /// every arm writes are undefined there rather than left alone.
    pub fn choose(
        &mut self,
        values: &mut Values,
        arms: &[(ValueId, Branch)],
        rest: &Branch,
        promise: Promise,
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
            if promise.complete {
                let each = arms.iter().map(|(_, arm)| arm.get(&key).unwrap_or(&base));
                fill(values, &mut after, each, source);
            }
            let arms: Vec<(ValueId, &[Piece])> = (arms.iter())
                .map(|(condition, arm)| (*condition, &arm.get(&key).unwrap_or(&base)[..]))
                .collect();
            let picked = matches!(key.0, Variable::Signal(signal) if self.picked.contains(&signal));
            let joined = picked
                .then(|| self.join_picked(values, key.0, &arms, &after, promise.unique, source));
            after = match joined.flatten() {
                Some(joined) => joined,
                None => self.join(values, &arms, &after, promise.unique, source),
            };
            *self.edit(key) = after;
        }
    }

    /// [`join`](Self::join) for a signal an index picked bits of: a bit that
    /// some path wrote is written on all, with what it held where one did
    /// not, and bits that touch stay one value.
    fn join_picked(
        &self,
        values: &mut Values,
        variable: Variable,
        arms: &[(ValueId, &[Piece])],
        other: &[Piece],
        unique: bool,
        source: Source,
    ) -> Option<Track> {
        let mut runs: Vec<Range<u64>> = Vec::new();
        for (bits, _) in split(&tracks(arms, other)) {
            match runs.last_mut() {
                Some(run) if run.end == bits.start => run.end = bits.end,
                _ => runs.push(bits),
            }
        }
        let mut joined = Track::with_capacity(runs.len());
        for bits in runs {
            let mut read = |track| self.read_of(values, variable, track, bits.clone(), source);
            let chosen = (arms.iter())
                .map(|&(select, track)| {
                    let then = read(track)?;
                    Some(Arm { select, then })
                })
                .collect::<Option<Vec<_>>>()?;
            let other = read(other)?;
            joined.push(Piece {
                bits,
                value: values.choose(chosen, other, unique, source),
                when: When::Always,
            });
        }
        Some(joined)
    }

    /// The first of `arms` whose condition is 1, or `other` where none is.
    fn join(
        &mut self,
        values: &mut Values,
        arms: &[(ValueId, &[Piece])],
        other: &[Piece],
        unique: bool,
        source: Source,
    ) -> Track {
        let mut joined = Track::new();
        for (bits, pieces) in split(&tracks(arms, other)) {
            let (last, pieces) = pieces.split_last().expect("what no arm gives");
            let mut given = Vec::with_capacity(arms.len());
            for (&(select, _), piece) in arms.iter().zip(pieces) {
                if let Some(piece) = piece {
                    let then = cut(values, piece, &bits, source);
                    given.push(Arm { select, then });
                }
            }
            // What the paths that do not write the bits have there is free.
            let rest = match last {
                Some(last) => cut(values, last, &bits, source),
                None => given.pop().expect("a piece of one of them").then,
            };
            let value = values.choose(given, rest, unique, source);
            let mut when = last.map(|piece| piece.when);
            for (&(select, _), piece) in arms.iter().zip(pieces).rev() {
                when = self.met(values, select, piece.map(|it| it.when), when, source);
            }
            // No condition is a constant 0, but what they make may be.
            if let Some(when) = when {
                joined.push(Piece { bits, value, when });
            }
        }
        joined
    }

    pub fn inverse(&mut self, values: &mut Values, of: ValueId, source: Source) -> ValueId {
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
        // Where a path is chosen by its own condition, it is that path.
        let itself = Some(If(condition));
        let then = if then == itself { Some(Always) } else { then };
        let other = if other == itself { None } else { other };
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
    /// written on the same paths in one piece where they touch. `None` where
    /// blocking and nonblocking assignments both write a signal whose rest
    /// one of them wrote as it was.
    pub fn finish(mut self, values: &mut Values, source: Source) -> Option<Vec<(SignalId, Track)>> {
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
                    if self.picked.contains(&signal) {
                        return None;
                    }
                    *now = self.over(values, track, now, source);
                }
                _ => finished.push((signal, track)),
            }
        }
        for (_, track) in &mut finished {
            *track = merged(values, std::mem::take(track), source);
        }
        finished.retain(|(_, track)| !track.is_empty());
        Some(finished)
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
            let within: Track = (split(&[&always, now]).into_iter())
                .filter_map(|(bits, pieces)| {
                    let (_, now) = (pieces[0]?, pieces[1]?);
                    let value = cut(values, now, &bits, source);
                    let when = now.when;
                    Some(Piece { bits, value, when })
                })
                .collect();
            for piece in self.join(values, &[(condition, &always)], &within, false, source) {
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

/// What each of `arms` wrote, and then `other`.
fn tracks<'t>(arms: &[(ValueId, &'t [Piece])], other: &'t [Piece]) -> Vec<&'t [Piece]> {
    (arms.iter().map(|&(_, track)| track))
        .chain([other])
        .collect()
}

/// The bits any of `tracks` has, cut where a piece of one of them starts or
/// ends, with the piece each has there.
pub(crate) fn split<'t>(tracks: &[&'t [Piece]]) -> Vec<(Range<u64>, Vec<Option<&'t Piece>>)> {
    let mut cuts: Vec<u64> = (tracks.iter().copied().flatten())
        .flat_map(|piece| [piece.bits.start, piece.bits.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut tracks: Vec<_> = (tracks.iter())
        .map(|track| track.iter().peekable())
        .collect();
    let mut found = Vec::with_capacity(cuts.len());
    for ends in cuts.windows(2) {
        let bits = ends[0]..ends[1];
        let pieces: Vec<_> = (tracks.iter_mut())
            .map(|track| {
                while track.next_if(|it| it.bits.end <= bits.start).is_some() {}
                track.peek().copied().filter(|it| it.bits.start < bits.end)
            })
            .collect();
        if pieces.iter().any(Option::is_some) {
            found.push((bits, pieces));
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
        (split(&[&every, &arm]).into_iter())
            .filter_map(|(bits, pieces)| {
                let (one, _) = (pieces[0]?, pieces[1]?);
                Some(Piece {
                    bits,
                    ..one.clone()
                })
            })
            .collect()
    });
    let held = after.clone();
    for (bits, pieces) in split(&[&every.unwrap_or_default(), &held]) {
        let (needed, has) = (pieces[0], pieces[1]);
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

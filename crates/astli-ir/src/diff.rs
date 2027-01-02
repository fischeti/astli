//! What differs between the hardware of two versions of a design.
//!
//! Two modules are compared signal by signal. One that both have by the same
//! name is compared itself, and stands for itself where it is read, so that
//! a change is told where it is made and not at all that it feeds. One that
//! only one version has is looked through, to what drives it, so that how
//! logic is cut into signals is no difference. What is left are two values
//! over the same signals: the same operations, or, where they are not,
//! compared with random inputs.

mod inline;
mod joint;
mod side;

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{
    Bits, Direction, Edge, Instance, Link, Module, ModuleId, Modules, Of, Part, SignalId, Source,
    ValueId,
};
use inline::moved;
use joint::{Joint, Same};
use side::{Driven, Side};

/// One version of a design.
pub struct Version<'a> {
    /// By their ids.
    modules: Vec<Module>,
    /// The name of each's definition.
    names: Vec<String>,
    text: &'a (dyn Fn(&Source) -> String + Sync),
}

impl<'a> Version<'a> {
    /// All of `modules`, and the `text` that something was lowered from, by
    /// which what the graph leaves opaque is compared.
    pub fn new(modules: &Modules, text: &'a (dyn Fn(&Source) -> String + Sync)) -> Version<'a> {
        // `\gen[0].valid ` is how a tool writes `gen[0].valid` once it made one
        // scope of several.
        let plain = |name: &mut Box<str>| {
            if name.contains('\\') {
                *name = name.replace(['\\', ' '], "").into();
            }
        };
        let design = modules.elaboration.design();
        Version {
            modules: modules.each(|mut module| {
                module.signals.iter_mut().for_each(|it| plain(&mut it.name));
                (module.instances.iter_mut()).for_each(|it| plain(&mut it.name));
                module
            }),
            names: (modules.ids())
                .map(|id| design.symbol(modules.definition(id)).name.text.to_string())
                .collect(),
            text,
        }
    }
}

/// Two modules that stand in the same place, and what differs in them, but
/// not in what they instantiate.
#[derive(Debug)]
pub struct Compared {
    pub old: ModuleId,
    pub new: ModuleId,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: Kind,
    /// What it is of: `register`.
    pub what: &'static str,
    /// Its name, the new one if it has two.
    pub name: String,
    pub notes: Vec<String>,
    pub old: Option<Source>,
    pub new: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Added,
    Removed,
    Changed,
    /// The logic is another, but no input was found for which it gives
    /// another result.
    Rewritten,
}

/// Compares `old` and `new` below each pair of `tops`. Modules are paired by
/// the instances that they are of, and each pair is compared once.
pub fn diff(old: &Version, new: &Version, tops: Vec<(ModuleId, ModuleId)>) -> Vec<Compared> {
    let mut seen: FxHashSet<_> = tops.iter().copied().collect();
    let mut level = tops;
    let mut compared = Vec::new();
    while !level.is_empty() {
        let found: Vec<_> = (level.par_iter())
            .map(|&(a, b)| Pair::new((old, a), (new, b)).compare())
            .collect();
        let mut next = Vec::new();
        for ((old, new), (changes, below)) in level.into_iter().zip(found) {
            next.extend(below.into_iter().filter(|&it| seen.insert(it)));
            compared.push(Compared { old, new, changes });
        }
        level = next;
    }
    compared
}

/// `name` after its last block or instance.
fn last(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |it| it.1)
}

/// The bits `part` is, of a signal `width` bits wide.
fn bits_of(part: &Part, width: u64) -> Option<Range<u64>> {
    match &part.bits {
        Bits::All => Some(0..width),
        Bits::Range(range) => Some(range.start..range.end.min(width)),
        Bits::Some => None,
    }
}

/// What `instance` is of.
fn definition(version: &Version, instance: &Instance) -> String {
    match &instance.of {
        Of::Module(id) => version.names[id.index()].clone(),
        Of::Unknown(name) => name.to_string(),
    }
}

/// The one of `old` and the one of `new` under each key that has one of each.
fn alone<T: Copy>(
    old: HashMap<String, Vec<T>>,
    new: &HashMap<String, Vec<T>>,
) -> impl Iterator<Item = (T, T)> {
    old.into_iter()
        .filter_map(|(key, old)| match (&old[..], &new.get(&key)?[..]) {
            (&[a], &[b]) => Some((a, b)),
            _ => None,
        })
}

struct Pair<'v> {
    joint: Joint,
    old: Side<'v>,
    new: Side<'v>,
    /// The signals both have.
    shared: Vec<(SignalId, SignalId)>,
    changes: Vec<Change>,
}

impl<'v> Pair<'v> {
    fn new(
        (old, a): (&'v Version<'v>, ModuleId),
        (new, b): (&'v Version<'v>, ModuleId),
    ) -> Pair<'v> {
        let mut a = Cow::Borrowed(&old.modules[a.index()]);
        let mut b = Cow::Borrowed(&new.modules[b.index()]);
        // Each puts an instance's hardware in place of it, which may hold others.
        loop {
            if let Some(whole) = moved((new, &b), &a) {
                b = Cow::Owned(whole);
            } else if let Some(whole) = moved((old, &a), &b) {
                a = Cow::Owned(whole);
            } else {
                break;
            }
        }
        Pair {
            joint: Joint::default(),
            old: Side::new(old, a, "old"),
            new: Side::new(new, b, "new"),
            shared: Vec::new(),
            changes: Vec::new(),
        }
    }

    /// What differs, and the modules of the instances both have.
    fn compare(mut self) -> (Vec<Change>, Vec<(ModuleId, ModuleId)>) {
        self.ports();
        let instances = self.pair_instances();
        self.share();
        self.signals();
        let below = self.instances(&instances);
        self.changes
            .sort_by_key(|it| !matches!(it.what, "input" | "output" | "inout" | "ref"));
        (self.changes, below)
    }

    fn tell(
        &mut self,
        kind: Kind,
        what: &'static str,
        name: String,
        notes: Vec<String>,
        (old, new): (Option<Source>, Option<Source>),
    ) {
        self.changes.push(Change {
            kind,
            what,
            name,
            notes,
            old,
            new,
        });
    }

    fn ports(&mut self) {
        let port = |side: &Side, name: &str| {
            let signal = *side.of_name.get(name)?;
            let port = side.module.ports.get(signal.index())?;
            Some((port.direction, side.module[signal].width()))
        };
        let names = |side: &Side| -> Vec<Box<str>> {
            let ports = side.module.ports.iter();
            ports
                .map(|it| side.module[it.signal].name.clone())
                .collect()
        };
        let mut all = names(&self.new);
        all.extend((names(&self.old).into_iter()).filter(|it| port(&self.new, it).is_none()));
        for name in all {
            let (kind, direction, notes) = match (port(&self.old, &name), port(&self.new, &name)) {
                (Some((was, width)), Some((now, wide))) => {
                    let mut notes = Vec::new();
                    if was != now {
                        notes.push(format!("was an {}", was.name()));
                    }
                    if width != wide {
                        let bits = |it: Option<u64>| it.map_or("?".into(), |it| it.to_string());
                        notes.push(format!("{} bits wide, was {}", bits(wide), bits(width)));
                    }
                    if notes.is_empty() {
                        continue;
                    }
                    (Kind::Changed, now, notes)
                }
                (Some((was, _)), None) => (Kind::Removed, was, Vec::new()),
                (None, Some((now, _))) => (Kind::Added, now, Vec::new()),
                (None, None) => unreachable!("one of them has it"),
            };
            self.tell(kind, direction.name(), name.into(), notes, (None, None));
        }
    }

    /// The instances both have, by their places: of one name, or else the only
    /// one of its definition that has none.
    fn pair_instances(&mut self) -> Vec<(usize, usize)> {
        let of_name: FxHashMap<&str, usize> = (self.new.module.instances.iter().enumerate())
            .map(|(at, it)| (&*it.name, at))
            .collect();
        let mut pairs: Vec<(usize, usize)> = (self.old.module.instances.iter().enumerate())
            .filter_map(|(at, it)| Some((at, *of_name.get(&*it.name)?)))
            .collect();
        let (a, b): (FxHashSet<_>, FxHashSet<_>) = pairs.iter().copied().unzip();
        let left = |side: &Side, paired: &FxHashSet<usize>| {
            let mut left: HashMap<String, Vec<usize>> = HashMap::new();
            for (at, it) in side.module.instances.iter().enumerate() {
                if !paired.contains(&at) {
                    let of = definition(side.version, it);
                    left.entry(of).or_default().push(at);
                }
            }
            left
        };
        pairs.extend(alone(left(&self.old, &a), &left(&self.new, &b)));
        pairs.sort_unstable();
        for &(a, b) in &pairs {
            let name = self.new.module.instances[b].name.to_string();
            self.old.instances[a] = Some(name.clone());
            self.new.instances[b] = Some(name);
        }
        pairs
    }

    /// Finds the signals both have: those of one name, and the registers that
    /// have another.
    fn share(&mut self) {
        for (at, signal) in self.old.module.signals.iter().enumerate() {
            let a = SignalId::new(at);
            if let Some(&b) = self.new.of_name.get(&signal.name)
                && (self.old.live[at] && self.new.live[b.index()]
                    || self.old.is_port(a) && self.new.is_port(b))
            {
                self.shared.push((a, b));
            }
        }
        for &(a, b) in &self.shared {
            let name = &self.new.module[b].name;
            self.old.shared[a.index()] = Some((name.clone(), 0));
            self.new.shared[b.index()] = Some((name.clone(), 0));
        }
        // `assign valid_o = valid_q;` where the other has a register `valid_o`.
        for &(a, b) in &self.shared {
            let (old, new) = (self.old.behind(a), self.new.behind(b));
            let name = self.new.module[b].name.clone();
            for (side, here, there) in [(&mut self.old, &old, &new), (&mut self.new, &new, &old)] {
                for (register, bits) in here {
                    let both = |it: &(SignalId, Range<u64>)| {
                        it.1.start < bits.end && bits.start < it.1.end
                    };
                    if there.iter().any(both) {
                        side.shared[register.index()].get_or_insert((name.clone(), bits.start));
                    }
                }
            }
        }
        // By the name alone, as one that is in another block or instance now.
        self.rename(|_, _, side, signal| last(&side.module[signal].name).to_string());
        // By what they do, each other such register being any.
        self.rename(|joint, unshared, side, signal| {
            for &it in unshared {
                let any = format!("any {}", side.width(it));
                side.shared[it.index()] = Some((any.into(), 0));
            }
            let it = side.driven(joint, signal, 0..side.width(signal));
            format!("{} {:?} {:?} {:?}", it.what, it.value, it.clock, it.reset)
        });
    }

    /// Pairs the registers and latches that only one version has where `key`
    /// gives one of each the same, and no other.
    fn rename(&mut self, key: impl Fn(&mut Joint, &[SignalId], &mut Side<'v>, SignalId) -> String) {
        let joint = &mut self.joint;
        let mut left = |side: &mut Side<'v>| {
            let unshared = side.only();
            let mut of_key: HashMap<String, Vec<SignalId>> = HashMap::new();
            for &signal in &unshared {
                let key = format!(
                    "{} {}",
                    side.width(signal),
                    key(joint, &unshared, side, signal)
                );
                of_key.entry(key).or_default().push(signal);
            }
            for it in unshared {
                side.shared[it.index()] = None;
            }
            side.made.fill(None);
            of_key
        };
        let (old, new) = (left(&mut self.old), left(&mut self.new));
        for (a, b) in alone(old, &new) {
            let name = &self.new.module[b].name;
            self.old.shared[a.index()] = Some((name.clone(), 0));
            self.new.shared[b.index()] = Some((name.clone(), 0));
            self.shared.push((a, b));
        }
    }

    fn signals(&mut self) {
        // What gives an input its value is not here.
        let input = |side: &Side, it: SignalId| {
            (side.module.ports.get(it.index())).is_some_and(|it| it.direction == Direction::Input)
        };
        let mut shared = std::mem::take(&mut self.shared);
        shared.retain(|&(a, b)| !input(&self.old, a) && !input(&self.new, b));
        shared.sort_unstable_by_key(|it| it.1.index());
        for (a, b) in shared {
            self.signal(a, b);
        }
        for kind in [Kind::Removed, Kind::Added] {
            let side = self.one(kind);
            let only: Vec<_> = (side.only().into_iter())
                .map(|signal| {
                    let (what, source) = side.register(signal).expect("it is one");
                    let notes = match side.width(signal) {
                        0 | 1 => Vec::new(),
                        width => vec![format!("{width} bits")],
                    };
                    (what, side.module[signal].name.to_string(), notes, source)
                })
                .collect();
            for (what, name, notes, source) in only {
                self.tell(kind, what, name, notes, places(kind, source));
            }
        }
    }

    /// The version that has what the other has not.
    fn one(&self, kind: Kind) -> &Side<'v> {
        match kind {
            Kind::Removed => &self.old,
            _ => &self.new,
        }
    }

    /// Whether `compare` finds the same with the signals both have as they are,
    /// or else with them looked through: one version may read a signal where
    /// the other has what drives it.
    fn told(&mut self, compare: impl Fn(&mut Self) -> (Vec<String>, bool)) -> (Vec<String>, bool) {
        let told = compare(self);
        if told.0.is_empty() {
            return told;
        }
        self.old.look_through(true);
        self.new.look_through(true);
        let through = compare(self);
        self.old.look_through(false);
        self.new.look_through(false);
        match through.0.len() < told.0.len() {
            true => through,
            false => told,
        }
    }

    /// Compares what drives one signal.
    fn signal(&mut self, a: SignalId, b: SignalId) {
        let (was_wide, wide) = (self.old.width(a), self.new.width(b));
        let bits = 0..was_wide.min(wide);
        if bits.is_empty() {
            return;
        }
        let mut cuts = BTreeSet::from([0, bits.end]);
        self.old.cuts(a, &bits, &mut cuts);
        self.new.cuts(b, &bits, &mut cuts);
        let cuts: Vec<u64> = cuts.into_iter().collect();
        let mut notes: Vec<String> = Vec::new();
        if was_wide != wide && !self.new.is_port(b) {
            notes.push(format!("{wide} bits wide, was {was_wide}"));
        }
        let mut rewritten = false;
        let mut at = None;
        let mut what = "logic";
        for cut in cuts.windows(2) {
            let bits = cut[0]..cut[1];
            let (told, maybe) = self.told(|pair| {
                let old = pair.old.driven(&mut pair.joint, a, bits.clone());
                let new = pair.new.driven(&mut pair.joint, b, bits.clone());
                differences(&mut pair.joint, &old, &new)
            });
            let old = self.old.driven(&mut self.joint, a, bits.clone());
            let new = self.new.driven(&mut self.joint, b, bits);
            if !new.what.is_empty() {
                what = new.what;
            }
            if !told.is_empty() || maybe || at.is_none() {
                at = Some((old.source, new.source));
            }
            rewritten |= maybe;
            for note in told {
                if !notes.contains(&note) {
                    notes.push(note);
                }
            }
        }
        let kind = match (notes.is_empty(), rewritten) {
            (true, false) => return,
            (true, true) => Kind::Rewritten,
            (false, _) => Kind::Changed,
        };
        let (was_called, name) = (&self.old.module[a].name, &self.new.module[b].name);
        if was_called != name {
            notes.insert(0, format!("was `{was_called}`"));
        }
        let what = match self.new.module.ports.get(b.index()) {
            Some(port) => port.direction.name(),
            None => what,
        };
        self.tell(
            kind,
            what,
            name.to_string(),
            notes,
            at.expect("it has a bit"),
        );
    }

    /// Compares what the instances both have are given, and tells of the others.
    fn instances(&mut self, pairs: &[(usize, usize)]) -> Vec<(ModuleId, ModuleId)> {
        let mut below = Vec::new();
        for &(a, b) in pairs {
            let was = self.old.module.instances[a].clone();
            let now = self.new.module.instances[b].clone();
            let of = [
                definition(self.old.version, &was),
                definition(self.new.version, &now),
            ];
            let mut notes = Vec::new();
            // Two modules are compared whatever they are called.
            let known = |it: &Instance| matches!(it.of, Of::Module(_));
            if of[0] != of[1] && !(known(&was) && known(&now)) {
                notes.push(format!("of `{}`, was of `{}`", of[1], of[0]));
            }
            if was.count() != now.count() {
                let count = |it: &Instance| it.count().map_or("?".into(), |it| it.to_string());
                notes.push(format!("{} of them, were {}", count(&now), count(&was)));
            }
            let at = (Some(was.source), Some(now.source));
            if !notes.is_empty() {
                self.tell(Kind::Changed, "instance", now.name.to_string(), notes, at);
            }
            if was.count() == now.count() {
                self.connections(&was, &now);
            }
            if let (&Of::Module(a), &Of::Module(b)) = (&was.of, &now.of) {
                below.push((a, b));
            }
        }
        for kind in [Kind::Removed, Kind::Added] {
            let side = self.one(kind);
            let only: Vec<_> = (side.instances.iter().zip(&side.module.instances))
                .filter(|(shared, _)| shared.is_none())
                .map(|(_, it)| (it.name.to_string(), definition(side.version, it), it.source))
                .collect();
            for (name, of, source) in only {
                let notes = vec![format!("of `{of}`")];
                self.tell(kind, "instance", name, notes, places(kind, source));
            }
        }
        below
    }

    /// Compares what two instances are given. What they give is compared where
    /// it is read.
    fn connections(&mut self, was: &Instance, now: &Instance) {
        let at = (Some(was.source), Some(now.source));
        for new in &now.connections {
            let name = format!("{}.{}", now.name, new.port);
            let old = was.connections.iter().find(|it| it.port == new.port);
            let (told, maybe) = match (old.map(|it| &it.link), &new.link) {
                (Some(&Link::In(a)), &Link::In(b)) => self.told(|pair| {
                    let a = pair.old.value(&mut pair.joint, a);
                    let b = pair.new.value(&mut pair.joint, b);
                    match pair.joint.same(a, b) {
                        Same::No => (vec![values(&pair.joint, a, b)], false),
                        same => (Vec::new(), same == Same::Maybe),
                    }
                }),
                (None, &Link::In(_) | Link::Opaque(_)) => {
                    let notes = match new.link {
                        Link::In(given) => {
                            let given = self.new.value(&mut self.joint, given);
                            vec![self.joint.show(given)]
                        }
                        _ => Vec::new(),
                    };
                    let at = places(Kind::Added, now.source);
                    self.tell(Kind::Added, "connection", name, notes, at);
                    continue;
                }
                (Some(Link::Opaque(a)), Link::Opaque(b)) => {
                    let (a, b) = (&a.source, &b.source);
                    let same = (self.old.version.text)(a) == (self.new.version.text)(b);
                    (Vec::new(), !same)
                }
                (Some(Link::Opaque(_)), _) | (_, Link::Opaque(_)) => (Vec::new(), true),
                _ => continue,
            };
            let kind = match (told.is_empty(), maybe) {
                (true, false) => continue,
                (true, true) => Kind::Rewritten,
                (false, _) => Kind::Changed,
            };
            self.tell(kind, "connection", name, told, at);
        }
        for old in &was.connections {
            if !matches!(old.link, Link::Out(_))
                && now.connections.iter().all(|it| it.port != old.port)
            {
                let name = format!("{}.{}", now.name, old.port);
                let at = places(Kind::Removed, was.source);
                self.tell(Kind::Removed, "connection", name, Vec::new(), at);
            }
        }
    }
}

/// Where something is that only one version has.
fn places(kind: Kind, source: Source) -> (Option<Source>, Option<Source>) {
    match kind {
        Kind::Removed => (Some(source), None),
        _ => (None, Some(source)),
    }
}

/// What to say of two values that differ.
fn values(joint: &Joint, was: ValueId, now: ValueId) -> String {
    match (joint.show(was), joint.show(now)) {
        (was, now) if was == now => "another value".to_string(),
        (was, now) => format!("{now}, was {was}"),
    }
}

/// How what drives some bits differs, and whether it may for all that is known.
fn differences(joint: &mut Joint, old: &Driven, new: &Driven) -> (Vec<String>, bool) {
    let mut notes = Vec::new();
    let mut maybe = false;
    if old.what != new.what {
        let article = |what| match what {
            "register" | "latch" => format!("a {what}"),
            "" => "driven by nothing".to_string(),
            _ => String::from(what),
        };
        notes.push(format!(
            "now {}, was {}",
            article(new.what),
            article(old.what)
        ));
        return (notes, false);
    }
    let edge =
        |joint: &Joint, (edge, of): (Edge, ValueId)| format!("{} {}", edge.name(), joint.show(of));
    if let (Some(was), Some(now)) = (old.clock, new.clock) {
        match joint.same(was.1, now.1) {
            Same::Yes if was.0 == now.0 => {}
            Same::Maybe if was.0 == now.0 => maybe = true,
            _ => notes.push(format!(
                "clocked by {}, was {}",
                edge(joint, now),
                edge(joint, was)
            )),
        }
    }
    let reset = |joint: &Joint, (at, signal, to): (Edge, ValueId, ValueId)| {
        format!("{} to {}", edge(joint, (at, signal)), joint.show(to))
    };
    match (old.reset, new.reset) {
        (None, None) => {}
        (None, Some(now)) => notes.push(format!(
            "now has an asynchronous reset: {}",
            reset(joint, now)
        )),
        (Some(was), None) => notes.push(format!(
            "no longer has an asynchronous reset, was {}",
            reset(joint, was)
        )),
        (Some(was), Some(now)) => {
            let same = [joint.same(was.1, now.1), joint.same(was.2, now.2)];
            if was.0 != now.0 || same.iter().any(|it| matches!(it, Same::No)) {
                let (now, was) = (reset(joint, now), reset(joint, was));
                notes.push(format!("reset by {now}, was {was}"));
            } else {
                maybe |= same.iter().any(|it| matches!(it, Same::Maybe));
            }
        }
    }
    if let (Some(was), Some(now)) = (old.value, new.value) {
        match joint.same(was, now) {
            Same::Yes => {}
            Same::Maybe => maybe = true,
            Same::No => notes.push(values(joint, was, now)),
        }
    }
    (notes, maybe)
}

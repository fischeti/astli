//! Variables two things drive where the standard allows one: an
//! `always_comb`, `always_ff` or `always_latch` block, a continuous
//! assignment, a gate or an instance's output, and anything else that writes
//! the same bits. A `uwire` is a net, but may have one driver only as well.
//!
//! What drives a signal are the nodes and the instances of its module, but
//! for an interface's: a port of an interface is a port for each of its
//! signals, of which only the module behind it says which it drives. So such
//! a signal is compared where the interface is instantiated, with what every
//! module it is given to drives, and those it is passed on to.

use std::collections::BTreeMap;
use std::ops::Range;

use astli_sema::{Driver, FileId, MULTIPLE_DRIVERS, SymbolKind, SymbolRef};
use astli_syntax::SyntaxKind::*;
use astli_text::{Diagnostic, Span};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::lower::Modules;
use crate::{Bits, Direction, Module, ModuleId, Of, Part, SignalId, Source, What};

/// How many drivers of one signal are compared, past which no more modules
/// are followed: a tree of modules that each hand an interface to two more
/// has one at each leaf.
const COMPARED: usize = 1 << 16;

/// What something drives of one signal.
struct Writer {
    frame: usize,
    file: FileId,
    driver: Driver,
    what: What,
    /// Where it stands.
    at: Span,
    /// The bits, apart; all of them as every bit there could be.
    bits: Vec<Range<u64>>,
    /// Whether it also drives bits that are not known.
    some: bool,
}

/// The drivers of one variable of a module.
struct Driven {
    writers: Vec<Writer>,
    /// Each instance, by name, that is given the interface the variable is
    /// of, with the signal it is there.
    given: Vec<(Box<str>, ModuleId, SignalId)>,
}

/// The variables of a module that may clash, or whose drivers a module
/// around it asks for.
pub(crate) struct Drives {
    id: ModuleId,
    of: BTreeMap<SignalId, (Box<str>, SymbolRef, Driven)>,
}

impl Drives {
    pub fn of(modules: &Modules, module: &Module) -> Drives {
        let design = modules.elaboration.design();
        let mut found: BTreeMap<SignalId, Driven> = BTreeMap::new();
        // Each writer's place in its signal's: one process has a node for
        // each part, and a loop builds as many assignments as it turns.
        let mut places: FxHashMap<(SignalId, usize, FileId, Driver), usize> = FxHashMap::default();
        let mut write = |part: &Part, source: Source, driver: Driver, what: What| {
            if !part.certain || module[part.signal].resolves(design) {
                return;
            }
            let Source { frame, file, span } = source;
            let writers = &mut of(&mut found, part.signal).writers;
            let place = *(places.entry((part.signal, frame, file, driver))).or_insert_with(|| {
                writers.push(Writer {
                    frame,
                    file,
                    driver,
                    what,
                    at: span,
                    bits: Vec::new(),
                    some: false,
                });
                writers.len() - 1
            });
            match &part.bits {
                Bits::All => writers[place].bits.push(0..u64::MAX),
                Bits::Range(range) => writers[place].bits.push(range.clone()),
                Bits::Some => writers[place].some = true,
            }
        };
        for node in &module.nodes {
            // What a variable starts as is not what drives it, and nothing
            // says what a region or an undecided block does.
            if matches!(node.what, What::Initial) || node.driver == Driver::Other {
                continue;
            }
            for part in &node.uses.writes {
                write(part, node.source, node.driver, node.what);
            }
        }
        let mut handed = Vec::new();
        for instance in &module.instances {
            let Of::Module(inner) = instance.of else {
                continue;
            };
            let mut ports = modules.port_names(inner).enumerate();
            for connection in &instance.connections {
                // In the order of the ports.
                let port = ports.find(|(_, name)| *name == &*connection.port);
                let Some((port, _)) = port else { break };
                if modules.of_interface(inner, port) {
                    if let [part] = &connection.uses.writes[..]
                        && part.certain
                        && part.bits == Bits::All
                        && !module[part.signal].resolves(design)
                    {
                        let given = (instance.name.clone(), inner, SignalId::new(port));
                        handed.push((part.signal, given));
                    }
                } else if connection.direction == Some(Direction::Output) {
                    let driver = Driver::Instance(instance.symbol.symbol);
                    for part in &connection.uses.writes {
                        write(part, instance.source, driver, What::Connection);
                    }
                }
            }
        }
        for (signal, given) in handed {
            of(&mut found, signal).given.push(given);
        }
        for driven in found.values_mut() {
            for writer in &mut driven.writers {
                join(&mut writer.bits);
            }
            // As written, so that an error is at the later of two.
            (driven.writers).sort_by_key(|it| (it.frame, it.at.src_id, it.at.start));
        }
        // One thing drives most of them, and nothing else asks.
        found.retain(|signal, driven| {
            modules.of_interface(module.id, signal.index())
                || !driven.given.is_empty()
                || driven.writers.len() > 1
                    && clash(&driven.writers.iter().collect::<Vec<_>>()).is_some()
        });
        let named = |(signal, driven): (SignalId, Driven)| {
            let of = &module[signal];
            (signal, (of.name.clone(), of.declared, driven))
        };
        Drives {
            id: module.id,
            of: found.into_iter().map(named).collect(),
        }
    }
}

fn of(found: &mut BTreeMap<SignalId, Driven>, signal: SignalId) -> &mut Driven {
    found.entry(signal).or_insert_with(|| Driven {
        writers: Vec::new(),
        given: Vec::new(),
    })
}

/// Sorts `ranges`, and joins those that share a bit.
fn join(ranges: &mut Vec<Range<u64>>) {
    ranges.sort_unstable_by_key(|it| (it.start, it.end));
    ranges.dedup_by(|next, last| {
        let joined = next.start < last.end;
        if joined {
            last.end = last.end.max(next.end);
        }
        joined
    });
}

impl Writer {
    /// Whether it must be a variable's only driver.
    fn sole(&self) -> bool {
        match self.what {
            What::Process(kind) => matches!(kind, ALWAYS_COMB_KW | ALWAYS_FF_KW | ALWAYS_LATCH_KW),
            _ => true,
        }
    }
}

/// Two of `writers` that drive a bit both, one of them a sole driver, and
/// the bits where they do; the lower of them first, and only one pair where
/// there are more. Bits that are not known clash with what drives all.
fn clash(writers: &[&Writer]) -> Option<(usize, usize, Range<u64>)> {
    let mut parts: Vec<(u64, u64, usize)> = (writers.iter().enumerate())
        .flat_map(|(place, it)| (it.bits.iter()).map(move |bits| (bits.start, bits.end, place)))
        .collect();
    parts.sort_unstable();
    // Of the parts begun so far, the one that ends last, and the one of a
    // sole driver that does. A driver's own are apart, so none is met by
    // another of it.
    let (mut last, mut last_sole) = (None::<(u64, usize)>, None::<(u64, usize)>);
    for (start, end, place) in parts {
        let sole = writers[place].sole();
        if let Some((until, other)) = if sole { last } else { last_sole }
            && until > start
        {
            return Some((place.min(other), place.max(other), start..until.min(end)));
        }
        for (last, counts) in [(&mut last, true), (&mut last_sole, sole)] {
            if counts && last.is_none_or(|(until, _)| until < end) {
                *last = Some((end, place));
            }
        }
    }
    let whole = |it: &Writer| it.bits.first() == Some(&(0..u64::MAX));
    let all = writers.iter().position(|it| whole(it))?;
    let some = (writers.iter().enumerate())
        .position(|(place, it)| place != all && it.some && (it.sole() || writers[all].sole()))?;
    Some((all.min(some), all.max(some), 0..u64::MAX))
}

/// A driver of a variable, in one instance of the module it stands in.
struct Placed<'d> {
    writer: &'d Writer,
    id: ModuleId,
    signal: SignalId,
    /// The path of the instance.
    path: String,
}

/// The drivers of `signal`, a variable of the module `id` built at `path`,
/// and of every module below that the interface it is of is given to.
fn gather<'d>(
    drives: &[&'d Drives],
    (id, signal): (ModuleId, SignalId),
    path: String,
    above: &mut Vec<(ModuleId, SignalId)>,
    into: &mut Vec<Placed<'d>>,
) {
    // A module that holds itself with equal parameters never ends.
    if above.contains(&(id, signal)) || into.len() >= COMPARED {
        return;
    }
    let Some((_, _, driven)) = drives[id.index()].of.get(&signal) else {
        return;
    };
    into.extend(driven.writers.iter().map(|writer| Placed {
        writer,
        id,
        signal,
        path: path.clone(),
    }));
    above.push((id, signal));
    for (name, inner, port) in &driven.given {
        gather(
            drives,
            (*inner, *port),
            format!("{path}.{name}"),
            above,
            into,
        );
    }
    above.pop();
}

/// The clashes in what is built, each an error, with its file. `drives` holds
/// each module's, in their order.
pub(crate) fn clashes(modules: &Modules, drives: &[&Drives]) -> Vec<(FileId, Diagnostic)> {
    let mut found = Vec::new();
    // A module built with other parameters may clash the same way, and so may
    // two instances of an interface.
    let mut told = FxHashSet::default();
    for module in drives {
        for (&signal, (name, declared, _)) in &module.of {
            // One of an interface's is compared where that is instantiated.
            if modules.of_interface(module.id, signal.index()) {
                continue;
            }
            let path = modules.path(module.id).to_string();
            let mut placed = Vec::new();
            gather(
                drives,
                (module.id, signal),
                path,
                &mut Vec::new(),
                &mut placed,
            );
            let writers: Vec<&Writer> = placed.iter().map(|it| it.writer).collect();
            let Some((first, second, bits)) = clash(&writers) else {
                continue;
            };
            let (first, second) = (&placed[first], &placed[second]);
            let first = first.located(modules, &bits);
            let second = second.located(modules, &bits);
            if told.insert((*declared, first.at, second.at)) {
                let path = modules.path(module.id);
                let file = second.of.writer.file;
                found.push((file, diagnostic(modules, path, name, &first, &second)));
            }
        }
    }
    found
}

/// A driver, and where it writes the bits another drives too.
struct Located<'p> {
    of: &'p Placed<'p>,
    at: Span,
    /// The generate block or the interface instance it stands in, by its
    /// path in the module; empty for none.
    block: String,
}

impl Placed<'_> {
    fn located(&self, modules: &Modules, bits: &Range<u64>) -> Located<'_> {
        let Writer {
            frame,
            file,
            driver,
            ..
        } = *self.writer;
        let scopes = modules.scopes(self.id);
        let (block, at) = match scopes.written((frame, file, driver), self.signal, bits) {
            Some((at, span)) => (&*scopes.all[at].prefix, span),
            None => ("", self.writer.at),
        };
        Located {
            of: self,
            at,
            block: block.trim_end_matches('.').to_string(),
        }
    }
}

impl Located<'_> {
    fn what(&self, modules: &Modules) -> String {
        let Writer { file, driver, .. } = *self.of.writer;
        match (self.of.writer.what, driver) {
            (What::Process(kind), _) => format!("an `{}`", kind.keyword_text().unwrap_or("always")),
            (_, Driver::Instance(symbol)) => {
                let declared = &modules.elaboration.design()[file][symbol];
                match (&*declared.name.text, &declared.kind) {
                    ("", SymbolKind::Instance(instance)) => {
                        format!("an unnamed instance of `{}`", instance.definition.text)
                    }
                    (name, _) => format!("instance `{name}`"),
                }
            }
            _ => "a continuous assignment".to_string(),
        }
    }

    fn path(&self) -> String {
        match &*self.block {
            "" => self.of.path.clone(),
            block => format!("{}.{block}", self.of.path),
        }
    }
}

/// The error for the variable, or the `uwire`, `name` of the module at `path`, which `first`
/// and `second` drive.
fn diagnostic(
    modules: &Modules,
    path: &str,
    name: &str,
    first: &Located,
    second: &Located,
) -> Diagnostic {
    let what = (first.what(modules), second.what(modules));
    let key = |it: &Located| (it.of.writer.file, it.of.writer.driver);
    let message = if first.of.path != path || second.of.path != path {
        let places = (first.path(), second.path());
        format!(
            "`{path}.{name}` is driven by {} in `{}` and by {} in `{}`",
            what.0, places.0, what.1, places.1
        )
    } else if key(first) == key(second) {
        format!(
            "`{name}` is driven by {} in `{}` and again in `{}`",
            what.0, first.block, second.block
        )
    } else {
        format!("`{name}` is driven by {} and by {}", what.0, what.1)
    };
    Diagnostic::error(MULTIPLE_DRIVERS, second.at, message)
        .label(first.at, "driven here first")
        .note("a `uwire`, or a variable an `always_comb`, `always_ff`, `always_latch`, continuous assignment or output drives, may have no other driver")
}

//! Variables two things drive where the standard allows one: an
//! `always_comb`, `always_ff` or `always_latch` block, a continuous
//! assignment or an instance's output, and anything else that writes the
//! same bits. A `uwire` is a net, but may have one driver only as well.
//!
//! Only a definition no top reaches is compared here: at its parameters'
//! defaults, with every generate arm, and only drivers that exist together
//! clash. Since it may never be built, or be built with other parameters,
//! what it finds is a warning. What the tops build is compared exactly as
//! the hardware it lowers to, which is `astli-ir`'s to do.

use std::collections::hash_map::Entry;
use std::hash::Hash;
use std::ops::Range;

use astli_syntax::SyntaxKind::{self, *};
use astli_text::{Diagnostic, Label, Severity, Span};
use rustc_hash::FxHashMap;

use crate::access::{Access, Driver, Write, accesses};
use crate::design::{Design, FileId, SymbolRef};
use crate::diagnostics;
use crate::elab::Elaboration;
use crate::hir::*;
use crate::resolve::{Names, Resolution};
use crate::value::Value;

/// The generate arms a driver stands in, outermost first: each as the scope
/// and place of its `if` or `case` there, and the arm.
type Arms = Vec<(ScopeId, usize, usize)>;

/// The drivers of one file: where each stands, and what each writes.
struct Drivers {
    /// Each process's keyword.
    kinds: FxHashMap<Driver, SyntaxKind>,
    arms: FxHashMap<Driver, Arms>,
    /// What each writes, certainly, of the file's variables, but for those
    /// `through` holds.
    writes: FxHashMap<Driver, Vec<Access>>,
    /// What each writes, certainly, of an interface's variables, as
    /// `base.name`: through an interface port or an interface instance.
    through: FxHashMap<Driver, Vec<Access>>,
}

impl Drivers {
    fn new(design: &Design, file: FileId, names: &Names) -> Drivers {
        let hir = &design[file];
        let mut drivers = Drivers {
            kinds: FxHashMap::default(),
            arms: FxHashMap::default(),
            writes: FxHashMap::default(),
            through: FxHashMap::default(),
        };
        drivers.place(hir, hir.root(), &mut Vec::new());
        for access in accesses(design, file, names) {
            // What the instance writes through a `ref` port it writes
            // procedurally, as any number of procedures may.
            if matches!(access.write, None | Some(Write::Reference))
                || !access.certain
                || !drivers.arms.contains_key(&access.driver)
                || !(variable(design, access.symbol) || uwire(design, access.symbol))
            {
                continue;
            }
            if access.base.is_some() && in_interface(design, access.symbol) {
                drivers
                    .through
                    .entry(access.driver)
                    .or_default()
                    .push(access);
            } else if access.symbol.file == file {
                drivers
                    .writes
                    .entry(access.driver)
                    .or_default()
                    .push(access);
            }
        }
        drivers
    }

    /// Records each driver in `scope`, standing in `arms`.
    fn place(&mut self, hir: &Hir, scope: ScopeId, arms: &mut Arms) {
        for (index, member) in hir[scope].members.iter().enumerate() {
            let found: Vec<Driver> = match member {
                Member::Process(process) => {
                    let driver = Driver::Process(process.body);
                    self.kinds.insert(driver, process.kind);
                    vec![driver]
                }
                Member::Assign(assignments) => {
                    assignments.iter().map(|&it| Driver::Assign(it)).collect()
                }
                Member::Declare(symbol) => match &hir[*symbol].kind {
                    SymbolKind::Instance(_) => vec![Driver::Instance(*symbol)],
                    SymbolKind::Definition { scope, .. } => {
                        self.place(hir, *scope, arms);
                        continue;
                    }
                    // A net's initialiser drives it, and a variable's does not.
                    SymbolKind::Net(_) => vec![Driver::Init(*symbol)],
                    SymbolKind::Port(port) if port.keyword == Some(UWIRE_KW) => {
                        vec![Driver::Init(*symbol)]
                    }
                    _ => continue,
                },
                Member::GenerateIf(choices) | Member::GenerateCase { arms: choices, .. } => {
                    for (arm, choice) in choices.iter().enumerate() {
                        arms.push((scope, index, arm));
                        self.place(hir, choice.body, arms);
                        arms.pop();
                    }
                    continue;
                }
                Member::GenerateFor { body, .. } | Member::Generate(body) => {
                    self.place(hir, *body, arms);
                    continue;
                }
                // What a bound instance drives is in the target's file.
                Member::Import(_)
                | Member::Bind(_)
                | Member::Defparam(_)
                | Member::Alias(_)
                | Member::DefaultDisable(_)
                | Member::DefaultClocking(_)
                | Member::ElaborationTask(_)
                | Member::Opaque(_) => continue,
            };
            for driver in found {
                self.arms.insert(driver, arms.clone());
            }
        }
    }

    /// Whether `driver` must be a variable's only one: a continuous
    /// assignment, an instance's output, or an `always_comb`, `always_ff` or
    /// `always_latch`.
    fn sole(&self, driver: Driver) -> bool {
        match driver {
            Driver::Process(_) => matches!(
                self.kinds.get(&driver),
                Some(ALWAYS_COMB_KW | ALWAYS_FF_KW | ALWAYS_LATCH_KW)
            ),
            _ => true,
        }
    }

    /// Whether one of `a` and `b` exists whenever the other does: the
    /// generate arms one stands in are the first of those the other stands
    /// in. Two arms of one `if` never both exist, and two generate
    /// constructs may have conditions that exclude each other.
    fn together(&self, a: Driver, b: Driver) -> bool {
        let (Some(a), Some(b)) = (self.arms.get(&a), self.arms.get(&b)) else {
            return false;
        };
        a.starts_with(b) || b.starts_with(a)
    }

    /// A driver, as a message names it.
    fn what(&self, hir: &Hir, driver: Driver) -> String {
        match driver {
            Driver::Process(_) => match self.kinds.get(&driver) {
                Some(kind) => format!("an `{}`", kind.keyword_text().unwrap_or("always")),
                None => "a process".to_string(),
            },
            Driver::Assign(_) | Driver::Init(_) => "a continuous assignment".to_string(),
            Driver::Instance(symbol) => match (&*hir[symbol].name.text, &hir[symbol].kind) {
                ("", SymbolKind::Instance(instance)) => {
                    format!("an unnamed instance of `{}`", instance.definition.text)
                }
                (name, _) => format!("instance `{name}`"),
            },
            _ => "something else".to_string(),
        }
    }

    /// The first writer in `list` that clashes with one before it, and that
    /// one, as [`clash`] has it.
    fn clash<'a>(
        &self,
        list: &'a [Writer],
        together: impl Fn(&Writer, &Writer) -> bool,
    ) -> Option<(&'a Writer, &'a Writer)> {
        clash(list, |writer| self.sole(writer.driver), together)
    }

    /// The error for `name`, written by `first` and then by `second`.
    fn diagnostic(&self, hir: &Hir, name: &str, first: &Writer, second: &Writer) -> Diagnostic {
        let message = format!(
            "`{name}` is driven by {} and by {}",
            self.what(hir, first.driver),
            self.what(hir, second.driver)
        );
        let mut diagnostic = diagnostics::multiple_drivers(message, second.at);
        diagnostic.labels.push(Label {
            at: first.at,
            message: "driven here first".to_string(),
        });
        diagnostic
    }
}

/// The first writer in `list` that clashes with one before it, and that
/// one: some bit both write, one of them a sole driver, and both existing
/// together as `together` tells.
///
/// Two writers write some bit both where one writes all of the variable or
/// the parts they write overlap; a part whose bits sema cannot tell clashes
/// only with a write to all of it. Generated
/// code may drive each bit of a variable by itself, so rather than comparing every pair,
/// each writer of all of it is paired with the others, and the parts are
/// swept in the order of their bits.
fn clash(
    list: &[Writer],
    sole: impl Fn(&Writer) -> bool,
    together: impl Fn(&Writer, &Writer) -> bool,
) -> Option<(&Writer, &Writer)> {
    let clashes = |(second, first): (usize, usize)| {
        let (a, b) = (&list[first], &list[second]);
        (sole(a) || sole(b)) && together(a, b)
    };
    // The clash found, as (second, first): the earliest second, and for it
    // the earliest first.
    let mut best: Option<(usize, usize)> = None;
    for (whole, _) in list.iter().enumerate().filter(|(_, it)| it.whole) {
        if best.is_some_and(|(second, _)| second < whole) {
            break;
        }
        // In the order `best` ranks them.
        let earlier = (0..whole).map(|first| (whole, first));
        let later = (whole + 1..list.len()).map(|second| (second, whole));
        for pair in earlier.chain(later) {
            if best.is_some_and(|best| best <= pair) {
                break;
            }
            if clashes(pair) {
                best = Some(pair);
                break;
            }
        }
    }
    let mut parts: Vec<(u64, u64, usize)> = (list.iter().enumerate())
        .filter(|(_, it)| !it.whole)
        .flat_map(|(at, it)| (it.reach.iter()).map(move |part| (part.start, part.end, at)))
        .collect();
    parts.sort_unstable();
    // The parts begun before this one that end after it begins, by their
    // end and writer.
    let mut open: Vec<(u64, usize)> = Vec::new();
    for (start, end, at) in parts {
        open.retain(|&(end, _)| end > start);
        for &(_, other) in &open {
            let pair = (at.max(other), at.min(other));
            if other != at && best.is_none_or(|best| pair < best) && clashes(pair) {
                best = Some(pair);
            }
        }
        open.push((end, at));
    }
    best.map(|(second, first)| (&list[first], &list[second]))
}

/// One driver's writes to a variable.
struct Writer {
    driver: Driver,
    whole: bool,
    /// The bits its writes to parts of the variable reach, where sema can
    /// evaluate their selects.
    reach: Vec<Range<u64>>,
    at: Span,
}

/// Each variable's writers, one per driver, the variables in the order first
/// written.
struct Writers<K> {
    lists: Vec<(K, Vec<Writer>)>,
    /// Each variable's place in `lists`.
    by_key: FxHashMap<K, usize>,
    /// Each writer's place in its list, by the list's place and the driver:
    /// searching a long list for each write would be quadratic.
    by_writer: FxHashMap<(usize, Driver), usize>,
}

impl<K: Clone + Eq + Hash> Writers<K> {
    fn new() -> Self {
        Writers {
            lists: Vec::new(),
            by_key: FxHashMap::default(),
            by_writer: FxHashMap::default(),
        }
    }

    /// Adds `writer` to the writers of `key`, merged with the one of the
    /// same driver.
    fn add(&mut self, key: K, writer: Writer) {
        let list = match self.by_key.get(&key) {
            Some(&list) => list,
            None => {
                self.by_key.insert(key.clone(), self.lists.len());
                self.lists.push((key, Vec::new()));
                self.lists.len() - 1
            }
        };
        let writers = &mut self.lists[list].1;
        match self.by_writer.entry((list, writer.driver)) {
            Entry::Occupied(at) => {
                let it = &mut writers[*at.get()];
                it.whole |= writer.whole;
                it.reach.extend(writer.reach);
            }
            Entry::Vacant(at) => {
                at.insert(writers.len());
                writers.push(writer);
            }
        }
    }
}

/// What `expr`, written in `file`, names an interface instance by: an
/// interface port or an interface instance, with the index that picks an
/// element of an array of them, and any modport of it dropped. `None` where
/// it is none of those, a slice, or more than one index deep.
fn reference(design: &Design, file: FileId, expr: ExprId) -> Option<(SymbolRef, Option<ExprId>)> {
    let hir = &design[file];
    let (head, selects) = design.head(file, expr);
    let index = match selects[..] {
        [] => None,
        [select] => match hir[select].kind {
            ExprKind::Select {
                index, range: None, ..
            } => Some(index),
            _ => return None,
        },
        _ => return None,
    };
    let Some(Resolution::Declared(at)) = design.names(file).expr(head) else {
        return None;
    };
    if !matches!(hir[head].kind, ExprKind::Name(_)) {
        return None;
    }
    Some((at, index))
}

/// The clashes in the definitions of `file` that `reached` does not name,
/// at their parameters' defaults, each a warning.
pub(crate) fn at_defaults(
    elaboration: &Elaboration,
    file: FileId,
    reached: impl Fn(SymbolId) -> bool,
) -> Vec<Diagnostic> {
    let design = elaboration.design();
    let hir = &design[file];
    let drivers = Drivers::new(design, file, elaboration.names(file));
    let mut writers = Writers::new();
    // In the order written, as the first write is the one a message names
    // first.
    let mut written: Vec<&Access> = (drivers.writes.values().flatten())
        .chain(drivers.through.values().flatten())
        .collect();
    written.sort_by_key(|access| (access.at.src_id, access.at.start));
    for access in written {
        let Some(within) = access.within.filter(|&it| !reached(it)) else {
            continue;
        };
        let body = elaboration.body(SymbolRef {
            file,
            symbol: within,
        });
        // A variable of an interface is one per interface instance, and each
        // element of an array of them is an instance of its own; so a write
        // through a port or an instance is to the variable of the one it
        // names. Where the walk cannot tell which, as for an index it cannot
        // evaluate, two writes may reach different instances, and neither
        // is compared. Two ports may be connected to one instance, which
        // only an elaboration tells.
        let through = match access.base {
            Some(base) if in_interface(design, access.symbol) => {
                let Some((head, index)) = reference(design, file, base) else {
                    continue;
                };
                let index = match (index, body) {
                    (None, _) => None,
                    (Some(index), Some(body)) => match elaboration.eval(body, index) {
                        Value::Bits(bits) => match bits.to_i64() {
                            Some(index) => Some(index),
                            None => continue,
                        },
                        _ => continue,
                    },
                    (Some(_), None) => continue,
                };
                Some((head, index))
            }
            _ => None,
        };
        let reach =
            (access.place.zip(body)).and_then(|(place, body)| elaboration.reach(body, place));
        let writer = Writer {
            driver: access.driver,
            whole: access.whole,
            reach: reach.into_iter().collect(),
            at: access.at,
        };
        writers.add((access.symbol, through), writer);
    }
    let mut found = Vec::new();
    for ((symbol, through), list) in &writers.lists {
        let together = |a: &Writer, b: &Writer| drivers.together(a.driver, b.driver);
        let Some((first, second)) = drivers.clash(list, together) else {
            continue;
        };
        let name = &design.symbol(*symbol).name.text;
        let name = match through {
            None => name.to_string(),
            Some((head, None)) => format!("{}.{name}", design.symbol(*head).name.text),
            Some((head, Some(index))) => {
                format!("{}[{index}].{name}", design.symbol(*head).name.text)
            }
        };
        let mut diagnostic = drivers.diagnostic(hir, &name, first, second);
        diagnostic.severity = Severity::Warning;
        let note = "at its definition's parameter defaults, with every generate branch, \
                    so an error only if elaboration builds both";
        diagnostic.notes.push(note.to_string());
        found.push(diagnostic);
    }
    found
}

/// Whether `at` is declared in an interface, or in a generate block of one.
fn in_interface(design: &Design, at: SymbolRef) -> bool {
    let hir = &design[at.file];
    let definition = hir.enclosing(design.symbol(at).scope, ScopeKind::Definition);
    definition
        .and_then(|it| hir[it].owner)
        .is_some_and(|owner| {
            matches!(
                hir[owner].kind,
                SymbolKind::Definition {
                    keyword: INTERFACE_KW,
                    ..
                }
            )
        })
}

/// Whether `symbol` is a net of type `uwire`.
fn uwire(design: &Design, symbol: SymbolRef) -> bool {
    match &design.symbol(symbol).kind {
        SymbolKind::Net(net) => net.keyword == Some(UWIRE_KW),
        SymbolKind::Port(port) => port.keyword == Some(UWIRE_KW),
        _ => false,
    }
}

/// Whether `symbol` is a variable, of which the standard allows one driver
/// of these kinds; a net but a `uwire` may have many.
fn variable(design: &Design, symbol: SymbolRef) -> bool {
    match &design.symbol(symbol).kind {
        SymbolKind::Variable(_) => true,
        // An output with a data type and no net type is a variable. An
        // interface port after one is read as an output too, its type being
        // a name alone, but holds nothing itself.
        SymbolKind::Port(port) => {
            port.direction == Some(OUTPUT_KW)
                && design.interface_port(symbol).is_none()
                && matches!(port.keyword, None | Some(VAR_KW))
                && !matches!(port.ty.kind, TypeKind::Implicit { .. })
        }
        _ => false,
    }
}

//! Small faults that are put into a design to see whether a testbench notices.
//!
//! A [`Fault`] is a change of one operator or one condition of the source,
//! made where the word IR has it, so that the design is not read again. One
//! that is written once may be in the hardware often, in each turn of a loop
//! and in each module that other parameters make, and is changed in all.
//!
//! Most faults that a testbench misses never make a difference in it: nothing
//! gives the operator operands by which the two differ. A design that
//! [`watch`]es computes beside each value what the fault would make of it, and
//! one run says of all at once which those are. They need no run of their own,
//! as it would be the same.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use astli_ir::{
    Binary, Bits as Of, Module, ModuleId, Node, NodeKind, Op, Part, Signal, SignalId, Uses, Value,
    ValueId, What,
};
use astli_sema::{
    Bit, Bits, Design, Driver, ExprId, ExprKind, FileId, Packed, Shape, StmtKind, Ty,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::flat::Tap;

/// A change of the source that makes a design wrong.
#[derive(Debug, Clone)]
pub struct Fault {
    pub file: FileId,
    /// The expression that is changed, with its operands.
    pub span: Span,
    pub change: Change,
    /// The values it is in the hardware, in the order of the modules.
    sites: Vec<Site>,
}

#[derive(Debug, Clone, Copy)]
struct Site {
    module: ModuleId,
    value: ValueId,
    /// How many of its bits, from the lowest up, the design needs.
    bits: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Change {
    /// One operator for another.
    Swapped {
        from: &'static str,
        to: &'static str,
    },
    /// A `!` or a `~` that is left out.
    Dropped(&'static str),
    /// A condition of an `if` or a `?:` that never holds.
    Never,
    /// And one that always does.
    Always,
    /// A label of a `case` that never matches.
    Unmatched,
}

type Swap = (
    SyntaxKind,
    &'static str,
    &'static str,
    &'static [(Binary, Binary)],
);

/// Each operator that is swapped, as it is written, what is put in its place,
/// and what both are in the word IR, where `>` is a `<` the other way around.
const SWAPPED: [Swap; 22] = {
    use Binary::*;
    [
        (AMP_AMP, "&&", "||", &[(And, Or)]),
        (PIPE_PIPE, "||", "&&", &[(Or, And)]),
        (AMP, "&", "|", &[(And, Or)]),
        (PIPE, "|", "&", &[(Or, And)]),
        (CARET, "^", "|", &[(Xor, Or)]),
        (PLUS, "+", "-", &[(Add, Sub)]),
        (MINUS, "-", "+", &[(Sub, Add)]),
        (EQ_EQ, "==", "!=", &[(Eq, Ne)]),
        (BANG_EQ, "!=", "==", &[(Ne, Eq)]),
        (LT, "<", "<=", &[(LtU, LeU), (LtS, LeS)]),
        (LT_EQ, "<=", "<", &[(LeU, LtU), (LeS, LtS)]),
        (GT, ">", ">=", &[(LtU, LeU), (LtS, LeS)]),
        (GT_EQ, ">=", ">", &[(LeU, LtU), (LeS, LtS)]),
        (LT_LT, "<<", ">>", &[(Shl, ShrU)]),
        (GT_GT, ">>", "<<", &[(ShrU, Shl)]),
        (PLUS_EQ, "+=", "-=", &[(Add, Sub)]),
        (MINUS_EQ, "-=", "+=", &[(Sub, Add)]),
        (AMP_EQ, "&=", "|=", &[(And, Or)]),
        (PIPE_EQ, "|=", "&=", &[(Or, And)]),
        (CARET_EQ, "^=", "|=", &[(Xor, Or)]),
        (PLUS_PLUS, "++", "--", &[(Add, Sub)]),
        (MINUS_MINUS, "--", "++", &[(Sub, Add)]),
    ]
};

impl Change {
    /// What it makes of `value`, of which the design needs so many `bits`, if
    /// that is what it changes.
    fn of(self, value: &Value, bits: u64) -> Option<Op> {
        let constant = |bit: Bit| {
            let is_condition = value.width == 1 && !matches!(value.op, Op::Constant(_));
            is_condition.then(|| Op::Constant(Bits::bit_value(bit)))
        };
        match self {
            Change::Never | Change::Unmatched => constant(Bit::Zero),
            Change::Always => constant(Bit::One),
            Change::Dropped(_) => match value.op {
                Op::Not(of) => Some(Op::Extract { of, low: 0 }),
                _ => None,
            },
            Change::Swapped { from, .. } => {
                let Op::Binary { op: is, lhs, rhs } = value.op else {
                    return None;
                };
                // To add 1 to one bit is to take it away.
                if matches!(is, Binary::Add | Binary::Sub) && bits == 1 {
                    return None;
                }
                let (.., ops) = SWAPPED.iter().find(|it| it.1 == from)?;
                let &(_, op) = ops.iter().find(|(from, _)| *from == is)?;
                Some(Op::Binary { op, lhs, rhs })
            }
        }
    }
}

/// What is changed of each expression of a file, by its place.
type Written = FxHashMap<Span, Vec<Change>>;

fn written(design: &Design, file: FileId) -> Written {
    let hir = &design[file];
    let mut conditions: FxHashSet<ExprId> = FxHashSet::default();
    let mut labels: FxHashSet<ExprId> = FxHashSet::default();
    let mut written = Written::default();
    let swapped = |op| {
        let found = SWAPPED.iter().find(|it| it.0 == op);
        found.map(|&(_, from, to, _)| Change::Swapped { from, to })
    };
    for (_, stmt) in hir.stmts() {
        match &stmt.kind {
            StmtKind::If { condition, .. } => {
                conditions.insert(*condition);
            }
            StmtKind::Case { items, .. } => {
                labels.extend(items.iter().flat_map(|it| &it.labels));
            }
            // What these compute has the place of the statement.
            StmtKind::Expr(expr) => match hir[*expr].kind {
                // A nonblocking assignment, and no comparison.
                ExprKind::Assign { op: LT_EQ, .. } => {}
                ExprKind::Assign { op, .. }
                | ExprKind::Unary { op, .. }
                | ExprKind::Postfix { op, .. } => {
                    let changes = swapped(op).into_iter().collect();
                    written.insert(stmt.span, changes);
                }
                _ => {}
            },
            _ => {}
        }
    }
    conditions.extend(hir.exprs().filter_map(|(_, expr)| match expr.kind {
        ExprKind::Conditional { condition, .. } => Some(condition),
        _ => None,
    }));
    for (id, expr) in hir.exprs() {
        let mut changes = Vec::new();
        let is_condition = conditions.contains(&id);
        if is_condition {
            changes.extend([Change::Never, Change::Always]);
        }
        if labels.contains(&id) {
            changes.push(Change::Unmatched);
        }
        match expr.kind {
            // To turn a condition around is noticed wherever one of the two
            // above is.
            ExprKind::Unary { .. }
            | ExprKind::Binary {
                op: EQ_EQ | BANG_EQ,
                ..
            } if is_condition => {}
            ExprKind::Unary { op: BANG, .. } => changes.push(Change::Dropped("!")),
            ExprKind::Unary { op: TILDE, .. } => changes.push(Change::Dropped("~")),
            ExprKind::Binary { op, .. } => changes.extend(swapped(op)),
            _ => {}
        }
        if !changes.is_empty() {
            written.entry(expr.span).or_default().extend(changes);
        }
    }
    written
}

/// The faults of the files that `wanted` says yes to, in the order written,
/// but for what a testbench runs itself, as `taps` say of each module.
pub fn faults(
    design: &Design,
    lowered: &[Module],
    taps: &[Tap],
    wanted: impl Fn(FileId) -> bool,
) -> Vec<Fault> {
    let mut of_files: FxHashMap<FileId, Option<Written>> = FxHashMap::default();
    let mut found: BTreeMap<_, Fault> = BTreeMap::new();
    for (module, tap) in lowered.iter().zip(taps) {
        let used = module.used(|node| !tap.nodes.contains(&node));
        for (place, value) in module.values.iter().enumerate() {
            let bits = used[place];
            if bits == 0 {
                continue;
            }
            let (file, span) = (value.source.file, value.source.span);
            let written = of_files
                .entry(file)
                .or_insert_with(|| wanted(file).then(|| written(design, file)));
            let changes = written.iter().filter_map(|it| it.get(&span)).flatten();
            for &change in changes {
                if change.of(value, bits).is_some() {
                    // The outer one of two that begin together first.
                    let at = (file.index(), span.src_id, span.start, Reverse(span.end));
                    let fault = found.entry((at, change)).or_insert(Fault {
                        file,
                        span,
                        change,
                        sites: Vec::new(),
                    });
                    fault.sites.push(Site {
                        module: module.id,
                        value: ValueId::new(place),
                        bits,
                    });
                }
            }
        }
    }
    found.into_values().collect()
}

impl Fault {
    /// Changes all that `other` does too, as where a macro writes its argument
    /// twice.
    pub fn join(&mut self, other: Fault) {
        self.sites.extend(other.sites);
    }

    /// The modules `lowered` with the fault in them.
    pub fn put_in(&self, lowered: &[Module]) -> Vec<Module> {
        let mut changed = lowered.to_vec();
        for site in &self.sites {
            let value = &mut changed[site.module.index()].values[site.value.index()];
            value.op = (self.change.of(value, site.bits)).expect("it was found there");
        }
        changed
    }
}

/// Has each of the `lowered` modules compute which of `faults` make a
/// difference in it, in a signal of its own that its tap reads last. Gives the
/// fault that each bit of that is for, for each module.
pub fn watch(lowered: &mut [Module], taps: &mut [Tap], faults: &[Fault]) -> Vec<Vec<usize>> {
    let mut sites: Vec<Vec<(usize, Site)>> = vec![Vec::new(); lowered.len()];
    for (at, fault) in faults.iter().enumerate() {
        for &site in &fault.sites {
            sites[site.module.index()].push((at, site));
        }
    }
    let modules = lowered.iter_mut().zip(taps).zip(sites);
    modules
        .map(|((module, tap), sites)| {
            let Some(&(_, last)) = sites.last() else {
                return Vec::new();
            };
            let source = module[last.value].source;
            let values = &mut module.values;
            let made = |values: &mut Vec<Value>, op, width| {
                values.push(Value { op, width, source });
                ValueId::new(values.len() - 1)
            };
            let mut differ = Vec::new();
            for &(fault, Site { value, bits, .. }) in &sites {
                let is = &values[value.index()];
                let op = (faults[fault].change.of(is, bits)).expect("it was found there");
                let made_of_it = made(values, op, is.width);
                let [lhs, rhs] =
                    [value, made_of_it].map(|of| made(values, Op::Extract { of, low: 0 }, bits));
                let op = Binary::Ne;
                differ.push(made(values, Op::Binary { op, lhs, rhs }, 1));
            }
            let width = differ.len() as u32;
            // The first is the most significant.
            differ.reverse();
            let value = made(values, Op::Concat(differ), u64::from(width));
            let signal = SignalId::new(module.signals.len());
            let declared = module.definition;
            module.signals.push(Signal {
                name: "faults".into(),
                net: false,
                ty: Ty::Packed(Packed {
                    width,
                    signed: false,
                    four_state: false,
                    shape: Shape::Vector {
                        left: i64::from(width) - 1,
                        right: 0,
                    },
                }),
                declared,
            });
            let writes = vec![Part {
                signal,
                bits: Of::All,
                certain: true,
            }];
            module.nodes.push(Node {
                kind: NodeKind::Assign(value),
                what: What::Assign,
                driver: Driver::Init(declared.symbol),
                source,
                uses: Uses {
                    writes,
                    ..Uses::default()
                },
            });
            tap.reads.push(signal);
            sites.into_iter().map(|(fault, _)| fault).collect()
        })
        .collect()
}

//! What `check` reports of the hardware a design describes
//! ([D25](https://github.com/fischeti/astli/blob/main/docs/plan.md#4-decisions)).

use std::ops::Range;

use astli_sema::{BodyId, Built, Elaboration, FileId, SymbolKind, UNSUPPORTED_CONSTRUCT};
use astli_syntax::SyntaxKind::CONST_KW;
use astli_text::{Code, Diagnostic};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::drivers::{self, Drives};
use crate::follow::overlap;
use crate::lower::{without, written};
use crate::{
    Direction, Link, Module, ModuleId, Modules, Node, NodeKind, Of, Part, SignalId, Source,
    Stopped, What, Why,
};

/// Code that describes no hardware, below a top that is synthesized.
pub const NOT_SYNTHESIZABLE: Code = Code("not-synthesizable");

/// A variable that hardware reads and only its initial value sets, below a
/// top that is synthesized.
pub const INITIAL_VALUE_ONLY: Code = Code("initial-value-only");

/// What one module says of itself.
struct Said {
    drives: Drives,
    /// What of it is not lowered, or to a register that no flip-flop is, and
    /// what that stands in.
    opaque: Vec<(Stopped, Source)>,
    unset: Vec<Unset>,
    /// The modules it instantiates.
    below: Vec<ModuleId>,
}

/// A variable with bits that hardware reads and only an initial value sets.
struct Unset {
    name: Box<str>,
    /// Whether something else sets the rest of it.
    partly: bool,
    /// Where it is given that value.
    source: Source,
    /// What reads them; `None` where only the module's outputs do.
    read: Option<Source>,
}

/// Lowers each module `built` builds, and hands back the errors in them,
/// each with its file: [`MULTIPLE_DRIVERS`](astli_sema::MULTIPLE_DRIVERS) for
/// a variable two things drive where the standard allows one, and below the
/// tops `synthesized` names, whatever does not lower. That is
/// [`NOT_SYNTHESIZABLE`] where it describes no hardware, and
/// [`UNSUPPORTED_CONSTRUCT`] where astli does not lower it but a synthesis
/// tool may. A variable they read that only its initial value sets is
/// [`INITIAL_VALUE_ONLY`]. What sema does not read, [`check`](astli_sema::check) reports.
pub fn check(
    elaboration: &Elaboration,
    built: &Built,
    synthesized: &[BodyId],
) -> Vec<(FileId, Diagnostic)> {
    let modules = Modules::new(elaboration, built);
    let said = modules.each(|mut module| {
        modules.settle_resets(&mut module);
        Said::of(&modules, &module)
    });
    let drives: Vec<&Drives> = said.iter().map(|it| &it.drives).collect();
    let mut found = drivers::clashes(&modules, &drives);
    let mut open: Vec<ModuleId> = (synthesized.iter())
        .filter_map(|&top| modules.of_body(top))
        .collect();
    let mut judged = FxHashSet::default();
    // One place may stop many: a function's body, or a module built with
    // other parameters.
    let mut told = FxHashSet::default();
    while let Some(id) = open.pop() {
        if !judged.insert(id) {
            continue;
        }
        let said = &said[id.index()];
        open.extend(&said.below);
        for &(stopped, within) in &said.opaque {
            let Stopped { why, source } = stopped;
            if told.insert((source.file, source.span))
                && let Some(mut diagnostic) = unlowered(why, source, within)
            {
                if diagnostic.code == UNSUPPORTED_CONSTRUCT {
                    diagnostic = diagnostic
                        .note("a synthesis tool may accept it, but what it builds is not checked");
                }
                let built = format!("`{}` is synthesized, and builds it", modules.path(id));
                found.push((source.file, diagnostic.note(built)));
            }
        }
        for unset in &said.unset {
            let source = unset.source;
            if told.insert((source.file, source.span)) {
                let built = format!("`{}` is synthesized, and reads it", modules.path(id));
                found.push((source.file, unset.diagnostic().note(built)));
            }
        }
    }
    found
}

impl Said {
    fn of(modules: &Modules, module: &Module) -> Said {
        let nodes = module.nodes.iter().filter_map(|node| match node.kind {
            NodeKind::Opaque(stopped) => Some((stopped, node.source)),
            _ => None,
        });
        let resets = module.nodes.iter().filter_map(|node| match node.kind {
            NodeKind::Reg {
                reset: Some(reset), ..
            } if !module.is_constant(reset.value) => {
                let why = Why::Unlowered("an asynchronous reset to a value that is no constant");
                let source = node.source;
                Some((Stopped { why, source }, source))
            }
            _ => None,
        });
        let connections = module.instances.iter().flat_map(|it| &it.connections);
        let links = connections.filter_map(|connection| match connection.link {
            Link::Opaque(stopped) => Some((stopped, stopped.source)),
            _ => None,
        });
        Said {
            drives: Drives::of(modules, module),
            opaque: nodes.chain(resets).chain(links).collect(),
            unset: unset(modules, module),
            below: (module.instances.iter())
                .filter_map(|instance| match instance.of {
                    Of::Module(id) => Some(id),
                    Of::Unknown(_) => None,
                })
                .collect(),
        }
    }
}

impl Unset {
    fn diagnostic(&self) -> Diagnostic {
        let part = if self.partly { "part of " } else { "" };
        let message = format!(
            "only an initial value sets {part}`{}`, and synthesis ignores it",
            self.name
        );
        let diagnostic = Diagnostic::error(INITIAL_VALUE_ONLY, self.source.span, message)
            .pointing("make it a `localparam`, or drive it with `assign`");
        match self.read {
            Some(read) if read.file == self.source.file => diagnostic.label(read.span, "read here"),
            _ => diagnostic,
        }
    }
}

/// The variables of `module` with bits that hardware reads and only an
/// initial value sets. A `const` is none: nothing else may set it, so tools
/// take it for the constant it is.
fn unset(modules: &Modules, module: &Module) -> Vec<Unset> {
    let design = modules.elaboration.design();
    let constant = |part: &Part| match &design.symbol(module[part.signal].declared).kind {
        SymbolKind::Variable(variable) => variable.keyword == Some(CONST_KW),
        _ => false,
    };
    let starts: Vec<(&Node, &Part)> = (module.nodes.iter())
        .filter(|node| node.what == What::Initial)
        .flat_map(|node| node.uses.writes.iter().map(move |part| (node, part)))
        .filter(|(_, part)| !constant(part))
        .collect();
    if starts.is_empty() {
        return Vec::new();
    }
    let signals = starts.iter().map(|(_, part)| part.signal);
    let written = written(signals, &module.nodes, &module.instances);
    let nodes = (module.nodes.iter())
        .filter(|node| !matches!(node.kind, NodeKind::Simulation))
        .map(|node| (&node.uses, node.source));
    let links = (module.instances.iter())
        .flat_map(|instance| (instance.connections.iter()).map(|it| (&it.uses, instance.source)));
    let mut reads: FxHashMap<SignalId, Vec<(Range<u64>, Source)>> = FxHashMap::default();
    for (uses, source) in nodes.chain(links) {
        for part in &uses.reads {
            if part.certain && written.contains_key(&part.signal) {
                (reads.entry(part.signal).or_default()).push((part.bits.range(), source));
            }
        }
    }
    let mut told = FxHashSet::default();
    let mut found = Vec::new();
    for (node, part) in starts {
        let others = &written[&part.signal];
        let Some(width) = module[part.signal].width() else {
            continue;
        };
        let given = overlap(&part.bits.range(), &(0..width));
        let left = without(given.as_slice(), others);
        let read = (reads.get(&part.signal).into_iter().flatten())
            .find(|(read, _)| left.iter().any(|it| overlap(it, read).is_some()));
        let handed = || {
            (module.ports.iter())
                .any(|it| it.signal == part.signal && it.direction == Direction::Output)
        };
        if !left.is_empty() && (read.is_some() || handed()) && told.insert(part.signal) {
            found.push(Unset {
                name: module[part.signal].name.clone(),
                partly: !others.is_empty(),
                source: node.source,
                read: read.map(|(_, source)| *source),
            });
        }
    }
    found
}

/// The error for what stands at `source`, in the process or the assignment at
/// `within`, which it keeps from being lowered: none where `check` has its
/// cause already.
pub(crate) fn unlowered(why: Why, source: Source, within: Source) -> Option<Diagnostic> {
    let diagnostic = match why {
        Why::NotHardware(what) => Diagnostic::error(
            NOT_SYNTHESIZABLE,
            source.span,
            format!("{what} is not synthesizable"),
        )
        .pointing("describes no hardware"),
        Why::Unlowered(what) => Diagnostic::error(
            UNSUPPORTED_CONSTRUCT,
            source.span,
            format!("astli does not lower {what} to hardware"),
        )
        .pointing("not lowered"),
        Why::Unknown | Why::Undecided | Why::Unread(_) => return None,
    };
    Some(
        match within.file == source.file && within.span != source.span {
            true => diagnostic.label(within.span, "in this"),
            false => diagnostic,
        },
    )
}

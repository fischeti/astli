//! What `check` reports of the hardware a design describes
//! ([D25](https://github.com/fischeti/astli/blob/main/docs/plan.md#4-decisions)).

use astli_sema::{BodyId, Built, Elaboration, FileId, UNSUPPORTED_CONSTRUCT};
use astli_text::{Code, Diagnostic};
use rustc_hash::FxHashSet;

use crate::drivers::{self, Drives};
use crate::{Link, Module, ModuleId, Modules, NodeKind, Of, Source, Stopped, Why};

/// Code that describes no hardware, below a top that is synthesized.
pub const NOT_SYNTHESIZABLE: Code = Code("not-synthesizable");

/// What one module says of itself.
struct Said {
    drives: Drives,
    /// What of it is not lowered, or to a register that no flip-flop is, and
    /// what that stands in.
    opaque: Vec<(Stopped, Source)>,
    /// The modules it instantiates.
    below: Vec<ModuleId>,
}

/// Lowers each module `built` builds, and hands back the errors in them,
/// each with its file: [`MULTIPLE_DRIVERS`](astli_sema::MULTIPLE_DRIVERS) for
/// a variable two things drive where the standard allows one, and below the
/// tops `synthesized` names, whatever does not lower. That is
/// [`NOT_SYNTHESIZABLE`] where it describes no hardware, and
/// [`UNSUPPORTED_CONSTRUCT`] where astli does not lower it but a synthesis
/// tool may. What sema does not read, [`check`](astli_sema::check) reports.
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
            below: (module.instances.iter())
                .filter_map(|instance| match instance.of {
                    Of::Module(id) => Some(id),
                    Of::Unknown(_) => None,
                })
                .collect(),
        }
    }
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

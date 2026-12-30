//! The rules, a module per construct they read.

pub(crate) mod begin;
pub(crate) mod case;
pub(crate) mod clocks;
pub(crate) mod declarations;
pub(crate) mod docs;
pub(crate) mod drivers;
pub(crate) mod expressions;
pub(crate) mod files;
pub(crate) mod forbidden;
pub(crate) mod generate;
pub(crate) mod instances;
pub(crate) mod items;
pub(crate) mod labels;
pub(crate) mod names;
pub(crate) mod portability;
pub(crate) mod preproc;
pub(crate) mod procedural;
pub(crate) mod registers;
pub(crate) mod resets;
pub(crate) mod selects;
pub(crate) mod shadows;
pub(crate) mod signedness;
pub(crate) mod tokens;
pub(crate) mod types;
pub(crate) mod unused;
pub(crate) mod widths;

use astli_sema::{BodyId, ScopeId, ScopeKind, SymbolKind};
use astli_syntax::SyntaxKind::PACKAGE_KW;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::rule::DesignCx;

/// The bodies the tops build of each definition and generate block of the
/// file, which a built rule judges what they hold in. A definition or
/// block they build none of has none, so what it holds is not judged at
/// values it is never built with.
pub(crate) struct Bodies {
    of: FxHashMap<ScopeId, Vec<BodyId>>,
}

impl Bodies {
    pub(crate) fn new(cx: &DesignCx) -> Bodies {
        let mut of: FxHashMap<ScopeId, Vec<BodyId>> = FxHashMap::default();
        // A generate loop may build a block thousands of times, each a body.
        let mut seen = FxHashSet::default();
        for &frame in cx.linter.frames(cx.file).unwrap_or_default() {
            if seen.insert(frame) {
                of.entry(frame.0).or_default().push(frame.1);
            }
        }
        Bodies { of }
    }

    /// The bodies what `scope` holds is evaluated in: its generate
    /// block's, or else its definition's. A package, or the file's top
    /// level, has one body whatever builds it.
    pub(crate) fn of(&self, cx: &DesignCx, scope: ScopeId) -> Vec<BodyId> {
        let hir = cx.hir();
        let definition = hir.enclosing(scope, ScopeKind::Definition);
        let package = definition.and_then(|it| hir[it].owner).is_none_or(|owner| {
            matches!(
                hir[owner].kind,
                SymbolKind::Definition {
                    keyword: PACKAGE_KW,
                    ..
                }
            )
        });
        if package {
            return vec![cx.elaboration.body_at(cx.file, scope)];
        }
        let at = hir.enclosing(scope, ScopeKind::Generate).or(definition);
        at.and_then(|at| self.of.get(&at))
            .cloned()
            .unwrap_or_default()
    }
}

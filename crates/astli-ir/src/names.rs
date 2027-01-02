//! What the names in a module stand for, for who runs the processes that it
//! is not lowered from.

use astli_sema::typed::{Subroutine, TypedBody};
use astli_sema::{BodyId, ExprId, ExprKind, FileId, Resolution, SymbolRef, Value, Walked};
use astli_syntax::spelled_name;

use crate::frames::Frames;
use crate::lower::Modules;
use crate::scopes::{Named, Scopes};
use crate::{ModuleId, SignalId};

/// The scopes of a module, each told by a number: its own, its generate blocks'
/// and its interface instances'. Each [`SignalId`] is of
/// [`Module::signals`](crate::Module::signals).
pub struct Names<'a> {
    scopes: Scopes<'a>,
    frames: Frames<'a>,
}

/// A function or a task, and what it is written in.
pub struct Called<'n, 'a> {
    /// The scope that its names are seen from.
    pub scope: usize,
    pub walked: &'n Walked<'a>,
    pub typed: &'n TypedBody,
    pub subroutine: &'n Subroutine,
}

impl<'a> Names<'a> {
    pub(crate) fn new(modules: &'a Modules<'a>, id: ModuleId) -> Names<'a> {
        let scopes = Scopes::new(modules, modules.frame(id), false);
        let frames = Frames::new(modules, &scopes);
        Names { scopes, frames }
    }

    /// The scopes, its own first and each before those in it.
    pub fn scopes(&self) -> impl Iterator<Item = usize> {
        self.scopes.inside()
    }

    /// The place in [`Built::frames`](astli_sema::Built::frames) of what
    /// `scope` is of, which those of two interface instances share.
    pub fn frame(&self, scope: usize) -> usize {
        self.scopes.all[scope].frame
    }

    /// The scope that is `body`.
    pub fn scope_of(&self, body: BodyId) -> Option<usize> {
        self.scopes().find(|&scope| self.scopes.body(scope) == body)
    }

    /// What stands before a name of `scope`, `gen_lane[0].`.
    pub fn prefix(&self, scope: usize) -> &str {
        &self.scopes.all[scope].prefix
    }

    /// The typed body of `scope`, and the walk that typed it.
    pub fn typed(&self, scope: usize) -> (&Walked<'a>, &TypedBody) {
        self.frames.kept(&self.scopes, scope)
    }

    /// The net or variable that `expr`, written in `file`, names as seen from
    /// `scope`: none for one of a block or a subroutine, of a package or of
    /// another module.
    pub fn signal(&self, scope: usize, file: FileId, expr: ExprId) -> Option<SignalId> {
        self.scopes.signal_at(scope, file, expr)
    }

    /// The net or variable that `symbol` is as seen from `scope`.
    pub fn declared(&self, scope: usize, symbol: SymbolRef) -> Option<SignalId> {
        let at = self.scopes.declaring(scope, symbol)?;
        self.scopes.signal_of(at, symbol)
    }

    /// The interface of the module that `expr`, written in `file`, names as
    /// seen from `scope`, one of its [`scopes`](Self::scopes).
    pub fn interface(&self, scope: usize, file: FileId, expr: ExprId) -> Option<usize> {
        match self.scopes.name(scope, file, expr)? {
            Named::One(at) => Some(at),
            Named::Many(_) => None,
        }
    }

    /// The path of what the hierarchical name `expr`, written in `file`, names
    /// below an instance of the module, `gen_lane[0].i_fifo.count`.
    pub fn below(&self, scope: usize, file: FileId, expr: ExprId) -> Option<String> {
        let elaboration = self.scopes.elaboration;
        let design = elaboration.design();
        match &design[file][expr].kind {
            ExprKind::Name(name) => {
                let Resolution::Declared(symbol) = elaboration.names(file).expr(expr)? else {
                    return None;
                };
                let at = self.scopes.declaring(scope, symbol)?;
                Some(format!("{}{}", self.prefix(at), spelled_name(name)))
            }
            ExprKind::Member { base, name } => {
                let name = spelled_name(&name.text);
                match self.scopes.name(scope, file, *base) {
                    Some(Named::One(of)) => Some(format!("{}{name}", self.prefix(of))),
                    _ => Some(format!("{}.{name}", self.below(scope, file, *base)?)),
                }
            }
            ExprKind::Select {
                base,
                index,
                range: None,
            } => {
                let Value::Bits(index) = elaboration.eval(self.scopes.body(scope), *index) else {
                    return None;
                };
                let base = self.below(scope, file, *base)?;
                Some(format!("{base}[{}]", index.to_i64()?))
            }
            _ => None,
        }
    }

    /// The function or task `symbol` as `scope` sees it: none for one of a
    /// class or of another module.
    pub fn subroutine(&self, scope: usize, symbol: SymbolRef) -> Option<Called<'_, 'a>> {
        let (scope, walked, typed, subroutine) =
            self.frames.subroutine(&self.scopes, scope, symbol)?;
        Some(Called {
            scope,
            walked,
            typed,
            subroutine,
        })
    }
}

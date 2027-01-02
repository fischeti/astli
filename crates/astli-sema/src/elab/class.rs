//! A class's specializations: each set of values its parameters are given is
//! a body of its own, built in the one the class is declared in. What a
//! handle's type names is read there.

use astli_syntax::SyntaxKind::{SUPER_KW, THIS_KW};
use rustc_hash::FxHashMap;
use std::sync::Arc;

use super::{Body, BodyId, Cx, Elaboration, Given};
use crate::bind::{Bound, bind};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::{ClassTy, Ty};

/// How many classes a class may extend, one after the other, and how many
/// specializations may stand in another's parameters.
const DEPTH: usize = 64;

impl Elaboration {
    /// The class `at` as `name`, used in `cx`, names it, given `args` where
    /// it writes a list of parameters.
    pub(super) fn class_type(
        &self,
        cx: Cx,
        at: SymbolRef,
        name: ExprId,
        args: Option<&[Arg]>,
    ) -> Ty {
        let symbol = self.design.symbol(at);
        let body = match &symbol.kind {
            SymbolKind::Class(class) => self.specialized(cx, at, class, name, args),
            _ => None,
        };
        Ty::Class(Arc::new(ClassTy {
            name: symbol.name.text.clone(),
            class: at,
            body,
        }))
    }

    fn specialized(
        &self,
        cx: Cx,
        at: SymbolRef,
        class: &Class,
        name: ExprId,
        args: Option<&[Arg]>,
    ) -> Option<BodyId> {
        // In the class itself, its name alone is the one it is used in.
        if args.is_none()
            && !class.parameters.is_empty()
            && self.design.names(cx.file).is_own_class(name)
        {
            let mut around = self.around(cx.body);
            return around.find(|&it| self.scope(it) == (at.file, class.scope));
        }
        let declaring = self.owner(cx, at)?;
        let theirs = &self.design[at.file];
        let args = args.unwrap_or_default();
        let given: FxHashMap<SymbolId, Given> =
            (bind(theirs, &class.parameters, args, self.design.names(cx.file)).into_iter())
                .filter_map(|(parameter, given)| match given {
                    Bound::Expr(expr) => {
                        let (body, file) = (cx.body, cx.file);
                        Some((parameter, Given::Override { body, file, expr }))
                    }
                    Bound::Name(..) => None,
                })
                .collect();
        let new = |given| {
            self.new_body(Body {
                file: at.file,
                scope: class.scope,
                parent: Some(declaring),
                given,
                passed: Vec::new(),
            })
        };
        let key = (declaring, at.symbol);
        // Made before its key, which a parameter's default may ask for.
        let defaults = || (self.unspecialized).get(key, None, || Some(new(FxHashMap::default())));
        if given.is_empty() {
            return defaults();
        }
        // A default that names the class with others never ends.
        let within = std::iter::successors(Some(cx.body), |&body| {
            (self.bodies.get(body.index()).given.values()).find_map(|given| match given {
                &Given::Override { body, .. } if self.is_class(body) => Some(body),
                _ => None,
            })
        });
        if within.take(DEPTH).count() == DEPTH {
            return None;
        }
        let body = new(given);
        let own = self.parameter_keys(at.file, &class.parameters, body);
        let first = (self.classes.get(&key).is_none()).then(|| {
            let defaults = defaults()?;
            let key = self.parameter_keys(at.file, &class.parameters, defaults);
            Some((key, defaults))
        });
        let mut classes = self.classes.shard(&key);
        let bodies = (classes.entry(key)).or_insert_with(|| first.flatten().into_iter().collect());
        if let Some((_, same)) = bodies.iter().find(|(key, _)| *key == own) {
            return Some(*same);
        }
        bodies.push((own, body));
        Some(body)
    }

    /// `body` and each around it.
    fn around(&self, body: BodyId) -> impl Iterator<Item = BodyId> {
        std::iter::successors(Some(body), |&body| self.parent(body))
    }

    /// Whether `body` is a class's.
    pub fn is_class(&self, body: BodyId) -> bool {
        let (file, scope) = self.scope(body);
        self.design[file][scope].kind == ScopeKind::Class
    }

    /// The specialization that the class `body` is one of extends: `None`
    /// where it extends none, or sema does not know which.
    pub fn base(&self, body: BodyId) -> Option<BodyId> {
        let (file, scope) = self.scope(body);
        let hir = &self.design[file];
        let SymbolKind::Class(Class {
            extends: Some((base, _)),
            ..
        }) = &hir[hir[scope].owner?].kind
        else {
            return None;
        };
        self.bases.get(body, None, || {
            match self.resolve_type(self.cx(body), base) {
                Ty::Class(class) => class.body,
                _ => None,
            }
        })
    }

    /// The class `body` is of, then each it extends.
    pub fn bases(&self, body: BodyId) -> impl Iterator<Item = BodyId> {
        std::iter::successors(Some(body), |&body| self.base(body)).take(DEPTH)
    }

    /// The body that declares `at`, which `expr`, written in `body`, names:
    /// of a class's member, the specialization that has it, or what that
    /// extends.
    pub fn declaring(&self, body: BodyId, expr: ExprId, at: SymbolRef) -> Option<BodyId> {
        self.owner(self.through_class(self.cx(body), expr, at), at)
    }

    /// The type of `this` in `cx`: none outside a specialization.
    pub(super) fn this(&self, cx: Cx) -> Option<Ty> {
        let body = self.around(cx.body).find(|&it| self.is_class(it))?;
        let (file, scope) = self.scope(body);
        let hir = &self.design[file];
        let symbol = hir[scope].owner?;
        Some(Ty::Class(Arc::new(ClassTy {
            name: hir[symbol].name.text.clone(),
            class: SymbolRef { file, symbol },
            body: Some(body),
        })))
    }

    /// Where `at`, which `expr` names in `cx`, is read: for a member of a
    /// class named through a handle, `h.m`, or the class, `C #(8)::m`, in its
    /// specialization.
    pub(super) fn through_class<'a>(&self, cx: Cx<'a>, expr: ExprId, at: SymbolRef) -> Cx<'a> {
        let hir = &self.design[cx.file];
        if !self.in_class(at) {
            return cx;
        }
        let of = match &hir[expr].kind {
            ExprKind::Member { base, .. } => match hir[*base].kind {
                ExprKind::Keyword(THIS_KW | SUPER_KW) => return cx,
                _ => self.self_type(cx, *base),
            },
            ExprKind::Scoped { base, .. } => self.named_type(cx, *base),
            _ => return cx,
        };
        self.in_object(cx, &of)
    }

    /// Where a member of something of type `of` is evaluated: in the body of
    /// its class, if it has one.
    fn in_object<'a>(&self, cx: Cx<'a>, of: &Ty) -> Cx<'a> {
        match of {
            Ty::Class(class) => class.body.map_or(cx, |body| self.cx(body)),
            _ => cx,
        }
    }

    /// What `expr`, a member of something of type `of`, names, and where
    /// that is evaluated: [`resolution`](Self::resolution) and
    /// [`through_class`](Self::through_class) for who has the type already,
    /// since to ask for it again at each step takes a chain of members
    /// exponential time.
    pub(super) fn member_of<'a>(
        &self,
        cx: Cx<'a>,
        expr: ExprId,
        of: &Ty,
    ) -> Option<(Cx<'a>, SymbolRef)> {
        let hir = &self.design[cx.file];
        let ExprKind::Member { base, name } = &hir[expr].kind else {
            return None;
        };
        let at = match (self.design.names(cx.file).expr(expr), of) {
            (Some(Resolution::Declared(at)), _) => at,
            (_, Ty::Class(class)) => match self.design.class_member(class.class, &name.text) {
                Resolution::Declared(at) => at,
                _ => return None,
            },
            _ => return None,
        };
        let here = matches!(hir[*base].kind, ExprKind::Keyword(THIS_KW | SUPER_KW));
        match here || !self.in_class(at) {
            true => Some((cx, at)),
            false => Some((self.in_object(cx, of), at)),
        }
    }
}

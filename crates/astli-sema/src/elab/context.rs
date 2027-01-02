//! The type each expression takes from where it stands: from the
//! expression around it, or from what it is given to.
//!
//! An expression's context type depends on its parents, which the HIR does
//! not link, so it is found by a walk down from a root whose context a
//! reader knows: one given to a target, as a conversion is, or one by
//! itself, as a condition is. The walk takes each operand as `eval_at` and
//! `eval_assign` do, case by case, with the rules they share: how an
//! [`Operator`] sizes its operands, `merge`, `assigned_type` and a
//! pattern's slots. It is apart from evaluation, which follows only the arm
//! a constant condition takes and stops at what it cannot evaluate. The
//! tests below hold the two together: each type evaluation takes an
//! operand at is the one the walk gives, over `tests/data` and the corpus.

use astli_syntax::SyntaxKind::*;

use super::expr::{Operator, assigned_type, compound, merge};
use super::{BodyId, Cx, Elaboration, Walked};
use crate::bind::{Bound, bind};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::{Packed, Shape, Ty};
use crate::value::Value;

/// What a reader knows of where the root of [`Walked::context`] stands.
#[derive(Debug, Clone, Copy)]
pub enum Root<'a> {
    /// By itself: a condition, an expression statement, an event.
    Own,
    /// An operand at a type the expression around it gives, as a `case`'s
    /// selector and labels are at [`Walked::case_type`].
    At(&'a Ty),
    /// Given to something of a type: the right side of an assignment, an
    /// initialiser, a parameter's value, an input's connection, an argument,
    /// what a function returns, each as [`Conversion`](crate::Conversion)
    /// lists it.
    Given(&'a Ty),
}

/// An expression where it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Context {
    pub expr: ExprId,
    /// Its type by itself, [`Walked::expr_type`].
    pub own: Ty,
    /// The type it is evaluated at: its own, or one the expression around it
    /// gives, at least as wide; an untyped pattern's and a fill's are its
    /// target's. Where it is not `own`, the expression is converted from
    /// `own` to it.
    pub ty: Ty,
    /// What it is given to, where it is: converted from `ty` to it.
    pub target: Option<Ty>,
}

/// A step of the walk [`Walked::nested`] makes.
pub(crate) enum Step {
    /// Into an expression, before what it is made of.
    Into(Context),
    /// Out of the last one entered that is not left yet.
    Out,
}

impl Walked<'_> {
    /// Gives `f` the context of `root`, standing as `stands` says, and of
    /// each expression it is made of that it evaluates, each before what it
    /// is made of. A pattern's `default:` value fills slots of several
    /// types, and is given once for each. What a type, a property or
    /// constraints hold, what `::` follows and a pattern's keys are no
    /// values, and are left out.
    pub fn context(&self, root: ExprId, stands: Root, mut f: impl FnMut(Context)) {
        self.nested(root, stands, |step| {
            if let Step::Into(context) = step {
                f(context)
            }
        });
    }

    /// [`context`](Self::context), telling too where each expression ends.
    pub(crate) fn nested(&self, root: ExprId, stands: Root, mut f: impl FnMut(Step)) {
        let elaboration = self.elaboration;
        let cx = self.cx();
        match stands {
            Root::Own => elaboration.by_itself(cx, root, &mut f),
            // An item of a `case … inside` may be a range.
            Root::At(ty) => match elaboration.design[self.file][root].kind {
                ExprKind::Range { op: COLON, lo, hi } => {
                    elaboration.range_at(cx, root, [lo, hi], ty, &mut f)
                }
                _ => elaboration.sized_at(cx, root, ty, &mut f),
            },
            Root::Given(target) => elaboration.given_to(cx, root, target, &mut f),
        }
    }

    /// The value of `context`'s expression where it stands: at its type, or
    /// converted to its target.
    pub fn eval_in(&self, context: &Context) -> Value {
        let elaboration = self.elaboration;
        match &context.target {
            Some(target) => elaboration.eval_assign(self.cx(), context.expr, target),
            None => elaboration.eval_at(self.cx(), context.expr, &context.ty),
        }
    }

    /// Where in a value of type `ty` each value the pattern `expr` gives it
    /// goes: its first bit, the value and the type of the slot it fills.
    pub(crate) fn pattern(&self, expr: ExprId, ty: &Ty) -> Option<Vec<(u64, ExprId, Ty)>> {
        let elaboration = self.elaboration;
        let ExprKind::Pattern { items, .. } = &elaboration.design[self.file][expr].kind else {
            return None;
        };
        let mut found = Vec::new();
        elaboration.filled(self.cx(), items, None, ty, 0, &mut found)?;
        Some(found)
    }

    /// How many bits each block a `<<` stream reverses has, `slice` being
    /// what it writes before its operands, a constant or a type: `None`
    /// where sema cannot tell.
    pub fn slice_size(&self, slice: ExprId) -> Option<u64> {
        self.elaboration.slice_size(self.cx(), slice).ok()
    }

    /// The type a `case`'s `selector` and its `labels`, or an `inside`'s
    /// operand and its set, are compared at: the widest of them.
    pub fn case_type(&self, selector: ExprId, labels: &[ExprId]) -> Ty {
        self.elaboration.set_type(self.cx(), selector, labels)
    }
}

impl Elaboration {
    /// `expr` given to something of type `target`, as `eval_assign` takes
    /// it.
    fn given_to(&self, cx: Cx, expr: ExprId, target: &Ty, f: &mut dyn FnMut(Step)) {
        let hir = &self.design[cx.file];
        let own = self.self_type(cx, expr);
        let give = |f: &mut dyn FnMut(Step), ty: Ty| {
            f(Step::Into(Context {
                expr,
                own: own.clone(),
                ty,
                target: Some(target.clone()),
            }))
        };
        // `new[n]` makes an array of the target's type, which `new[n](source)`
        // fills from what is given to one.
        if let Ty::Dynamic(_) = target
            && let Some((_, source)) = hir.new_array(expr)
        {
            give(f, target.clone());
            match (&hir[expr].kind, source) {
                (ExprKind::Call { callee, .. }, Some(source)) => {
                    self.by_itself(cx, *callee, f);
                    self.given_to(cx, source, target, f);
                }
                _ => self.operands(cx, expr, target, f),
            }
            return f(Step::Out);
        }
        // `new` constructs an object of the class it is given to.
        if let Ty::Class(class) = target
            && let Some(args) = hir.constructs(expr)
        {
            give(f, target.clone());
            if let ExprKind::Call { callee, .. } = hir[expr].kind {
                self.by_itself(cx, callee, f);
            }
            let constructor = self.design.constructor(class.class);
            self.arguments_of(cx, constructor.map(|it| (it, class.body)), args, None, f);
            return f(Step::Out);
        }
        match (&hir[expr].kind, target) {
            (ExprKind::Pattern { ty, items }, _) => {
                let ty = match ty {
                    Some(_) => own.clone(),
                    None => target.clone(),
                };
                give(f, ty.clone());
                self.pattern_items(cx, items, None, &ty, &mut |item, ty| {
                    self.given_to(cx, item, ty, f)
                });
            }
            (
                ExprKind::Conditional {
                    condition,
                    then_value,
                    else_value,
                    ..
                },
                _,
            ) if [then_value, else_value]
                .iter()
                .any(|&&arm| matches!(hir[arm].kind, ExprKind::Pattern { ty: None, .. })) =>
            {
                give(f, target.clone());
                self.by_itself(cx, *condition, f);
                self.given_to(cx, *then_value, target, f);
                self.given_to(cx, *else_value, target, f);
            }
            // A stream is left-aligned in a wider target rather than
            // extended, so it is taken at its own type.
            (ExprKind::Stream { .. }, _) => {
                give(f, own.clone());
                self.operands(cx, expr, &own, f);
            }
            (ExprKind::Concat(parts), Ty::Array(array)) => {
                give(f, target.clone());
                for &part in parts {
                    self.given_to(cx, part, &array.element, f);
                }
            }
            // A part that is itself an array gives each of its elements.
            (ExprKind::Concat(parts), Ty::Dynamic(dynamic)) => {
                give(f, target.clone());
                let nested = matches!(dynamic.element, Ty::Array(_) | Ty::Dynamic(_));
                for &part in parts {
                    match self.self_type(cx, part) {
                        part_ty @ (Ty::Array(_) | Ty::Dynamic(_)) if !nested => {
                            self.sized_at(cx, part, &part_ty, f)
                        }
                        _ => self.given_to(cx, part, &dynamic.element, f),
                    }
                }
            }
            _ => {
                let ty = assigned_type(target, &own);
                give(f, ty.clone());
                self.operands(cx, expr, &ty, f);
            }
        }
        f(Step::Out);
    }

    /// `expr` evaluated at its own type.
    fn by_itself(&self, cx: Cx, expr: ExprId, f: &mut dyn FnMut(Step)) {
        let own = self.self_type(cx, expr);
        self.sized(cx, expr, own.clone(), &own, f);
    }

    /// `expr` evaluated at `ty`, as `eval_at` takes it.
    fn sized_at(&self, cx: Cx, expr: ExprId, ty: &Ty, f: &mut dyn FnMut(Step)) {
        self.sized(cx, expr, self.self_type(cx, expr), ty, f);
    }

    /// `expr`, of type `own` by itself, evaluated at `ty`.
    fn sized(&self, cx: Cx, expr: ExprId, own: Ty, ty: &Ty, f: &mut dyn FnMut(Step)) {
        f(Step::Into(Context {
            expr,
            own,
            ty: ty.clone(),
            target: None,
        }));
        self.operands(cx, expr, ty, f);
        f(Step::Out);
    }

    /// The range `item`, whose `bounds` are compared at `ty`: it is no
    /// value, its bounds are.
    fn range_at(
        &self,
        cx: Cx,
        item: ExprId,
        bounds: [ExprId; 2],
        ty: &Ty,
        f: &mut dyn FnMut(Step),
    ) {
        let own = self.self_type(cx, item);
        f(Step::Into(Context {
            expr: item,
            own: own.clone(),
            ty: own,
            target: None,
        }));
        for bound in bounds {
            match self.design[cx.file][bound].kind {
                ExprKind::Keyword(DOLLAR) => self.by_itself(cx, bound, f),
                _ => self.sized_at(cx, bound, ty, f),
            }
        }
        f(Step::Out);
    }

    /// What `expr`, evaluated at `ty`, is made of, each as it is evaluated.
    fn operands(&self, cx: Cx, expr: ExprId, ty: &Ty, f: &mut dyn FnMut(Step)) {
        let hir = &self.design[cx.file];
        let own = |expr: ExprId, f: &mut dyn FnMut(Step)| self.by_itself(cx, expr, f);
        match &hir[expr].kind {
            ExprKind::Unary {
                op: PLUS | MINUS | TILDE,
                operand,
            } => self.sized_at(cx, *operand, ty, f),
            ExprKind::Binary { op, lhs, rhs } => {
                let (lhs_ty, rhs_ty) = match Operator::of(*op) {
                    Some(Operator::Context) => (ty.clone(), ty.clone()),
                    Some(Operator::Power | Operator::Shift) => {
                        (ty.clone(), self.self_type(cx, *rhs))
                    }
                    Some(Operator::Compare) => {
                        let common = self.common(cx, *lhs, *rhs);
                        (common.clone(), common)
                    }
                    Some(Operator::Logical) | None => {
                        (self.self_type(cx, *lhs), self.self_type(cx, *rhs))
                    }
                };
                self.sized_at(cx, *lhs, &lhs_ty, f);
                self.sized_at(cx, *rhs, &rhs_ty, f);
            }
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => {
                own(*condition, f);
                self.sized_at(cx, *then_value, ty, f);
                self.sized_at(cx, *else_value, ty, f);
            }
            // A string's parts are strings.
            ExprKind::Concat(parts) if self.self_type(cx, expr) == Ty::String => {
                for &part in parts {
                    self.sized_at(cx, part, &Ty::String, f);
                }
            }
            // `signed'` and `unsigned'` change the signing alone; any other
            // cast converts as an assignment does.
            ExprKind::Cast { ty: to, operand } => match hir[*to].kind {
                ExprKind::Keyword(SIGNED_KW | UNSIGNED_KW) => own(*operand, f),
                _ => self.given_to(cx, *operand, &self.self_type(cx, expr), f),
            },
            ExprKind::Pattern { ty: written, items } => {
                let target = match written {
                    Some(_) => self.self_type(cx, expr),
                    None => ty.clone(),
                };
                self.pattern_items(cx, items, None, &target, &mut |item, ty| {
                    self.given_to(cx, item, ty, f)
                });
            }
            ExprKind::Assign { op, lhs, rhs, .. } => {
                let target = self.self_type(cx, *lhs);
                own(*lhs, f);
                match compound(*op) {
                    None => self.given_to(cx, *rhs, &target, f),
                    Some(op) if Operator::of(op) == Some(Operator::Context) => {
                        let ty = merge(&target, &self.self_type(cx, *rhs));
                        self.sized_at(cx, *rhs, &ty, f)
                    }
                    Some(_) => own(*rhs, f),
                }
            }
            ExprKind::Inside { expr: tested, set }
            | ExprKind::Dist {
                expr: tested, set, ..
            } => {
                let common = self.set_type(cx, *tested, set);
                self.sized_at(cx, *tested, &common, f);
                for &item in set {
                    match &hir[item].kind {
                        ExprKind::Range { op: COLON, lo, hi } => {
                            self.range_at(cx, item, [*lo, *hi], &common, f)
                        }
                        // An array's elements are compared, each at the type.
                        _ => match self.self_type(cx, item) {
                            Ty::Array(_) | Ty::Dynamic(_) | Ty::Associative(_) => own(item, f),
                            _ => self.sized_at(cx, item, &common, f),
                        },
                    }
                }
                if let ExprKind::Dist { weights, .. } = &hir[expr].kind {
                    weights.iter().flatten().for_each(|it| own(it.value, f));
                }
            }
            ExprKind::Call { callee, args } => {
                own(*callee, f);
                self.arguments(cx, *callee, args, f);
            }
            // Each operand of a stream by itself, and its slice if that is
            // no type: the braces around them are no value.
            ExprKind::Stream { slice, concat, .. } => {
                if let Some(slice) = slice.filter(|&slice| self.is_value(cx, slice)) {
                    own(slice, f);
                }
                if let ExprKind::Concat(parts) = &hir[*concat].kind {
                    for &part in parts {
                        own(part, f);
                    }
                }
            }
            // None of these is a value.
            ExprKind::Type(_)
            | ExprKind::Scoped { .. }
            | ExprKind::Property(_)
            | ExprKind::Constrained { .. } => {}
            _ => hir.expr_children(expr, |child| {
                if let Node::Expr(child) = child {
                    own(child, f)
                }
            }),
        }
    }

    /// The arguments of a call: each given to its input where the callee is
    /// a subroutine the design declares or a `let`, and by itself otherwise.
    fn arguments(&self, cx: Cx, callee: ExprId, args: &[Arg], f: &mut dyn FnMut(Step)) {
        // A format is a string, and the steps an enum's `next` or `prev`
        // takes an `int unsigned`.
        let first = match &self.design[cx.file][callee].kind {
            ExprKind::System(name) if &**name == "$sformatf" => Some(Ty::String),
            ExprKind::Member { base, name } if matches!(&*name.text, "next" | "prev") => {
                match self.self_type(cx, *base) {
                    Ty::Packed(Packed {
                        shape: Shape::Enum(_),
                        ..
                    }) => Some(Ty::Packed(Packed::vector(32, false, false))),
                    _ => None,
                }
            }
            _ => None,
        };
        let called = match self.resolution(cx, callee) {
            Some(Resolution::Declared(at)) => {
                let owner = self.owner(self.through_class(cx, callee, at), at);
                Some((at, owner))
            }
            _ => None,
        };
        self.arguments_of(cx, called, args, first, f);
    }

    /// The arguments of a call of `called`, declared in the body beside it,
    /// if that is known; `first` is what the first is evaluated at where
    /// nothing says so otherwise.
    fn arguments_of(
        &self,
        cx: Cx,
        called: Option<(SymbolRef, Option<BodyId>)>,
        args: &[Arg],
        first: Option<Ty>,
        f: &mut dyn FnMut(Step),
    ) {
        let mut given = Vec::new();
        if let Some((at, owner)) = called
            && let SymbolKind::Subroutine { ports, .. } | SymbolKind::Let { ports, .. } =
                &self.design.symbol(at).kind
        {
            let theirs = &self.design[at.file];
            for (formal, actual) in bind(theirs, ports, args, self.design.names(cx.file)) {
                let Bound::Expr(value) = actual else {
                    continue;
                };
                // A `let`'s formal with no type stands for what it is given.
                if let SymbolKind::Port(Port { ty, .. }) = &theirs[formal].kind
                    && ty.is_untyped()
                    && theirs.is_let_formal(formal)
                {
                    continue;
                }
                // An argument written without a direction has the one before
                // it, and the first an input's.
                let place = ports.iter().position(|&it| it == formal).unwrap_or(0);
                let direction =
                    (ports[..=place].iter().rev()).find_map(|&id| match theirs[id].kind {
                        SymbolKind::Port(Port { direction, .. }) => direction,
                        _ => None,
                    });
                if direction.is_none_or(|direction| direction == INPUT_KW) {
                    let ty = match owner {
                        Some(owner) => self.type_of(owner, formal),
                        None => Ty::unknown(self.foreign(at)),
                    };
                    // What a type parameter without a value is, as a mailbox's
                    // of any messages, holds anything as it is.
                    if ty.reason() != Some(crate::unknown::Reason::Unset) {
                        given.push((value, ty));
                    }
                }
            }
        }
        let at = match (first, args.first()) {
            (Some(ty), Some(Arg::Positional(Some(value)))) => Some((*value, ty)),
            _ => None,
        };
        for arg in args {
            let value = match arg {
                Arg::Positional(Some(value))
                | Arg::Named {
                    value: Some(value), ..
                } => *value,
                Arg::Implicit { value, .. } => *value,
                _ => continue,
            };
            if let Some((_, ty)) = given.iter().find(|(it, _)| *it == value) {
                self.given_to(cx, value, ty, f);
            } else if let Some((_, ty)) = at.as_ref().filter(|(it, _)| *it == value) {
                self.sized_at(cx, value, ty, f);
            } else {
                self.by_itself(cx, value, f);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! Each type `eval_at` takes an expression at, evaluating any expression
    //! the walk gives where it stands, is one the walk gives that
    //! expression: every parameter's value, initialiser, continuous
    //! assignment and expression of a process, in each definition of a
    //! file elaborated alone, at its defaults.

    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use astli_parse::parse_expanded;
    use astli_preproc::Session;
    use astli_testing::corpus;
    use rayon::prelude::*;

    use super::super::{BodyId, Cx};
    use super::{Context, Root};
    use crate::design::{Design, SymbolRef};
    use crate::hir::*;
    use crate::lower;
    use crate::types::Ty;
    use crate::{Elaboration, Hir};

    thread_local! {
        static RECORDED: RefCell<Option<Vec<(BodyId, ExprId, Ty)>>> = const { RefCell::new(None) };
    }

    /// Notes that `expr` is evaluated at `ty`, outside a constant
    /// function's run, if a test is recording; whether one is.
    pub(in crate::elab) fn record(cx: Cx, expr: ExprId, ty: &Ty) -> bool {
        RECORDED.with(|recorded| match recorded.borrow_mut().as_mut() {
            Some(recorded) => {
                if cx.run.is_none() {
                    recorded.push((cx.body, expr, ty.clone()));
                }
                true
            }
            None => false,
        })
    }

    /// What evaluation and the walk disagree on in the file at `path`, a
    /// line each.
    fn disagreements(path: &Path) -> Vec<String> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let mut session = Session::new();
        let file = session.add(path, text);
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
        let design = elaboration.design();
        let (file, hir) = design.files().next().unwrap();
        let origins = session.origins();
        let mut found = Vec::new();
        for (symbol, declared) in hir.symbols() {
            let SymbolKind::Definition { scope, .. } = declared.kind else {
                continue;
            };
            let Some(body) = elaboration.body(SymbolRef { file, symbol }) else {
                continue;
            };
            let walked = elaboration.walk(body);
            for (root, target) in roots(&elaboration, hir, body, scope) {
                let stands = match &target {
                    Some(target) => Root::Given(target),
                    None => Root::Own,
                };
                let mut given: Vec<Context> = Vec::new();
                walked.context(root, stands, |context| given.push(context));
                for context in &given {
                    RECORDED.with(|recorded| *recorded.borrow_mut() = Some(Vec::new()));
                    walked.eval_in(context);
                    let recorded = RECORDED.with(|recorded| recorded.borrow_mut().take());
                    for (at, expr, ty) in recorded.unwrap_or_default() {
                        let walk = || given.iter().filter(|it| it.expr == expr);
                        if at != body || walk().next().is_none() || walk().any(|it| it.ty == ty) {
                            continue;
                        }
                        let span = hir[expr].span;
                        let walk: Vec<String> = walk().map(|it| it.ty.to_string()).collect();
                        found.push(format!(
                            "{}:{}: `{}` evaluated at {ty}, the walk gives {walk:?}",
                            path.display(),
                            origins.line_col(span.src_id, span.start),
                            origins.slice(span),
                        ));
                    }
                }
            }
        }
        found
    }

    /// Each root of `scope`, a definition's, with what it is given to.
    fn roots(
        elaboration: &Elaboration,
        hir: &Hir,
        body: BodyId,
        scope: ScopeId,
    ) -> Vec<(ExprId, Option<Ty>)> {
        let mut roots = Vec::new();
        let mut stmts = Vec::new();
        for member in &hir[scope].members {
            match member {
                Member::Declare(symbol) => match &hir[*symbol].kind {
                    SymbolKind::Parameter(Parameter {
                        is_type: false,
                        value: Some(value),
                        ..
                    }) => roots.push((*value, Some(elaboration.type_of(body, *symbol)))),
                    SymbolKind::Net(data) | SymbolKind::Variable(data) => {
                        if let Some(init) = data.init {
                            roots.push((init, Some(elaboration.type_of(body, *symbol))));
                        }
                    }
                    _ => {}
                },
                Member::Assign(assignments) => {
                    roots.extend(assignments.iter().map(|&it| (it, None)));
                }
                Member::Process(process) => stmts.push(process.body),
                _ => {}
            }
        }
        while let Some(stmt) = stmts.pop() {
            hir.stmt_children(stmt, |child| match child {
                Node::Stmt(stmt) => stmts.push(stmt),
                Node::Expr(expr) => roots.push((expr, None)),
            });
        }
        roots
    }

    fn check(files: &[PathBuf]) {
        let found: Vec<String> = (files.par_iter())
            .flat_map_iter(|path| disagreements(path))
            .collect();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn context_is_where_evaluation_takes_each_operand() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        check(&corpus::listed(&data, &["sv"]));
    }

    #[test]
    fn corpus_context_is_where_evaluation_takes_each_operand() {
        let Some(files) = corpus::files() else {
            return;
        };
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "sv"))
            .collect();
        check(&files);
    }
}

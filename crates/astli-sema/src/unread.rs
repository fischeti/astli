//! What `check` says of what sema does not read
//! ([D24](https://github.com/fischeti/astli/blob/main/docs/plan.md#4-decisions)):
//! each cause of an unknown once, at its root, and nothing derived from it.
//!
//! A region left opaque that holds code is a root wherever it stands, as
//! nothing in it is read. A construct sema does not type or evaluate, a
//! region that holds nothing, and a limit evaluation stops at are roots
//! only where something needs what they would give: the types a
//! conversion or an operator is checked by, and what decides a generate
//! construct. The rest of [`Reason`] is told elsewhere or is no gap: a
//! header not found is the expansion's error, a package two files declare
//! `declared-twice`, a parameter given no value `unset-parameter`, a name
//! nothing declares `undeclared-name`, an operand an operator does not
//! take its own error, and what only running decides is no constant to
//! begin with.

use astli_syntax::SyntaxKind;
use astli_text::Diagnostic;

use crate::bind::Bound;
use crate::built::Built;
use crate::conversions::{Conversion, ConversionKind};
use crate::design::{Design, FileId, SymbolRef};
use crate::diagnostics;
use crate::elab::{BodyId, ChildKind, Elaboration, Walked};
use crate::hir::*;
use crate::operations::{Operation, OperationKind};
use crate::resolve::Resolution;
use crate::unknown::Reason;

/// A root `check` tells here, as a [`Reason`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Root {
    /// A region that holds nothing: what the parser takes though an
    /// expression or a type is missing there, as in `()`.
    Region(FileId, OpaqueId),
    Construct(Construct),
    Limit,
}

impl Root {
    /// The root `reason` names, if it is one `check` tells here where it
    /// is needed. A region that holds code is told wherever it stands, by
    /// [`regions`].
    fn of(design: &Design, reason: Reason) -> Option<Root> {
        match reason {
            Reason::Opaque(file, opaque) => {
                let region = &design[file][opaque];
                let stands_in =
                    region.holds == Holds::Nothing && region.construct != Construct::Include;
                stands_in.then_some(Root::Region(file, opaque))
            }
            Reason::Unmodelled(construct) => Some(Root::Construct(construct)),
            Reason::Budget => Some(Root::Limit),
            _ => None,
        }
    }
}

/// Whether what stands in `scope` of `file` is built: `Some(true)` for
/// sure, `Some(false)` maybe, `None` never. With tops, a definition they
/// reach, a package and a file's top level are built, and a generate block
/// as they decide it; without, nothing is sure to be, and nor is a class's
/// contents, which sema reads at its defaults whatever the tops.
fn built_at(design: &Design, file: FileId, scope: ScopeId, built: Option<&Built>) -> Option<bool> {
    let Some(built) = built else {
        return Some(false);
    };
    let hir = &design[file];
    // Sema builds no class for a top: it reads each at its defaults.
    if hir.enclosing(scope, ScopeKind::Class).is_some() {
        return Some(false);
    }
    if let Some(block) = hir.enclosing(scope, ScopeKind::Generate) {
        return match crate::check::fate(design, file, block, Some(built)) {
            crate::check::Generated::Never => None,
            crate::check::Generated::Maybe => Some(false),
            _ => Some(true),
        };
    }
    let Some(definition) = hir.enclosing(scope, ScopeKind::Definition) else {
        return Some(true);
    };
    let Some(owner) = hir[definition].owner else {
        return Some(true);
    };
    let package = matches!(
        hir[owner].kind,
        SymbolKind::Definition {
            keyword: SyntaxKind::PACKAGE_KW,
            ..
        }
    );
    Some(
        package
            || built.reaches(SymbolRef {
                file,
                symbol: owner,
            }),
    )
}

/// Each region `file` leaves opaque that holds code: an error where the
/// tops build it, a warning where nothing says they do or in a class, and nothing in a
/// generate block they never build. A region the parser kept as written,
/// or a macro call the expansion could not expand, is their diagnostic's,
/// and an `` `include `` not followed the expansion's.
pub(crate) fn regions(design: &Design, file: FileId, built: Option<&Built>) -> Vec<Diagnostic> {
    let hir = &design[file];
    let mut found = Vec::new();
    for (_, region) in hir.opaques() {
        if region.holds != Holds::Code || region.construct == Construct::Include {
            continue;
        }
        let Some(error) = built_at(design, file, region.scope, built) else {
            continue;
        };
        let at = region.span;
        found.push(diagnostics::unread_region(
            &what(region.construct),
            at,
            error,
        ));
    }
    found
}

/// What `construct` is, for a message: `a tagged union`, the
/// operator `+:`, `checker`.
fn what(construct: Construct) -> String {
    let name = match construct {
        Construct::Syntax(kind) if kind.punctuation_text().is_some() => {
            let text = kind.punctuation_text().unwrap_or_default();
            return format!("the operator `{text}`");
        }
        Construct::Syntax(kind) if kind.is_keyword() => {
            let text = format!("{kind:?}").to_lowercase();
            let text = text.strip_suffix("_kw").unwrap_or(&text);
            return format!("`{text}`");
        }
        Construct::Syntax(SyntaxKind::MACRO_CALL) => return "a macro call".to_string(),
        construct => {
            let name = construct.to_string();
            match name.rsplit_once(' ') {
                Some((name, "stmt")) => format!("{name} statement"),
                Some((name, "expr")) => format!("{name} expression"),
                _ => name,
            }
        }
    };
    let article = match name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        true => "an",
        false => "a",
    };
    format!("{article} {name}")
}

/// Finds the roots of what is unknown where one body of what is built
/// needs it, and tells each.
///
/// A root is followed through values: a parameter's, a dimension's bound,
/// a select's. Where the body is built for sure it is an error, and
/// elsewhere a warning, as it is in a class: sema builds no class for a
/// top, but reads each at its defaults. A limit is told only where the
/// body is built: at a definition's
/// defaults, a value may be one no instance gives, which runs a loop no
/// instance does, while a construct sema does not model is one whatever
/// the parameters.
pub(crate) struct Roots<'a> {
    elaboration: &'a Elaboration,
    file: FileId,
    body: BodyId,
    walked: &'a Walked<'a>,
    /// Whether the body is built for sure: a limit is told.
    built: bool,
    /// Whether what is found where the walk stands is an error: the body
    /// is built for sure, and it is no class's.
    error: bool,
    /// What only `file` may tell, as a check of one file does: a root in
    /// another file is left to that file's.
    local: bool,
    pub(crate) found: Vec<(FileId, Diagnostic)>,
}

/// How a root is needed: by its type or by its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Type,
    Value,
}

impl<'a> Roots<'a> {
    pub(crate) fn new(
        elaboration: &'a Elaboration,
        file: FileId,
        body: BodyId,
        walked: &'a Walked<'a>,
        built: bool,
        local: bool,
    ) -> Roots<'a> {
        Roots {
            elaboration,
            file,
            body,
            walked,
            built,
            error: built,
            local,
            found: Vec::new(),
        }
    }

    fn design(&self) -> &'a Design {
        self.elaboration.design()
    }

    fn tell(&mut self, file: FileId, diagnostic: Diagnostic) {
        if !self.local || file == self.file {
            self.found.push((file, diagnostic));
        }
    }

    /// The roots of the types `conversion` converts between, which typing
    /// cannot check where one is unknown: what it checks, and no more.
    pub(crate) fn conversion(&mut self, conversion: &Conversion) {
        self.error = self.built && !conversion.in_class;
        let here = |symbol| SymbolRef {
            file: self.file,
            symbol,
        };
        match &conversion.kind {
            ConversionKind::Assign { op, lhs, rhs } => {
                self.typed(*lhs);
                // A compound assignment is checked only into an enum.
                if matches!(*op, SyntaxKind::EQ | SyntaxKind::LT_EQ) {
                    self.typed(*rhs);
                }
            }
            ConversionKind::Init { symbol, value } => {
                self.declared(self.body, here(*symbol));
                self.typed(*value);
            }
            ConversionKind::Default { parameter, value } => {
                self.declared(self.body, here(*parameter));
                self.typed(*value);
            }
            ConversionKind::Override {
                definition,
                body,
                parameter,
                value,
                ..
            } => {
                let parameter = SymbolRef {
                    file: definition.file,
                    symbol: *parameter,
                };
                self.declared(*body, parameter);
                self.typed(*value);
            }
            ConversionKind::Connection {
                definition,
                body,
                port,
                output,
                connection,
                ..
            } => {
                let port = SymbolRef {
                    file: definition.file,
                    symbol: *port,
                };
                let hir = &self.design()[self.file];
                match connection {
                    // A stream an output unpacks into takes any type.
                    Bound::Expr(connection)
                        if *output && matches!(hir[*connection].kind, ExprKind::Stream { .. }) => {}
                    Bound::Expr(connection) => {
                        self.declared(*body, port);
                        self.typed(*connection);
                    }
                    Bound::Name(Resolution::Declared(found), _) => {
                        self.declared(*body, port);
                        self.declared(self.body, *found);
                    }
                    Bound::Name(..) => self.declared(*body, port),
                }
            }
            ConversionKind::Argument {
                subroutine,
                formal,
                value,
            } => {
                let formal = SymbolRef {
                    file: subroutine.file,
                    symbol: *formal,
                };
                self.declared(self.body, formal);
                self.typed(*value);
            }
            ConversionKind::Return { function, value } => {
                self.declared(self.body, here(*function));
                self.typed(*value);
            }
            // A comparison is no conversion, and typing checks none.
            ConversionKind::Compare { .. } => {}
        }
    }

    /// The roots of the types of `operation`'s operands, which typing
    /// cannot check where one is unknown.
    pub(crate) fn operation(&mut self, operation: &Operation) {
        self.error = self.built && !operation.in_class;
        match operation.kind {
            OperationKind::Binary { lhs, rhs, .. } => {
                self.typed(lhs);
                self.typed(rhs);
            }
            OperationKind::Unary { operand, .. } => self.typed(operand),
            OperationKind::Select { base, index, .. } => {
                self.typed(base);
                self.typed(index);
            }
            OperationKind::Edge { expr, .. } => self.typed(expr),
            OperationKind::Conditional { .. } | OperationKind::EnumMember(_) => {}
        }
    }

    /// The roots of what leaves each generate construct of the body
    /// undecided.
    pub(crate) fn undecided(&mut self) {
        self.error = self.built;
        for child in self.elaboration.children(self.body).iter() {
            let ChildKind::Undecided { reason, at, .. } = &child.kind else {
                continue;
            };
            let Some(root) = Root::of(self.design(), *reason) else {
                continue;
            };
            match (root, at) {
                (Root::Region(file, opaque), _) => self.region(file, opaque),
                (_, Some((body, expr))) => {
                    let (file, _) = self.elaboration.scope(*body);
                    self.descend(file, *body, *expr, *reason, root, Need::Value);
                }
                (_, None) => {}
            }
        }
    }

    /// The root of `expr`'s type, if it is unknown for one `check` tells.
    fn typed(&mut self, expr: ExprId) {
        let Some(reason) = self.walked.expr_type(expr).reason() else {
            return;
        };
        match Root::of(self.design(), reason) {
            Some(Root::Region(file, opaque)) => self.region(file, opaque),
            None => {}
            Some(root) => self.descend(self.file, self.body, expr, reason, root, Need::Type),
        }
    }

    /// The root of the type `at` is declared with, as `body` builds it, if
    /// it is unknown for one `check` tells.
    fn declared(&mut self, body: BodyId, at: SymbolRef) {
        let Some(reason) = self.elaboration.symbol_type(body, at).reason() else {
            return;
        };
        match Root::of(self.design(), reason) {
            Some(Root::Region(file, opaque)) => self.region(file, opaque),
            None => {}
            Some(root) => self.declaration(body, at, reason, root),
        }
    }

    /// Whether a root standing in `scope` of `file` is an error: where the
    /// walk stands it is, and the root is in no class.
    fn error_in(&self, file: FileId, scope: ScopeId) -> bool {
        let hir = &self.design()[file];
        self.error && hir.enclosing(scope, ScopeKind::Class).is_none()
    }

    /// [`Self::error_in`] for what stands in `body`.
    fn error_in_body(&self, body: BodyId) -> bool {
        let (file, scope) = self.elaboration.scope(body);
        self.error_in(file, scope)
    }

    fn region(&mut self, file: FileId, opaque: OpaqueId) {
        let region = &self.design()[file][opaque];
        let what = what(region.construct);
        let error = self.error_in(file, region.scope);
        let diagnostic = diagnostics::untyped_region(&what, region.span, error);
        self.tell(file, diagnostic);
    }

    /// Where `root`, the reason `reason` of what `expr` gives in `body` of
    /// `file` as `need` asks, arises: the deepest of its operands that
    /// gives the same, where that is the construct; the declaration a name
    /// reads, or the value a parameter takes. A type that a value decides,
    /// as a select's width, is followed into the value.
    fn descend(
        &mut self,
        mut file: FileId,
        mut body: BodyId,
        mut expr: ExprId,
        reason: Reason,
        root: Root,
        mut need: Need,
    ) {
        let Root::Construct(construct) = root else {
            // A limit is met evaluating.
            return self.descend_values(file, body, expr, reason, root);
        };
        // A parameter's value may take another's, so the hops are few.
        for _ in 0..16 {
            expr = self.deepest(file, body, expr, reason, need);
            let design = self.design();
            let hir = &design[file];
            if self.stands(file, expr, construct) {
                let named = self.named(file, expr, root);
                let at = hir[expr].span;
                let diagnostic = match need {
                    Need::Type => diagnostics::untyped(&named, at, self.error_in_body(body)),
                    Need::Value => diagnostics::unevaluated(&named, at, self.error_in_body(body)),
                };
                return self.tell(file, diagnostic);
            }
            // What a `let` stands for, whose type is its expression's.
            if need == Need::Type
                && let Some(expanded) = self.elaboration.expanded(body, expr)
            {
                (body, expr) = expanded;
                (file, _) = self.elaboration.scope(body);
                continue;
            }
            // An element of an array of what sema does not type, whose
            // array type is known as far as its dimensions go.
            if need == Need::Type {
                expr = array(hir, expr);
            }
            let named = matches!(
                hir[expr].kind,
                ExprKind::Name(_) | ExprKind::Scoped { .. } | ExprKind::Member { .. }
            );
            match design.names(file).expr(expr).filter(|_| named) {
                Some(Resolution::Declared(at)) if need == Need::Type => {
                    return self.declaration(body, at, reason, root);
                }
                // A parameter's value is written where it is given; a pattern
                // has none by itself, only as the parameter's type.
                Some(Resolution::Declared(at)) => match self.elaboration.value_source(body, at) {
                    Some((from, value))
                        if self.elaboration.eval(from, value).reason() == Some(reason)
                            || self.is_pattern(from, value) =>
                    {
                        (file, _) = self.elaboration.scope(from);
                        (body, expr) = (from, value);
                    }
                    _ => return,
                },
                // What sema does not evaluate, as a hierarchical name.
                Some(_) | None if need == Need::Value => return,
                // A type its operands' values decide: a select's width, a
                // replication's count, a cast's.
                _ => match self.operand_valued(file, body, expr, reason) {
                    Some(operand) => (expr, need) = (operand, Need::Value),
                    None => return,
                },
            }
        }
    }

    /// [`Self::descend`] for a limit, which only evaluating meets: the
    /// deepest operand whose value meets it, through the parameters it
    /// reads.
    fn descend_values(
        &mut self,
        mut file: FileId,
        mut body: BodyId,
        mut expr: ExprId,
        reason: Reason,
        root: Root,
    ) {
        if !self.built {
            return;
        }
        for _ in 0..16 {
            expr = self.deepest(file, body, expr, reason, Need::Value);
            let design = self.design();
            let hir = &design[file];
            let named = matches!(
                hir[expr].kind,
                ExprKind::Name(_) | ExprKind::Scoped { .. } | ExprKind::Member { .. }
            );
            if let Some(Resolution::Declared(at)) = design.names(file).expr(expr).filter(|_| named)
                && let Some((from, value)) = self.elaboration.value_source(body, at)
                && self.elaboration.eval(from, value).reason() == Some(reason)
            {
                (file, _) = self.elaboration.scope(from);
                (body, expr) = (from, value);
                continue;
            }
            let named = self.named(file, expr, root);
            let error = self.error_in_body(body);
            let diagnostic = diagnostics::unevaluated(&named, hir[expr].span, error);
            return self.tell(file, diagnostic);
        }
    }

    /// The deepest operand of `expr`, in `body` of `file`, whose type or
    /// value, as `need` asks, is unknown for `reason`, each the first of
    /// its operands that is; `expr` if none of them is.
    fn deepest(
        &self,
        file: FileId,
        body: BodyId,
        mut expr: ExprId,
        reason: Reason,
        need: Need,
    ) -> ExprId {
        let hir = &self.design()[file];
        loop {
            let mut next = None;
            // A call's callee names what is called, which has no value.
            let callee = match hir[expr].kind {
                ExprKind::Call { callee, .. } => Some(callee),
                _ => None,
            };
            hir.expr_children(expr, |node| {
                if let Node::Expr(child) = node
                    && Some(child) != callee
                    && next.is_none()
                    && self.reason_of(body, child, need) == Some(reason)
                {
                    next = Some(child);
                }
            });
            match next {
                Some(child) => expr = child,
                None => return expr,
            }
        }
    }

    /// [`stands_for`], or a method called without parentheses, which only
    /// what the name declares tells from a member.
    fn stands(&self, file: FileId, expr: ExprId, construct: Construct) -> bool {
        let hir = &self.design()[file];
        match hir[expr].kind {
            ExprKind::Member { .. } if construct == Construct::Method => {
                let found = self.design().names(file).expr(expr);
                !matches!(found, Some(Resolution::Declared(_)))
            }
            // A `let` used without arguments.
            ExprKind::Name(_) | ExprKind::Scoped { .. }
                if construct == Construct::Syntax(SyntaxKind::LET_DECL) =>
            {
                matches!(self.design().names(file).expr(expr), Some(Resolution::Declared(at))
                    if matches!(self.design().symbol(at).kind, SymbolKind::Let { .. }))
            }
            _ => stands_for(hir, expr, construct),
        }
    }

    /// Why `expr`'s type or value, as `need` asks, is unknown in `body`.
    fn reason_of(&self, body: BodyId, expr: ExprId, need: Need) -> Option<Reason> {
        match need {
            Need::Type if body == self.body => self.walked.expr_type(expr).reason(),
            Need::Type => self.elaboration.expr_type(body, expr).reason(),
            Need::Value => self.elaboration.eval(body, expr).reason(),
        }
    }

    fn is_pattern(&self, body: BodyId, expr: ExprId) -> bool {
        let (file, _) = self.elaboration.scope(body);
        matches!(
            self.design()[file][expr].kind,
            ExprKind::Pattern { ty: None, .. }
        )
    }

    /// The first operand of `expr` whose value is unknown for `reason`.
    fn operand_valued(
        &self,
        file: FileId,
        body: BodyId,
        expr: ExprId,
        reason: Reason,
    ) -> Option<ExprId> {
        let hir = &self.design()[file];
        let mut found = None;
        hir.expr_children(expr, |node| {
            if let Node::Expr(child) = node
                && found.is_none()
                && self.reason_of(body, child, Need::Value) == Some(reason)
            {
                found = Some(child);
            }
        });
        found
    }

    /// `root`, the reason `reason` the type of `at` is unknown in `body`:
    /// the type it is declared with, where that is the construct sema does
    /// not type, a bound of one of its dimensions, the typedef it names, or
    /// the expression it takes its type from.
    /// A limit no bound meets is the type's own, too wide.
    fn declaration(&mut self, body: BodyId, at: SymbolRef, reason: Reason, root: Root) {
        self.declared_as(body, at, reason, root, 0);
    }

    fn declared_as(&mut self, body: BodyId, at: SymbolRef, reason: Reason, root: Root, depth: u32) {
        let name = &self.design().symbol(at).name;
        let error = self.error_in(at.file, self.design().symbol(at).scope);
        let hir = &self.design()[at.file];
        // Whether `body` is where the declaration's expressions are
        // evaluated.
        let (file, scope) = self.elaboration.scope(body);
        let symbol_scope = self.design().symbol(at).scope;
        let home = file == at.file
            && (std::iter::successors(Some(symbol_scope), |&it| hir[it].parent))
                .any(|it| it == scope);
        // A type taken from an expression's is that expression's to tell: a
        // `foreach` variable's its array's, so that the loop adds no root.
        if home
            && let Some(ty) = declared_type(hir, at.symbol)
            && let TypeKind::Index { array: from, .. }
            | TypeKind::Matched { value: from, .. }
            | TypeKind::TypeOf(from) = ty.kind
            && self.reason_of(body, from, Need::Type) == Some(reason)
        {
            return self.descend(at.file, body, from, reason, root, Need::Type);
        }
        if let Root::Construct(construct @ (Construct::Interface | Construct::Union)) = root {
            let diagnostic =
                diagnostics::declared_untyped(&name.text, &what(construct), name.span, error);
            return self.tell(at.file, diagnostic);
        }
        if !home {
            return;
        }
        for bound in bounds(hir, at.symbol) {
            if self.elaboration.eval(body, bound).reason() == Some(reason) {
                return self.descend(at.file, body, bound, reason, root, Need::Value);
            }
        }
        // A typedef's type is the typedef's to tell, and a chain of them is
        // short.
        if let Some(TypeKind::Named(named)) = declared_type(hir, at.symbol).map(|it| &it.kind)
            && depth < 8
            && let Some(Resolution::Declared(typedef)) = self.design().names(at.file).expr(*named)
            && matches!(self.design().symbol(typedef).kind, SymbolKind::Typedef(_))
            && self.elaboration.symbol_type(body, typedef).reason() == Some(reason)
        {
            return self.declared_as(body, typedef, reason, root, depth + 1);
        }
        if root == Root::Limit && self.built {
            let diagnostic = diagnostics::declared_past_limit(&name.text, name.span, error);
            self.tell(at.file, diagnostic);
        }
    }

    /// What `root` is where `expr` of `file` stands: the construct, the
    /// method or the system function called, or a limit.
    fn named(&self, file: FileId, expr: ExprId, root: Root) -> Named {
        let hir = &self.design()[file];
        let callee = match &hir[expr].kind {
            ExprKind::Call { callee, .. } => match &hir[*callee].kind {
                ExprKind::System(name) => Some(name.to_string()),
                ExprKind::Name(name) => Some(name.to_string()),
                ExprKind::Member { name, .. } | ExprKind::Scoped { name, .. } => {
                    Some(name.text.to_string())
                }
                _ => None,
            },
            ExprKind::With { base, .. } => hir.method(*base).map(|(_, name)| name.to_string()),
            ExprKind::Member { name, .. } => Some(name.text.to_string()),
            _ => None,
        };
        match root {
            Root::Construct(construct) => Named::Construct(what(construct), callee),
            _ => Named::Limit,
        }
    }
}

/// Whether `expr` of `hir` is `construct` itself, where sema leaves its
/// type or value unknown: a stream it gives no value, a call of what sema
/// does not run. A constructor is none, whose type is what it is given
/// to, and nor is `$`, a queue's last index.
fn stands_for(hir: &Hir, expr: ExprId, construct: Construct) -> bool {
    let constructor = |callee: ExprId| match &hir[callee].kind {
        ExprKind::Keyword(SyntaxKind::NEW_KW) => true,
        ExprKind::Name(name) => &**name == "new",
        ExprKind::Member { name, .. } | ExprKind::Scoped { name, .. } => &*name.text == "new",
        _ => false,
    };
    match (construct, &hir[expr].kind) {
        (_, ExprKind::Call { callee, .. }) if constructor(*callee) => false,
        (_, ExprKind::Keyword(SyntaxKind::NEW_KW | SyntaxKind::DOLLAR)) => false,
        (Construct::Stream, ExprKind::Stream { .. })
        | (Construct::Tagged, ExprKind::Tagged { .. })
        | (Construct::ToleranceRange, ExprKind::Range { .. })
        | (Construct::Union, ExprKind::Pattern { .. })
        | (Construct::AssociativeArray, ExprKind::Pattern { .. } | ExprKind::Call { .. })
        | (Construct::Method, ExprKind::With { .. } | ExprKind::Call { .. })
        | (Construct::Statement, ExprKind::Call { .. })
        | (Construct::Syntax(SyntaxKind::LET_DECL), ExprKind::Call { .. })
        | (Construct::Syntax(SyntaxKind::TERNARY_EXPR), ExprKind::Conditional { .. })
        | (Construct::Syntax(SyntaxKind::INDEX_EXPR), ExprKind::Select { .. }) => true,
        (Construct::SystemFunction | Construct::FormatSpecifier, ExprKind::Call { callee, .. }) => {
            matches!(hir[*callee].kind, ExprKind::System(_))
        }
        (Construct::Syntax(kind), ExprKind::Keyword(keyword)) => kind == *keyword,
        (
            Construct::Syntax(kind),
            ExprKind::Unary { op, .. } | ExprKind::Binary { op, .. } | ExprKind::Postfix { op, .. },
        ) => kind == *op,
        _ => false,
    }
}

/// The array `expr` of `hir` selects an element of, through each select,
/// or `expr` if it selects none.
fn array(hir: &Hir, mut expr: ExprId) -> ExprId {
    while let ExprKind::Select {
        base, range: None, ..
    } = hir[expr].kind
    {
        expr = base;
    }
    expr
}

/// The type `symbol` of `hir` is declared with, if it is one that has a
/// type written.
fn declared_type(hir: &Hir, symbol: SymbolId) -> Option<&Type> {
    match &hir[symbol].kind {
        SymbolKind::Port(Port { ty, .. })
        | SymbolKind::Parameter(Parameter { ty, .. })
        | SymbolKind::Net(Data { ty, .. })
        | SymbolKind::Variable(Data { ty, .. })
        | SymbolKind::Typedef(ty) => Some(ty),
        _ => None,
    }
}

/// The bounds of the dimensions `symbol` of `hir` is declared with.
fn bounds(hir: &Hir, symbol: SymbolId) -> Vec<ExprId> {
    let Some(ty) = declared_type(hir, symbol) else {
        return Vec::new();
    };
    (ty.dims.iter())
        .flat_map(|dim| match *dim {
            Dim::Range(left, right) => vec![left, right],
            Dim::Single(size) => vec![size],
            Dim::Empty | Dim::Wildcard => Vec::new(),
        })
        .collect()
}

/// A root where an expression stands, for a message.
pub(crate) enum Named {
    /// What the construct is, and the subroutine called, where it is a
    /// call.
    Construct(String, Option<String>),
    Limit,
}

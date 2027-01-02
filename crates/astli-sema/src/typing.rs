//! What typing rejects: a value given where its type does not convert to
//! the type it is given to, and an operator given an operand it does not
//! take.
//!
//! What the tops build is checked in each body with its parameters, so a
//! port has the type its instance gives it. A definition no top reaches is
//! checked as its parameters' defaults build it, each generate block in its
//! own body; since it may be built with other parameters, what it finds is
//! a warning. A package and a file's top level, and each class and function
//! they declare, have one body, and are checked in it.
//!
//! What sema cannot type is silent, and so is what takes its type from
//! where it stands: an untyped pattern, a concatenation assigned to an
//! unpacked array, a fill given to anything but an enum.

use astli_syntax::SyntaxKind::{self, *};
use astli_text::{Diagnostic, Severity, Span};
use rustc_hash::FxHashSet;

use crate::bind::Bound;
use crate::built::Built;
use crate::conversions::{Conversion, ConversionKind};
use crate::design::{FileId, SymbolRef};
use crate::diagnostics;
use crate::elab::{BodyId, ChildKind, Elaboration, Walked};
use crate::hir::*;
use crate::resolve::Resolution;
use crate::typed::{self, Connected, TypedBody};
use crate::types::{Packed, Shape, Ty};
use crate::unread::Roots;
use crate::value::Value;

/// What is mistyped in what `built` builds, once however many bodies
/// build it: as warnings at `defaults`, where `built` holds definitions at
/// their parameters' defaults, which may not be the values they are built
/// with. With it, the root of each type that leaves a check undone, and of
/// what leaves a generate construct undecided ([`unread`]): an error where
/// the tops build it, so only with `tops` and not at `defaults`.
pub(crate) fn built(
    built: &Built,
    elaboration: &Elaboration,
    defaults: bool,
    tops: bool,
) -> Vec<(FileId, Diagnostic)> {
    let walked = TypedBody::each(elaboration, built, |typed, walked| {
        let frame = &built.frames()[typed.frame()];
        let mut walk = Walk::new(elaboration, frame.file, frame.body, walked, defaults);
        let error = tops && !defaults;
        // A check of one file tells what is in it; what the tops build is
        // told file by file.
        let local = !tops || defaults;
        let mut roots = Roots::new(elaboration, frame.file, frame.body, walked, error, local);
        typed.conversions(|conversion| {
            roots.conversion(&typed, &conversion);
            walk.conversion(&typed, conversion);
        });
        roots.operands(&typed);
        walk.operands(&typed);
        walk.enums(typed.members());
        roots.undecided();
        walk.interfaces();
        let roots = roots.found.into_iter().map(|(file, it)| (file, None, it));
        let found = walk
            .found
            .into_iter()
            .map(|(port, it)| (frame.file, port, it));
        found.chain(roots).collect::<Vec<_>>()
    });
    let mut found = Vec::new();
    let mut seen = FxHashSet::default();
    for walked in walked {
        for (file, port, diagnostic) in walked {
            if seen.insert((file, diagnostic.at, diagnostic.code, port)) {
                found.push((file, diagnostic));
            }
        }
    }
    found
}

/// What is mistyped in `file` outside what the tops build: its top level,
/// each package, and, as warnings, each definition no top reaches, at its defaults. With
/// it, the roots of what leaves a check undone there, errors in the
/// top level or a package only where there are `tops`.
pub(crate) fn at_defaults(
    elaboration: &Elaboration,
    file: FileId,
    reached: impl Fn(SymbolId) -> bool,
    tops: bool,
) -> Vec<Diagnostic> {
    let hir = &elaboration.design()[file];
    let mut packages = Vec::new();
    let mut unreached = Vec::new();
    for member in &hir[hir.root()].members {
        let Member::Declare(symbol) = member else {
            continue;
        };
        let SymbolKind::Definition { keyword, .. } = &hir[*symbol].kind else {
            continue;
        };
        let definition = SymbolRef {
            file,
            symbol: *symbol,
        };
        if *keyword == PACKAGE_KW {
            packages.push(definition);
        } else if !reached(*symbol) {
            unreached.push(definition);
        }
    }
    let top_level = built(
        &Built::top_level(elaboration, file),
        elaboration,
        false,
        tops,
    );
    let packages = built(
        &Built::at_defaults(elaboration, &packages),
        elaboration,
        false,
        tops,
    );
    let unreached = built(
        &Built::at_defaults(elaboration, &unreached),
        elaboration,
        true,
        tops,
    );
    (top_level.into_iter().chain(packages).chain(unreached))
        .filter(|(at, _)| *at == file)
        .map(|(_, diagnostic)| diagnostic)
        .collect()
}

/// Where a value is given: what the message says it is given to.
enum Target<'a> {
    Assign,
    /// By a compound assignment, `+=` or another.
    Compound,
    /// A parameter's default, or an override of it.
    Parameter {
        name: &'a str,
    },
    /// An input's connection, or an output's port.
    Port {
        name: &'a str,
        definition: &'a str,
        output: bool,
    },
    Argument {
        name: &'a str,
        function: &'a str,
    },
    Return,
}

struct Walk<'a> {
    elaboration: &'a Elaboration,
    file: FileId,
    body: BodyId,
    walked: &'a Walked<'a>,
    /// At a definition's defaults, where what is found is a warning.
    defaults: bool,
    /// Each found, with the port of a `.*` connection, as each port it
    /// connects is reported where the `.*` is written.
    found: Vec<(Option<SymbolId>, Diagnostic)>,
}

impl<'a> Walk<'a> {
    fn new(
        elaboration: &'a Elaboration,
        file: FileId,
        body: BodyId,
        walked: &'a Walked<'a>,
        defaults: bool,
    ) -> Self {
        Walk {
            elaboration,
            file,
            body,
            walked,
            defaults,
            found: Vec::new(),
        }
    }

    fn hir(&self) -> &'a Hir {
        &self.elaboration.design()[self.file]
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.report_for(None, diagnostic);
    }

    fn report_for(&mut self, port: Option<SymbolId>, mut diagnostic: Diagnostic) {
        if self.defaults {
            diagnostic.severity = Severity::Warning;
        }
        self.found.push((port, diagnostic));
    }

    /// Checks the operands of each operator, select and edge in `body`.
    fn operands(&mut self, body: &TypedBody) {
        for event in body.events() {
            if let Some(edge) = event.edge {
                self.edge(edge, &body[event.expr]);
            }
        }
        // Each before its operands, the order two found at one place are
        // told in.
        for (_, expr) in body.exprs().rev().filter(|(_, it)| !it.stands.beside) {
            if let Ty::Class(ty) = &expr.ty
                && self.hir().constructs(expr.hir).is_some()
            {
                let class = self.elaboration.design().symbol(ty.class);
                if let SymbolKind::Class(Class {
                    qualifier: Some(qualifier),
                    ..
                }) = class.kind
                {
                    let at = self.hir()[expr.hir].span;
                    self.report(diagnostics::abstract_object(&ty.name, qualifier, at));
                }
            }
            match expr.kind {
                typed::ExprKind::Binary { op, lhs, rhs } => self.binary(op, &body[lhs], &body[rhs]),
                typed::ExprKind::Unary { op, operand } => {
                    self.unary(op, &body[operand], self.hir()[expr.hir].span)
                }
                typed::ExprKind::Select { base, index, range } => {
                    let range = range.map(|(op, end)| (op, &body[end]));
                    self.select(&body[base], &body[index], range, expr.stands.unevaluated)
                }
                _ => {}
            }
        }
    }

    /// Checks each enum `members` and the classes among them declare.
    fn enums(&mut self, members: &[typed::Member]) {
        for member in members {
            match member {
                typed::Member::Declare {
                    symbol,
                    ty: Some(ty),
                    ..
                } => self.enumerated(*symbol, ty),
                typed::Member::Class { members, .. } => self.enums(members),
                _ => {}
            }
        }
    }

    /// Whether `expr`, written in `file`, is text: a string literal, a
    /// concatenation, replication or choice of them, or a parameter with no
    /// type of its own whose value is text.
    fn textual(&self, file: FileId, expr: ExprId) -> bool {
        self.text(file, expr, 0)
    }

    /// [`Self::textual`], `hops` parameters away from where it started, a
    /// few of which stop a cycle.
    fn text(&self, file: FileId, expr: ExprId, hops: u8) -> bool {
        let design = self.elaboration.design();
        let hir = &design[file];
        match &hir[expr].kind {
            ExprKind::Literal { .. } => hir[expr].kind.is_string(),
            ExprKind::Concat(parts) => parts.iter().all(|&part| self.text(file, part, hops)),
            ExprKind::Replication { concat, .. } => self.text(file, *concat, hops),
            ExprKind::Conditional {
                then_value,
                else_value,
                ..
            } => self.text(file, *then_value, hops) && self.text(file, *else_value, hops),
            ExprKind::Name(_) => match design.names(file).expr(expr) {
                Some(Resolution::Declared(at)) => self.named_text(at, hops),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether `at` is a parameter with no type of its own whose value is
    /// text.
    fn named_text(&self, at: SymbolRef, hops: u8) -> bool {
        match &self.elaboration.design().symbol(at).kind {
            SymbolKind::Parameter(Parameter {
                is_type: false,
                ty:
                    Type {
                        kind: TypeKind::Implicit { .. },
                        packed: 0,
                        ..
                    },
                value: Some(value),
                ..
            }) => hops < 8 && self.text(at.file, *value, hops + 1),
            _ => false,
        }
    }

    /// An enum assigned by a compound assignment, `state += 1`, which gives
    /// it the integer its operator computes.
    fn compound(&mut self, target: &Ty, rhs: &typed::Expr) {
        let Ty::Packed(Packed {
            shape: Shape::Enum(_),
            ..
        }) = target
        else {
            return;
        };
        // The operator computes in the enum's base type and the other
        // operand's.
        let source = match &rhs.own {
            Ty::Packed(Packed {
                shape: Shape::Enum(other),
                ..
            }) => Ty::Packed(other.base.clone()),
            Ty::Unknown(_) => return,
            other => other.clone(),
        };
        let reason = "a compound assignment computes an integer, which an enum takes only cast";
        let at = self.hir()[rhs.hir].span;
        self.report(incompatible(reason, &source, target, Target::Compound, at));
    }

    /// The members of the enum `ty`, if `symbol` is the first of them: what
    /// each is given, and that no two have one value.
    fn enumerated(&mut self, symbol: SymbolId, ty: &Ty) {
        let Ty::Packed(Packed {
            shape: Shape::Enum(ty),
            ..
        }) = ty
        else {
            return;
        };
        let first = SymbolRef {
            file: self.file,
            symbol,
        };
        if ty.members.first() != Some(&first) {
            return;
        }
        let hir = self.hir();
        let base = &ty.base;
        let mut seen: Vec<(Value, SymbolId)> = Vec::new();
        let mut unknown_before: Option<SymbolId> = None;
        for member in &ty.members {
            if member.file != self.file {
                return;
            }
            let SymbolKind::EnumMember { value, .. } = hir[member.symbol].kind else {
                continue;
            };
            let name = &hir[member.symbol].name;
            // A value reported already is not compared with the others.
            let mut reported = false;
            match value {
                Some(value) => {
                    if let ExprKind::Literal {
                        size: Some(width), ..
                    } = hir[value].kind
                        && width != base.width
                    {
                        let message = format!(
                            "`{}` is given a {width}-bit literal, but its enum is {} bits wide",
                            name.text, base.width
                        );
                        self.report(diagnostics::invalid_enum_value(message, hir[value].span));
                        reported = true;
                    }
                    let written = self.walked.eval(value);
                    if !base.four_state && unknown(&written) {
                        let message = format!(
                            "`{}` is given an `x` or `z`, which a 2-state enum cannot hold",
                            name.text
                        );
                        self.report(diagnostics::invalid_enum_value(message, hir[value].span));
                        reported = true;
                    }
                }
                None => {
                    if let Some(before) = unknown_before {
                        let message = format!(
                            "`{}` has no value, and `{}` before it has an `x` or `z` to count on from",
                            name.text, hir[before].name.text
                        );
                        self.report(diagnostics::invalid_enum_value(message, name.span));
                        reported = true;
                    }
                }
            }
            if reported {
                unknown_before = None;
                continue;
            }
            let held = self.elaboration.value(self.body, member.symbol);
            unknown_before = unknown(&held).then_some(member.symbol);
            if let Value::Bits(bits) = &held
                && !bits.has_unknown()
            {
                if let Some((_, other)) = seen.iter().find(|(it, _)| *it == held) {
                    let message = format!(
                        "`{}` has the value `{}` has, {held}",
                        name.text, hir[*other].name.text
                    );
                    self.report(diagnostics::invalid_enum_value(message, name.span));
                } else {
                    seen.push((held, member.symbol));
                }
            }
        }
    }

    /// Reports a value given in `body` where its type does not convert to
    /// the type it is given to. A comparison is no conversion.
    fn conversion(&mut self, body: &TypedBody, conversion: Conversion) {
        let design = self.elaboration.design();
        let hir = self.hir();
        match conversion.kind {
            // A stream unpacks the bits of whatever it is given into its
            // operands, whatever their types, but needs as many as it has.
            ConversionKind::Assign { lhs, rhs, .. }
                if matches!(body[lhs].kind, typed::ExprKind::Stream { .. }) =>
            {
                let (stream, given) = (&body[lhs].own, &body[rhs]);
                if let (Some(needed), Some(bits)) = (stream.width(), given.own.bits())
                    && bits < u64::from(needed)
                {
                    let reason = "a stream unpacks only what is as wide as it, or wider";
                    let at = hir[given.hir].span;
                    self.report(incompatible(reason, &given.own, stream, Target::Assign, at));
                }
            }
            ConversionKind::Assign { op, lhs, rhs } => {
                let target = &body[lhs].own;
                match op {
                    EQ | LT_EQ => self.convert(target, &body[rhs], Target::Assign),
                    _ => self.compound(target, &body[rhs]),
                }
            }
            ConversionKind::Init { data, value } => {
                self.convert(&data.ty, &body[value], Target::Assign);
            }
            ConversionKind::Default { parameter, value } => {
                let name = &hir[parameter.symbol].name.text;
                self.convert(&parameter.ty, &body[value], Target::Parameter { name });
            }
            ConversionKind::Override {
                instance,
                parameter,
                value,
            } => {
                let target = self.elaboration.type_of(instance.body, parameter);
                let name = &design[instance.definition.file][parameter].name.text;
                self.convert(&target, &body[value], Target::Parameter { name });
            }
            // An input's connection converts to the port's type, and the
            // port's type to an output's connection.
            ConversionKind::Connection {
                instance,
                connection,
                output,
            } => {
                let ty = &connection.ty;
                let target = Target::Port {
                    name: &design[instance.definition.file][connection.port].name.text,
                    definition: &design.symbol(instance.definition).name.text,
                    output,
                };
                match connection.value {
                    Connected::Expr(value) if !output => self.convert(ty, &body[value], target),
                    Connected::Expr(value) => {
                        let into = &body[value];
                        if let typed::ExprKind::Stream { .. } = into.kind {
                            return;
                        }
                        if let Some(reason) = mismatch(&into.own, ty, None, false, hir) {
                            let at = hir[into.hir].span;
                            self.report(incompatible(reason, ty, &into.own, target, at));
                        }
                    }
                    // A `.*` connects the declaration of the port's name
                    // where the instance stands.
                    Connected::Wildcard {
                        place: Some(place),
                        span,
                    } => {
                        let found = place.symbol();
                        let named = self.elaboration.symbol_type(self.body, found);
                        let (from, into, text) = match output {
                            false => (&named, ty, self.named_text(found, 0)),
                            true => (ty, &named, false),
                        };
                        if let Some(reason) = mismatch(into, from, None, text, hir) {
                            let found = incompatible(reason, from, into, target, span);
                            self.report_for(Some(connection.port), found);
                        }
                    }
                    Connected::Wildcard { place: None, .. } | Connected::Nothing => {}
                }
            }
            ConversionKind::Argument {
                subroutine,
                formal,
                value,
            } => {
                let target = self.elaboration.symbol_type(self.body, formal);
                let to = Target::Argument {
                    name: &design.symbol(formal).name.text,
                    function: &design.symbol(subroutine).name.text,
                };
                self.convert(&target, &body[value], to);
            }
            ConversionKind::Return { function, value } => {
                if let Some(target) = &function.returns {
                    self.convert(target, &body[value], Target::Return);
                }
            }
            ConversionKind::Compare { .. } => {}
        }
    }

    /// Checks what each instance the body holds connects to an interface
    /// port.
    fn interfaces(&mut self) {
        for child in self.elaboration.children(self.body).iter() {
            // What a `bind` adds is written in the scope of another body.
            if let ChildKind::Instance {
                symbol, definition, ..
            } = child.kind
                && symbol.file == self.file
            {
                for (port, connection) in self.elaboration.interface_connections(symbol) {
                    self.interface_connection(definition, port, connection);
                }
            }
        }
    }

    /// Reports what is connected to the interface port `port` of
    /// `definition` where it is no instance of the interface the port names,
    /// nor a port of one. Its parameters may be any, as the port has those
    /// of what it is connected to.
    fn interface_connection(&mut self, definition: SymbolRef, port: SymbolId, connection: Bound) {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        // At its definition's defaults, the port is the interface it names.
        let Some(defaults) = elaboration.body(definition) else {
            return;
        };
        let mut target = elaboration.type_of(defaults, port);
        let (mut source, at, symbol) = match connection {
            Bound::Expr(expr) => (self.walked.expr_type(expr), self.hir()[expr].span, None),
            Bound::Name(Resolution::Declared(found), at) => {
                (elaboration.symbol_type(self.body, found), at, Some(port))
            }
            Bound::Name(..) => return,
        };
        // An array is matched element by element.
        for ty in [&mut target, &mut source] {
            while let Ty::Array(array) = ty {
                *ty = array.element.clone();
            }
        }
        let Ty::Interface(wanted) = &target else {
            return;
        };
        let reason = match &source {
            Ty::Unknown(_) => return,
            Ty::Interface(given) if given.is_virtual => {
                "an interface port takes an instance, not a virtual interface, a variable"
            }
            Ty::Interface(given) if given.definition != wanted.definition => {
                "an interface port takes only an instance of the interface it names"
            }
            Ty::Interface(given)
                if given.modport.is_some()
                    && wanted.modport.is_some()
                    && given.modport != wanted.modport =>
            {
                "a port that names a modport takes no other one"
            }
            Ty::Interface(_) => return,
            _ => "an interface port takes only an instance of the interface it names",
        };
        let to = Target::Port {
            name: &design[definition.file][port].name.text,
            definition: &design.symbol(definition).name.text,
            output: false,
        };
        self.report_for(symbol, incompatible(reason, &source, &target, to, at));
    }

    /// Reports `source` where its type does not convert to `target`.
    fn convert(&mut self, target: &Ty, source: &typed::Expr, to: Target) {
        let (source, ty) = (source.hir, &source.own);
        let hir = self.hir();
        let text = self.textual(self.file, source);
        let reason = mismatch(target, ty, Some(source), text, hir);
        if let Some(reason) = reason.or_else(|| self.unrelated(target, ty)) {
            self.report(incompatible(reason, ty, target, to, hir[source].span));
        } else if let Some((items, wanted, target, at)) = pattern_count(hir, target, source) {
            self.report(diagnostics::pattern_count(items, wanted, &target, at));
        } else if let ExprKind::Stream { .. } = hir[source].kind
            && let (Ty::Packed(into), Ty::Packed(stream)) = (target, ty)
            && stream.width > into.width
        {
            let reason = "a stream unpacks only into what is as wide as it, or wider";
            self.report(incompatible(reason, ty, target, to, hir[source].span));
        }
    }

    /// Why a handle of type `source` is not given to one of type `target`:
    /// its class is not the target's, and extends nothing that is.
    fn unrelated(&self, target: &Ty, source: &Ty) -> Option<&'static str> {
        let (Ty::Class(target), Ty::Class(source)) = (target, source) else {
            return None;
        };
        let related = (self.elaboration.design()).extends(source.class, target.class);
        (related == Some(false))
            .then_some("a handle takes only one of its own class, or of a class that extends it")
    }

    fn binary(&mut self, op: SyntaxKind, lhs: &typed::Expr, rhs: &typed::Expr) {
        let Some(spelled) = spelled(op) else {
            return;
        };
        let shift = matches!(op, LT_LT | LT_LT_LT | GT_GT | GT_GT_GT);
        // A shift's amount is an integer whatever it shifts.
        let operands: &[&typed::Expr] = if shift { &[lhs] } else { &[lhs, rhs] };
        for operand in operands {
            let refused = match operand.own {
                Ty::Real { .. } => {
                    matches!(op, PERCENT | AMP | PIPE | CARET | TILDE_CARET | CARET_TILDE) || shift
                }
                Ty::String => !matches!(
                    op,
                    EQ_EQ | BANG_EQ | EQ_EQ_EQ | BANG_EQ_EQ | LT | LT_EQ | GT | GT_EQ
                ),
                Ty::Class(_) | Ty::Interface(_) | Ty::Null => {
                    !matches!(op, EQ_EQ | BANG_EQ | EQ_EQ_EQ | BANG_EQ_EQ)
                }
                _ => false,
            };
            if refused {
                let at = self.hir()[operand.hir].span;
                self.report(diagnostics::invalid_operand(spelled, &operand.own, at));
                return;
            }
        }
    }

    /// A select of a real, or by one: only an integral value has bits, or
    /// counts them. An indexed part-select takes at least one bit, and `[a:b]`
    /// runs the way its range is declared, which only what is built is held
    /// to: a definition's defaults may leave a width at 0 that no instance
    /// does. That order, and a constant array's range, hold only where the
    /// select is evaluated, not `unevaluated` in a branch a constant rules
    /// out.
    fn select(
        &mut self,
        base: &typed::Expr,
        index: &typed::Expr,
        range: Option<(SyntaxKind, &typed::Expr)>,
        unevaluated: bool,
    ) {
        if let Some((PLUS_COLON | MINUS_COLON, width)) = range
            && !self.defaults
            && let Value::Bits(bits) = self.walked.eval(width.hir)
            && let Some(width_of) = bits.to_i64()
            && width_of < 1
        {
            let at = self.hir()[width.hir].span;
            self.report(diagnostics::empty_select(width_of, at));
        }
        if let Some((COLON, end)) = range
            && !self.defaults
            && !unevaluated
            && let Some(bounds) = bounds(&base.own)
            && let (Value::Bits(from), Value::Bits(to)) =
                (self.walked.eval(index.hir), self.walked.eval(end.hir))
            && let (Some(from), Some(to)) = (from.to_i64(), to.to_i64())
            && against(bounds, (from, to))
        {
            let hir = self.hir();
            let first = hir[index.hir].span;
            let at = first.cover(hir[end.hir].span).unwrap_or(first);
            self.report(diagnostics::reversed_select((from, to), bounds, at));
        } else if !unevaluated
            && let Ty::Array(array) = &base.own
            && let Value::Array(_) = self.walked.eval(base.hir)
            && let Some((low, high)) =
                (self.walked).reaches(index.hir, range.map(|(op, end)| (op, end.hir)))
            && (low < array.left.min(array.right) || high > array.left.max(array.right))
        {
            let span = self.hir()[index.hir].span;
            let bounds = (array.left, array.right);
            let reached = match (range, array.left <= array.right) {
                (None, _) => None,
                (Some(_), true) => Some((low, high)),
                (Some(_), false) => Some((high, low)),
            };
            self.report(diagnostics::index_out_of_range(low, reached, bounds, span));
        }
        let end = range.map(|(_, end)| end);
        for operand in [Some(base), Some(index), end].into_iter().flatten() {
            if matches!(operand.own, Ty::Real { .. }) {
                let at = self.hir()[operand.hir].span;
                self.report(diagnostics::invalid_operand("[]", &operand.own, at));
                return;
            }
        }
    }

    /// An edge of a real, which has no bit to change.
    fn edge(&mut self, edge: SyntaxKind, expr: &typed::Expr) {
        let edge = match edge {
            POSEDGE_KW => "posedge",
            NEGEDGE_KW => "negedge",
            _ => "edge",
        };
        if matches!(expr.own, Ty::Real { .. }) {
            let at = self.hir()[expr.hir].span;
            self.report(diagnostics::invalid_operand(edge, &expr.own, at));
        }
    }

    fn unary(&mut self, op: SyntaxKind, operand: &typed::Expr, at: Span) {
        if op == NEW_KW {
            // A shallow copy, `new handle`.
            if !matches!(operand.own, Ty::Class(_) | Ty::Unknown(_)) {
                self.report(diagnostics::invalid_operand("new", &operand.own, at));
            }
            return;
        }
        let Some(spelled) = spelled(op) else {
            return;
        };
        let refused = match operand.own {
            Ty::Real { .. } => matches!(
                op,
                TILDE | AMP | PIPE | CARET | TILDE_AMP | TILDE_PIPE | TILDE_CARET | CARET_TILDE
            ),
            Ty::String | Ty::Class(_) | Ty::Interface(_) | Ty::Null => op != BANG,
            _ => false,
        };
        if refused {
            self.report(diagnostics::invalid_operand(spelled, &operand.own, at));
        }
    }
}

/// The bounds a select of a `ty` indexes, where its declaration fixes them.
fn bounds(ty: &Ty) -> Option<(i64, i64)> {
    match ty {
        Ty::Packed(packed) => packed.range(),
        Ty::Array(array) => Some((array.left, array.right)),
        _ => None,
    }
}

/// Whether `[from:to]` runs against `[left:right]`. A range of one index
/// runs neither way.
fn against((left, right): (i64, i64), (from, to): (i64, i64)) -> bool {
    left != right && from != to && (left < right) != (from < to)
}

/// Why a value of type `source`, written as `expr` where it is known, and
/// `text` if it is text, does not convert to `target`; `None` where it
/// does, or sema cannot tell.
fn mismatch(
    target: &Ty,
    source: &Ty,
    expr: Option<ExprId>,
    text: bool,
    hir: &Hir,
) -> Option<&'static str> {
    if source.is_unknown() || target.is_unknown() {
        return None;
    }
    let kind = expr.map(|expr| &hir[expr].kind);
    // A concatenation, a fill or a pattern takes the type of an unpacked
    // target, and a string literal is text.
    let shaped = matches!(
        kind,
        Some(ExprKind::Concat(_) | ExprKind::Replication { .. } | ExprKind::Pattern { .. })
    );
    let fill = kind.is_some_and(ExprKind::is_fill);
    // A stream converts to any type made of bits, an aggregate or a string
    // as well as a vector.
    let stream = matches!(kind, Some(ExprKind::Stream { .. }));
    if let (Ty::Interface(_), false) = (source, matches!(target, Ty::Interface(_))) {
        return Some("an interface converts only to a virtual interface");
    }
    match target {
        Ty::Packed(Packed {
            shape: Shape::Enum(_),
            ..
        }) => (source != target && !stream)
            .then_some("an enum takes only a value of its own type, or one cast to it"),
        Ty::Packed(_) => match source {
            Ty::String => Some("a string converts to an integral type only by a cast"),
            Ty::Array(_) | Ty::Dynamic(_) | Ty::Associative(_) | Ty::Struct(_) => {
                Some("an unpacked value converts to a packed one only by a cast")
            }
            Ty::Class(_) | Ty::Null => Some("a handle converts to no integral type"),
            _ => None,
        },
        Ty::Real { .. } => match source {
            Ty::String
            | Ty::Array(_)
            | Ty::Dynamic(_)
            | Ty::Associative(_)
            | Ty::Struct(_)
            | Ty::Class(_)
            | Ty::Null => Some("a real takes only a number"),
            _ => None,
        },
        Ty::String => match source {
            Ty::String => None,
            Ty::Packed(_) if text || fill || stream => None,
            Ty::Packed(_) => Some("a string takes an integral value only by a cast"),
            _ => Some("a string takes only text"),
        },
        Ty::Struct(_) if shaped || fill || stream => None,
        Ty::Struct(_) => {
            (source != target).then_some("an unpacked struct takes only a value of its own type")
        }
        Ty::Array(_) | Ty::Dynamic(_)
            if fill || stream || expr.is_some_and(|expr| takes_shape(hir, expr)) =>
        {
            None
        }
        Ty::Array(array) => match source {
            // Text fills an array of bytes from its left, whatever its size.
            Ty::Packed(_) if text && array.element.is_byte() => None,
            _ if target.takes_array(source) => None,
            _ => Some(
                "an unpacked array takes only an array of as many elements of an equivalent type",
            ),
        },
        Ty::Class(_) => match source {
            Ty::Class(_) | Ty::Null => None,
            _ => Some("a handle takes only a handle, or `null`"),
        },
        Ty::Associative(_) => (!matches!(kind, Some(ExprKind::Pattern { .. }))
            && !source.equivalent(target))
        .then_some(
            "an associative array takes only one of an equivalent type with equivalent keys",
        ),
        Ty::Dynamic(array) => match source {
            // Text fills an array of bytes, and other tools take a `string`
            // as one.
            Ty::Packed(_) if text && array.element.is_byte() => None,
            Ty::String if array.element.is_byte() => None,
            Ty::Associative(_) => Some("a dynamic array or a queue takes no associative array"),
            _ if target.takes_array(source) => None,
            _ => Some(
                "a dynamic array or a queue takes only an array whose elements are of an equivalent type",
            ),
        },
        Ty::Interface(target) => match source {
            Ty::Null => None,
            Ty::Interface(source) if target.takes(source) => None,
            Ty::Interface(source) if target.alike(source) => {
                Some("a modport selected of an interface gives neither all of it nor another one")
            }
            _ => Some(
                "a virtual interface takes only its own interface built with the same parameters, or `null`",
            ),
        },
        Ty::Null | Ty::Unknown(_) => None,
    }
}

/// Whether `expr`, given to an unpacked array, takes its type: a
/// concatenation, a replication or a pattern, or a choice of one, whose arms
/// are each given to the array.
fn takes_shape(hir: &Hir, expr: ExprId) -> bool {
    match hir[expr].kind {
        ExprKind::Concat(_) | ExprKind::Replication { .. } | ExprKind::Pattern { .. } => true,
        ExprKind::Conditional {
            then_value,
            else_value,
            ..
        } => takes_shape(hir, then_value) || takes_shape(hir, else_value),
        _ => false,
    }
}

fn incompatible(reason: &str, source: &Ty, target: &Ty, to: Target, at: Span) -> Diagnostic {
    let pointing = match to {
        Target::Assign => format!("assigned to a `{target}`"),
        Target::Compound => format!("assigned to a `{target}` by a compound assignment"),
        Target::Parameter { name } => format!("given to parameter `{name}`, a `{target}`"),
        Target::Return => format!("returned as a `{target}`"),
        Target::Port {
            name,
            definition,
            output: false,
        } => format!("connected to port `{name}` of `{definition}`, a `{target}`"),
        Target::Port {
            name,
            definition,
            output: true,
        } => format!("driven by port `{name}` of `{definition}`, a `{source}`"),
        Target::Argument { name, function } => {
            format!("passed to argument `{name}` of `{function}`, a `{target}`")
        }
    };
    diagnostics::incompatible_type(source, target, reason, pointing, at)
}

/// Where `expr`, a positional pattern given to `target`, or one inside it,
/// has not one item for each element or member: how many it has, how many
/// the type wants, the type, and where. A pattern with keys, a typed one and
/// a replication `'{n{x}}` are not counted.
fn pattern_count(hir: &Hir, target: &Ty, expr: ExprId) -> Option<(usize, usize, Ty, Span)> {
    let ExprKind::Pattern { ty: None, items } = &hir[expr].kind else {
        return None;
    };
    if items.iter().any(|item| item.key.is_some()) {
        return None;
    }
    if let [item] = items.as_slice()
        && matches!(hir[item.value].kind, ExprKind::Replication { .. })
    {
        return None;
    }
    let found = |wanted: usize| {
        (items.len() != wanted).then(|| (items.len(), wanted, target.clone(), hir[expr].span))
    };
    match target {
        Ty::Array(array) => {
            let wanted = usize::try_from(array.left.abs_diff(array.right)).ok()? + 1;
            if let Some(found) = found(wanted) {
                return Some(found);
            }
            (items.iter()).find_map(|item| pattern_count(hir, &array.element, item.value))
        }
        Ty::Struct(ty)
        | Ty::Packed(Packed {
            shape: Shape::Struct(ty),
            ..
        }) if !ty.union => {
            if let Some(found) = found(ty.members.len()) {
                return Some(found);
            }
            (items.iter().zip(&ty.members))
                .find_map(|(item, member)| pattern_count(hir, &member.ty, item.value))
        }
        _ => None,
    }
}

fn unknown(value: &Value) -> bool {
    matches!(value, Value::Bits(bits) if bits.has_unknown())
}

/// How `op` is written, for the operators a check refuses an operand of.
fn spelled(op: SyntaxKind) -> Option<&'static str> {
    let checked = matches!(
        op,
        PLUS | MINUS
            | STAR
            | SLASH
            | PERCENT
            | STAR_STAR
            | AMP
            | PIPE
            | CARET
            | TILDE_CARET
            | CARET_TILDE
            | TILDE
            | TILDE_AMP
            | TILDE_PIPE
            | BANG
            | LT_LT
            | LT_LT_LT
            | GT_GT
            | GT_GT_GT
            | EQ_EQ
            | BANG_EQ
            | EQ_EQ_EQ
            | BANG_EQ_EQ
            | LT
            | LT_EQ
            | GT
            | GT_EQ
    );
    op.punctuation_text().filter(|_| checked)
}

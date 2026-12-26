//! Widths that differ where the standard extends or truncates without a
//! word: an assignment's sides, a port and its connection, a comparison's
//! operands, in what the tops build; and a real rounded where it is given
//! to an integral target.

use astli_sema::typed::{self, Connected, TypedBody};
use astli_sema::{
    Arg, Bits, Conversion, ConversionKind, Elaboration, ExprId, ExprKind, Frame, Literal, Operator,
    Parameter, Resolution, ScopeKind, SymbolId, SymbolKind, SymbolRef, Ty, TypeKind, Value, Walked,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;

/// Two widths that differ where one is extended or truncated to the other,
/// or a real rounded where it is given to an integral target.
#[derive(Debug, Clone)]
pub struct Width {
    pub kind: WidthKind,
    /// What is extended or truncated: an assignment's right side, a port's
    /// connection, a comparison's narrower operand.
    pub source: Span,
    /// What it is taken to: the left side, the connection again, the wider
    /// operand.
    pub target: Span,
    pub change: Change,
    /// Which side is a stream, if one is.
    pub streamed: Option<Streamed>,
    /// Where in the tree it is built, the first place if several build it.
    pub path: Box<str>,
}

/// The side of an assignment that is a stream, whose bits stand at the left
/// of the other's: a narrower stream is padded with zeros on its right, and
/// a stream unpacks the leftmost bits of a wider value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Streamed {
    Source,
    Target,
}

#[derive(Debug, Clone)]
pub enum WidthKind {
    Assign,
    /// A connection to the port `port` of an instance of `definition`. An
    /// input's connection is the source; an output's port is.
    Connection {
        port: Box<str>,
        definition: Box<str>,
        output: bool,
    },
    Compare,
    /// What the function `function` returns.
    Return {
        function: Box<str>,
    },
    /// An argument to the input `formal` of the subroutine `subroutine`.
    Argument {
        formal: Box<str>,
        subroutine: Box<str>,
    },
    /// An override of the parameter `parameter` of an instance of
    /// `definition`.
    Override {
        parameter: Box<str>,
        definition: Box<str>,
    },
}

/// What becomes of the source as it is given to the target.
#[derive(Debug, Clone, Copy)]
pub enum Change {
    /// Taken from its width to the target's, which differ.
    Resized { source: u32, target: u32 },
    /// A real rounded to the nearest integer.
    Rounded,
}

impl Change {
    /// Whether the source gains bits.
    pub fn extends(self) -> bool {
        matches!(self, Change::Resized { source, target } if source < target)
    }

    /// Whether the source loses bits.
    pub fn truncates(self) -> bool {
        matches!(self, Change::Resized { source, target } if source > target)
    }
}

/// A comparison or a shift whose result its operands' widths decide,
/// whatever they hold.
#[derive(Debug, Clone)]
pub struct Decided {
    /// The comparison or the shift.
    pub at: Span,
    pub kind: DecidedKind,
    /// Where in the tree it is built, the first place if several build it.
    pub path: Box<str>,
}

#[derive(Debug, Clone)]
pub enum DecidedKind {
    /// An operand compared unsigned with a literal 0 by `>=` or `<`, or
    /// their mirrors, so the result is `always`.
    Unsigned { always: bool },
    /// The constant `constant` compared with `operand`, outside what its
    /// `width` bits hold, signed or not as the comparison is, so the result
    /// is `always`.
    Outside {
        operand: Span,
        constant: Span,
        width: u32,
        signed: bool,
        always: bool,
    },
    /// The same operand on both sides.
    Same { operand: Span },
    /// A shift by at least the `width` bits its operand is computed at.
    Shift { width: u32 },
}

impl DecidedKind {
    pub fn is_shift(&self) -> bool {
        matches!(self, DecidedKind::Shift { .. })
    }
}

/// The widths that differ in one frame, among the conversions it is given:
/// an assignment, a port connection, a comparison. A constant needs only
/// the bits of its value and takes any wider width but for a literal
/// written with a size, a sum may take its carry, and what sema cannot size
/// is silent. And each comparison and shift whose widths decide its result.
pub(crate) struct Walk<'a> {
    elaboration: &'a Elaboration,
    frame: &'a Frame,
    walked: &'a Walked<'a>,
    found: Vec<Width>,
    decided: Vec<Decided>,
}

impl<'a> Walk<'a> {
    /// A walk of `frame`, which `walked` is of and keeps the types and
    /// values of.
    pub(crate) fn new(
        elaboration: &'a Elaboration,
        frame: &'a Frame,
        walked: &'a Walked<'a>,
    ) -> Walk<'a> {
        Walk {
            elaboration,
            frame,
            walked,
            found: Vec::new(),
            decided: Vec::new(),
        }
    }

    /// What it found, for [`built::read`](crate::built::read).
    pub(crate) fn finish(self) -> (Vec<Width>, Vec<Decided>) {
        (self.found, self.decided)
    }

    /// The widths of `conversion`, of `body`, if they differ. Nothing in a
    /// class is sized, nor what a branch a constant condition rules out
    /// holds, as the widths it is written for are other parameters'.
    pub(crate) fn conversion(&mut self, body: &TypedBody, conversion: &Conversion) {
        if conversion.stands.in_class || conversion.stands.unevaluated {
            return;
        }
        let frame = self.frame;
        let hir = &self.elaboration.design()[frame.file];
        let name = |symbol: SymbolId| hir[symbol].name.span;
        let span = |expr: typed::ExprId| hir[body[expr].hir].span;
        match conversion.kind {
            ConversionKind::Assign { op, lhs, rhs } => {
                let target = &body[lhs].own;
                let into = matches!(body[lhs].kind, typed::ExprKind::Stream { .. });
                let (at, value) = (span(lhs), &body[rhs]);
                match op {
                    EQ | LT_EQ => {
                        self.given(WidthKind::Assign, at, target, value, true, into);
                    }
                    // A shift's amount is no operand of its width, but may
                    // shift all of it out.
                    LT_LT_EQ | LT_LT_LT_EQ | GT_GT_EQ | GT_GT_GT_EQ => {
                        if let (Some(width), Some(at)) = (target.width(), at.cover(span(rhs))) {
                            self.shift(at, value.hir, width);
                        }
                    }
                    // `a += b` computes at the wider of the two, so only a
                    // `b` wider than `a` loses bits, and nothing extends.
                    _ => self.given(WidthKind::Assign, at, target, value, false, false),
                }
            }
            ConversionKind::Init { data, value } => {
                let at = name(data.symbol);
                self.given(WidthKind::Assign, at, &data.ty, &body[value], true, false);
            }
            ConversionKind::Default { parameter, value } => {
                let at = name(parameter.symbol);
                let ty = &parameter.ty;
                self.given(WidthKind::Assign, at, ty, &body[value], true, false);
            }
            ConversionKind::Override {
                instance,
                parameter,
                value,
            } => {
                let design = self.elaboration.design();
                let definition = instance.definition;
                let kind = WidthKind::Override {
                    parameter: design[definition.file][parameter].name.text.clone(),
                    definition: design.symbol(definition).name.text.clone(),
                };
                let target = self.elaboration.type_of(instance.body, parameter);
                self.given(kind, span(value), &target, &body[value], true, false);
            }
            ConversionKind::Return { function, value } => {
                let Some(target) = &function.returns else {
                    return;
                };
                let kind = WidthKind::Return {
                    function: hir[function.symbol].name.text.clone(),
                };
                self.given(kind, span(value), target, &body[value], true, false);
            }
            ConversionKind::Argument {
                subroutine,
                formal,
                value,
            } => {
                let design = self.elaboration.design();
                let kind = WidthKind::Argument {
                    formal: design.symbol(formal).name.text.clone(),
                    subroutine: design.symbol(subroutine).name.text.clone(),
                };
                let target = self.elaboration.symbol_type(frame.body, formal);
                self.given(kind, span(value), &target, &body[value], true, false);
            }
            ConversionKind::Connection {
                instance,
                connection,
                output,
            } => self.connection(body, instance.definition, connection, output),
            ConversionKind::Compare { op, lhs, rhs } => {
                let (lhs, rhs) = (&body[lhs], &body[rhs]);
                self.comparison(lhs.hir, rhs.hir);
                self.decided(op, lhs, rhs);
                // The operands are computed at the wider of the two.
                if let (Some(left), Some(right)) = (lhs.own.width(), rhs.own.width()) {
                    self.shifts(lhs.hir, left.max(right));
                    self.shifts(rhs.hir, left.max(right));
                }
            }
        }
    }

    fn report(&mut self, width: Width) {
        self.found.push(width);
    }

    /// `value` given to what `at` writes, of type `target`, as `kind`;
    /// truncated alone unless `extends`. `into` if what it is given to is
    /// a stream.
    #[allow(clippy::too_many_arguments)]
    fn given(
        &mut self,
        kind: WidthKind,
        at: Span,
        target: &Ty,
        value: &typed::Expr,
        extends: bool,
        into: bool,
    ) {
        self.given_shifts(target, value);
        let change = if matches!(target, Ty::Packed(_)) && self.rounded(value) {
            Change::Rounded
        } else {
            match self.resized(target, value.hir) {
                Some(change) if extends || change.truncates() => change,
                _ => return,
            }
        };
        let hir = &self.elaboration.design()[self.frame.file];
        let streamed = match (into, &hir[value.hir].kind) {
            (true, _) => Some(Streamed::Target),
            (false, ExprKind::Stream { .. }) => Some(Streamed::Source),
            _ => None,
        };
        self.report(Width {
            kind,
            source: hir[value.hir].span,
            target: at,
            change,
            streamed,
            path: self.frame.path.clone(),
        });
    }

    /// How `value` is taken to `target`'s width, if it is outside the
    /// widths it may be taken at.
    fn resized(&self, target: &Ty, value: ExprId) -> Option<Change> {
        let target = target.width()?;
        let source = outside(self.range(value)?, target)?;
        Some(Change::Resized { source, target })
    }

    /// Whether `expr` is a real that an integral target rounds. A `$floor`
    /// or `$ceil` has rounded it already, and a constant whose value is a
    /// whole number loses nothing.
    fn rounded(&self, expr: &typed::Expr) -> bool {
        if !matches!(expr.own, Ty::Real { .. }) {
            return false;
        }
        let hir = &self.elaboration.design()[self.frame.file];
        if let ExprKind::Call { callee, .. } = &hir[expr.hir].kind
            && let ExprKind::System(name) = &hir[*callee].kind
            && matches!(&**name, "$floor" | "$ceil")
        {
            return false;
        }
        !matches!(self.walked.eval(expr.hir), Value::Real(real) if real.fract() == 0.0)
    }

    /// The widths `expr` may be taken at without a word. `None` if it is
    /// not packed.
    fn range(&self, expr: ExprId) -> Option<Range> {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[self.frame.file];
        let own = self.walked.expr_type(expr).width()?;
        let ExprKind::Literal { value, size, .. } = &hir[expr].kind else {
            return Some(match self.walked.eval(expr) {
                // A time counts time units, and what it scales is meant to
                // reach all of its 64 bits.
                Value::Bits(bits) if !bits.has_unknown() && self.time(expr) => Range {
                    grows: own,
                    ..Range::constant(needed(&bits), own)
                },
                Value::Bits(bits) if !bits.has_unknown() => Range::constant(needed(&bits), own),
                // A constant sema cannot evaluate may need any of its bits.
                Value::Unknown(_) if self.constant(expr) => Range {
                    least: 1,
                    own,
                    room: u32::MAX,
                    grows: u32::MAX,
                },
                _ => self.operation(expr, own),
            });
        };
        Some(match &**value {
            Literal::Fill(_) => Range::constant(1, own),
            // The width written is the one it has.
            Literal::Bits(bits) if size.is_some() => Range {
                room: own,
                ..Range::constant(needed(bits), own)
            },
            Literal::Bits(bits) => Range::constant(needed(bits), own),
            _ => Range::constant(own, own),
        })
    }

    /// The range of `expr`, not a constant, of width `own` by itself.
    /// Constants in it count only the bits of their values, as they would
    /// by themselves: `a + 1` is as wide as `a`. But an operand written with
    /// a size makes the operation that wide: `a + 64'h1` is 64 bits.
    fn operation(&self, expr: ExprId, own: u32) -> Range {
        let hir = &self.elaboration.design()[self.frame.file];
        let range = |expr: ExprId| self.range(expr).unwrap_or(Range::of(own));
        // The width an operand sizes its operation at: a constant written
        // without a size, nothing.
        let written = |operand: Range| match operand.room {
            u32::MAX => 0,
            _ => operand.own,
        };
        let (least, room, written) = match &hir[expr].kind {
            ExprKind::Binary { op, lhs, rhs } => {
                let (lhs, rhs) = (range(*lhs), range(*rhs));
                let least = lhs.least.max(rhs.least);
                let both = written(lhs).max(written(rhs));
                match *op {
                    PLUS | MINUS => (least, lhs.grows.max(rhs.grows).saturating_add(1), both),
                    STAR => (least, lhs.grows.saturating_add(rhs.grows), both),
                    // A shift left fills what it is taken at, as a power may.
                    LT_LT | LT_LT_LT | STAR_STAR => (lhs.least, u32::MAX, written(lhs)),
                    GT_GT | GT_GT_GT => (lhs.least, lhs.grows, written(lhs)),
                    _ if Operator::of(*op) == Some(Operator::Context) => {
                        (least, lhs.grows.max(rhs.grows), both)
                    }
                    _ => (own, own, 0),
                }
            }
            ExprKind::Conditional {
                then_value,
                else_value,
                ..
            } => {
                let (then_value, else_value) = (range(*then_value), range(*else_value));
                let least = then_value.least.max(else_value.least);
                let grows = then_value.grows.max(else_value.grows);
                // Either constant it takes is one by itself.
                if then_value.room == u32::MAX && else_value.room == u32::MAX {
                    return Range {
                        least,
                        own,
                        room: u32::MAX,
                        grows,
                    };
                }
                // It is as wide as its wider arm. An arm written with a size
                // has that size, however few bits its value needs; one
                // without, a fill such as `'0` among them, takes the other's
                // and adds only its value's bits.
                let sized = |arm: Range| match arm.room {
                    u32::MAX => (arm.grows, arm.grows),
                    room => (arm.own, room),
                };
                let ((then_own, then_room), (else_own, else_room)) =
                    (sized(then_value), sized(else_value));
                let own = then_own.max(else_own).max(least);
                let room = then_room.max(else_room).max(own);
                return Range {
                    least,
                    own,
                    room,
                    grows: room,
                };
            }
            ExprKind::Unary { op: PLUS, operand } => {
                let operand = range(*operand);
                (operand.least, operand.grows, written(operand))
            }
            ExprKind::Unary {
                op: MINUS | TILDE,
                operand,
            } => {
                let operand = range(*operand);
                (operand.least, operand.least, written(operand))
            }
            _ => (own, own, 0),
        };
        let least = least.min(own);
        let width = written.min(own).max(least);
        let room = room.max(width);
        Range {
            least,
            own: width,
            room,
            grows: room,
        }
    }

    /// Whether `expr` names a parameter declared `time`.
    fn time(&self, expr: ExprId) -> bool {
        let elaboration = self.elaboration;
        let Some(Resolution::Declared(at)) = elaboration.names(self.frame.file).expr(expr) else {
            return false;
        };
        matches!(
            &elaboration.design().symbol(at).kind,
            SymbolKind::Parameter(Parameter { ty, .. })
                if matches!(ty.kind, TypeKind::Builtin { keyword: TIME_KW, .. })
        )
    }

    /// Whether `expr` is a constant: of literals, parameters, enum members
    /// and genvars, and names sema cannot see, which may be any of those. A
    /// loop's variable counts, as a loop with constant bounds is unrolled
    /// into one constant per iteration.
    fn constant(&self, expr: ExprId) -> bool {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[self.frame.file];
        let all = |exprs: &[ExprId]| exprs.iter().all(|&expr| self.constant(expr));
        match &hir[expr].kind {
            ExprKind::Literal { .. } | ExprKind::Time { .. } => true,
            ExprKind::Name(_) | ExprKind::Scoped { .. } => {
                match elaboration.names(self.frame.file).expr(expr) {
                    Some(Resolution::Declared(at)) => match elaboration.design().symbol(at).kind {
                        SymbolKind::Parameter(Parameter { is_type: false, .. })
                        | SymbolKind::EnumMember { .. }
                        | SymbolKind::Genvar(_) => true,
                        SymbolKind::Variable(_) => {
                            let home = elaboration.design().symbol(at).scope;
                            elaboration.design()[at.file][home].kind == ScopeKind::Loop
                        }
                        _ => false,
                    },
                    Some(Resolution::Unknown(_)) => true,
                    _ => false,
                }
            }
            ExprKind::Unary { operand, .. } | ExprKind::Cast { operand, .. } => {
                self.constant(*operand)
            }
            ExprKind::Binary { lhs, rhs, .. } => all(&[*lhs, *rhs]),
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => all(&[*condition, *then_value, *else_value]),
            ExprKind::Concat(parts) => all(parts),
            ExprKind::Replication { count, concat } => all(&[*count, *concat]),
            ExprKind::Select { base, index, range } => {
                all(&[*base, *index]) && range.is_none_or(|(_, end)| self.constant(end))
            }
            ExprKind::Member { base, .. } => self.constant(*base),
            ExprKind::Call { callee, args } => {
                matches!(hir[*callee].kind, ExprKind::System(_))
                    && args.iter().all(|arg| match arg {
                        Arg::Positional(Some(arg)) => self.constant(*arg),
                        _ => false,
                    })
            }
            _ => false,
        }
    }

    fn comparison(&mut self, lhs: ExprId, rhs: ExprId) {
        let (Some(left), Some(right)) = (self.range(lhs), self.range(rhs)) else {
            return;
        };
        // The operands agree if some width is in both ranges.
        let (source, target, narrow, wide) = match () {
            _ if left.room < right.least => (lhs, rhs, left.own, right.least),
            _ if right.room < left.least => (rhs, lhs, right.own, left.least),
            _ => return,
        };
        let hir = &self.elaboration.design()[self.frame.file];
        self.report(Width {
            kind: WidthKind::Compare,
            source: hir[source].span,
            target: hir[target].span,
            change: Change::Resized {
                source: narrow,
                target: wide,
            },
            streamed: None,
            path: self.frame.path.clone(),
        });
    }

    /// Each shift in `value` that shifts out every bit it is computed at,
    /// given to something of type `target`: the wider of the two widths.
    fn given_shifts(&mut self, target: &Ty, value: &typed::Expr) {
        if let (Some(target), Some(own)) = (target.width(), value.own.width()) {
            self.shifts(value.hir, target.max(own));
        }
    }

    /// Each shift in `expr`, computed at `width` bits, and in what that
    /// width reaches through it, that shifts out all of them.
    fn shifts(&mut self, expr: ExprId, width: u32) {
        let hir = &self.elaboration.design()[self.frame.file];
        match hir[expr].kind {
            ExprKind::Binary { op, lhs, rhs } => match Operator::of(op) {
                Some(Operator::Context) => {
                    self.shifts(lhs, width);
                    self.shifts(rhs, width);
                }
                Some(Operator::Power) => self.shifts(lhs, width),
                Some(Operator::Shift) => {
                    self.shift(hir[expr].span, rhs, width);
                    self.shifts(lhs, width);
                }
                _ => {}
            },
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => {
                let taken = self.walked.taken(condition);
                if taken != Some(false) {
                    self.shifts(then_value, width);
                }
                if taken != Some(true) {
                    self.shifts(else_value, width);
                }
            }
            ExprKind::Unary {
                op: PLUS | MINUS | TILDE,
                operand,
            } => self.shifts(operand, width),
            _ => {}
        }
    }

    /// The shift at `at` by `amount`, of an operand computed at `width`
    /// bits, if the amount is a constant that shifts all of them out.
    fn shift(&mut self, at: Span, amount: ExprId, width: u32) {
        let Value::Bits(amount) = self.walked.eval(amount) else {
            return;
        };
        if amount.has_unknown() || amount.to_u64().is_some_and(|it| it < u64::from(width)) {
            return;
        }
        self.decided.push(Decided {
            at,
            kind: DecidedKind::Shift { width },
            path: self.frame.path.clone(),
        });
    }

    /// The comparison of `lhs` and `rhs` by `op`, if its operands' widths
    /// decide its result. A constant on both sides is compared so on
    /// purpose, as a parameter often is.
    fn decided(&mut self, op: SyntaxKind, lhs: &typed::Expr, rhs: &typed::Expr) {
        let hir = &self.elaboration.design()[self.frame.file];
        let Some(at) = hir[lhs.hir].span.cover(hir[rhs.hir].span) else {
            return;
        };
        let kind = match (self.constant(lhs.hir), self.constant(rhs.hir)) {
            (false, false) if self.same(lhs.hir, rhs.hir) => DecidedKind::Same {
                operand: hir[lhs.hir].span,
            },
            (false, true) => match self.against(op, lhs, rhs) {
                Some(kind) => kind,
                None => return,
            },
            (true, false) => match self.against(mirrored(op), rhs, lhs) {
                Some(kind) => kind,
                None => return,
            },
            _ => return,
        };
        self.decided.push(Decided {
            at,
            kind,
            path: self.frame.path.clone(),
        });
    }

    /// `operand op constant`, if `constant` decides it: a literal 0 that
    /// an unsigned `operand` is never below, or a constant outside what
    /// `operand` holds.
    fn against(
        &self,
        op: SyntaxKind,
        operand: &typed::Expr,
        constant: &typed::Expr,
    ) -> Option<DecidedKind> {
        let hir = &self.elaboration.design()[self.frame.file];
        let (Ty::Packed(own), Ty::Packed(theirs)) = (&operand.own, &constant.own) else {
            return None;
        };
        let Value::Bits(value) = self.walked.eval(constant.hir) else {
            return None;
        };
        if value.has_unknown() {
            return None;
        }
        let signed = own.signed && theirs.signed;
        // A parameter that is 0 at one instance's values is often the
        // first of a list, as a base address is; a literal 0 is meant.
        if !signed
            && matches!(hir[constant.hir].kind, ExprKind::Literal { .. })
            && value.to_u64() == Some(0)
        {
            return match op {
                GT_EQ => Some(DecidedKind::Unsigned { always: true }),
                LT => Some(DecidedKind::Unsigned { always: false }),
                _ => None,
            };
        }
        // An expression of operators may carry past its own width in a
        // wider comparison, as `a + 1` does.
        if !matches!(
            hir[operand.hir].kind,
            ExprKind::Name(_)
                | ExprKind::Scoped { .. }
                | ExprKind::Member { .. }
                | ExprKind::Select { .. }
                | ExprKind::Concat(_)
                | ExprKind::Replication { .. }
                | ExprKind::Call { .. }
                | ExprKind::Cast { .. }
        ) {
            return None;
        }
        let width = own.width;
        let magnitude = |bits: Bits| match bits.with_signed(false) {
            bits if bits.to_u64() == Some(0) => 0,
            bits => bits.needed(),
        };
        let (outside, above) = match () {
            _ if signed && value.is_negative() => (magnitude(value.not()) + 1 > width, false),
            _ if signed => (magnitude(value) + 1 > width, true),
            // Compared unsigned, a constant is zero-extended: its bits read
            // unsigned, a negative one's among them.
            _ => (magnitude(value) > width, true),
        };
        if !outside {
            return None;
        }
        let always = match op {
            EQ_EQ | EQ_EQ_EQ | EQ_EQ_QUESTION => false,
            BANG_EQ | BANG_EQ_EQ | BANG_EQ_QUESTION => true,
            LT | LT_EQ => above,
            GT | GT_EQ => !above,
            _ => return None,
        };
        Some(DecidedKind::Outside {
            operand: hir[operand.hir].span,
            constant: hir[constant.hir].span,
            width,
            signed,
            always,
        })
    }

    /// Whether `a` and `b` are the same operand, as written: one signal,
    /// or one member or select of it, by the same constants. A constant of
    /// literals alone is the same by its value; one that names a genvar or
    /// a parameter is the same only by those names, as `m` and `0` are
    /// equal in one iteration of a loop but not as written.
    fn same(&self, a: ExprId, b: ExprId) -> bool {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[self.frame.file];
        let constants = self.constant(a) && self.constant(b);
        if constants && self.literal(a) && self.literal(b) {
            let (Value::Bits(a), Value::Bits(b)) = (self.walked.eval(a), self.walked.eval(b))
            else {
                return false;
            };
            return a.to_u64().is_some() && a.to_u64() == b.to_u64();
        }
        match (&hir[a].kind, &hir[b].kind) {
            (
                ExprKind::Name(_) | ExprKind::Scoped { .. },
                ExprKind::Name(_) | ExprKind::Scoped { .. },
            ) => {
                let names = elaboration.names(self.frame.file);
                match (names.expr(a), names.expr(b)) {
                    // A function called without parentheses may return
                    // another value each time.
                    (Some(Resolution::Declared(a)), Some(Resolution::Declared(b))) => {
                        a == b
                            && !matches!(
                                elaboration.design().symbol(a).kind,
                                SymbolKind::Subroutine { .. }
                            )
                    }
                    _ => false,
                }
            }
            (
                ExprKind::Member { base, name },
                ExprKind::Member {
                    base: other,
                    name: other_name,
                },
            ) => name.text == other_name.text && self.same(*base, *other),
            (
                ExprKind::Unary { op, operand },
                ExprKind::Unary {
                    op: other_op,
                    operand: other,
                },
            ) if constants => op == other_op && self.same(*operand, *other),
            (
                ExprKind::Binary { op, lhs, rhs },
                ExprKind::Binary {
                    op: other_op,
                    lhs: other_lhs,
                    rhs: other_rhs,
                },
            ) if constants => {
                op == other_op && self.same(*lhs, *other_lhs) && self.same(*rhs, *other_rhs)
            }
            (
                ExprKind::Select { base, index, range },
                ExprKind::Select {
                    base: other,
                    index: other_index,
                    range: other_range,
                },
            ) => {
                self.same(*base, *other)
                    && self.same(*index, *other_index)
                    && match (range, other_range) {
                        (None, None) => true,
                        (Some((kind, end)), Some((other_kind, other_end))) => {
                            kind == other_kind && self.same(*end, *other_end)
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    /// Whether `expr` is of literals and operators alone, a value no
    /// instance or iteration changes.
    fn literal(&self, expr: ExprId) -> bool {
        let hir = &self.elaboration.design()[self.frame.file];
        match &hir[expr].kind {
            ExprKind::Literal { .. } => true,
            ExprKind::Unary { operand, .. } => self.literal(*operand),
            ExprKind::Binary { lhs, rhs, .. } => self.literal(*lhs) && self.literal(*rhs),
            _ => false,
        }
    }

    /// A connection of an instance of `definition` whose width differs from
    /// its port's, the port as the body it is built with sizes it.
    fn connection(
        &mut self,
        body: &TypedBody,
        definition: SymbolRef,
        connection: &typed::Connection,
        output: bool,
    ) {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let port_type = &connection.ty;
        let found;
        // What `.*` connects is resolved where the instance stands.
        let (range, at, connected) = match connection.value {
            Connected::Expr(value) => {
                let value = &body[value];
                let span = design[self.frame.file][value.hir].span;
                (self.range(value.hir), span, &value.own)
            }
            Connected::Wildcard {
                place: Some(place),
                span,
            } => {
                found = elaboration.symbol_type(self.frame.body, place.symbol());
                (found.width().map(Range::of), span, &found)
            }
            Connected::Wildcard { place: None, .. } | Connected::Nothing => return,
        };
        // An input takes its connection's value, and an output gives the
        // port's to it.
        let rounded = match (&connection.value, output) {
            (Connected::Expr(value), false) => {
                self.given_shifts(port_type, &body[*value]);
                matches!(port_type, Ty::Packed(_)) && self.rounded(&body[*value])
            }
            (_, true) => matches!(port_type, Ty::Real { .. }) && matches!(connected, Ty::Packed(_)),
            _ => false,
        };
        let change = match (port_type.width(), range) {
            _ if rounded => Change::Rounded,
            (Some(port_width), Some(range)) => match output {
                false => match outside(range, port_width) {
                    Some(source) => Change::Resized {
                        source,
                        target: port_width,
                    },
                    None => return,
                },
                true if range.own != port_width => Change::Resized {
                    source: port_width,
                    target: range.own,
                },
                true => return,
            },
            _ => return,
        };
        self.report(Width {
            kind: WidthKind::Connection {
                port: design[definition.file][connection.port].name.text.clone(),
                definition: design.symbol(definition).name.text.clone(),
                output,
            },
            source: at,
            target: at,
            change,
            streamed: None,
            path: self.frame.path.clone(),
        });
    }
}

/// The widths an expression may be taken at without a word.
#[derive(Clone, Copy)]
struct Range {
    /// The bits its value needs: a constant's, up to its highest 1.
    least: u32,
    /// Its width, to say it is extended from.
    own: u32,
    /// The bits its operators can carry into: `a + b` one more than its
    /// operands, `a * b` their sum. A constant written without a size takes
    /// any width.
    room: u32,
    /// The bits it adds to an operation's width: a constant only its
    /// value's, if sema knows it.
    grows: u32,
}

impl Range {
    /// An expression of `width` bits, all it may be taken at.
    fn of(width: u32) -> Range {
        Range {
            least: width,
            own: width,
            room: width,
            grows: width,
        }
    }

    /// A constant that needs `least` bits, and is `own` wide.
    fn constant(least: u32, own: u32) -> Range {
        let least = least.min(own);
        Range {
            least,
            own,
            room: u32::MAX,
            grows: least,
        }
    }
}

/// The width a source in `range` is taken to `target` from, if `target` is
/// outside it: its least, truncated, or its own, extended.
fn outside(range: Range, target: u32) -> Option<u32> {
    match () {
        _ if target < range.least => Some(range.least),
        _ if target > range.room => Some(range.own),
        _ => None,
    }
}

/// The comparison `op` with its operands swapped: `a < b` as `b > a`.
fn mirrored(op: SyntaxKind) -> SyntaxKind {
    match op {
        LT => GT,
        GT => LT,
        LT_EQ => GT_EQ,
        GT_EQ => LT_EQ,
        op => op,
    }
}

/// How many bits a constant needs: up to its highest 1, or for a negative
/// one its highest 0 and a sign bit.
fn needed(bits: &Bits) -> u32 {
    match bits.is_negative() {
        true => bits.not().with_signed(false).needed() + 1,
        false => bits.needed(),
    }
}

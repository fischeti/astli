//! Widths that differ where the standard extends or truncates without a
//! word: an assignment's sides, a port and its connection, a comparison's
//! operands, in what the tops build; and a real rounded where it is given
//! to an integral target.

use astli_sema::{
    Arg, Bits, BodyId, Bound, Conversion, ConversionKind, Elaboration, ExprId, ExprKind, FileId,
    Frame, Literal, Operator, Parameter, Resolution, ScopeKind, SymbolId, SymbolKind, SymbolRef,
    Ty, TypeKind, Value, Walked,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::FxHashSet;

/// Two widths that differ where one is extended or truncated to the other,
/// or a real rounded where it is given to an integral target.
#[derive(Debug, Clone)]
pub struct Width {
    pub file: FileId,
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
    pub file: FileId,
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

/// What the built rules read of one file.
#[derive(Debug, Clone, Default)]
pub struct BuiltFindings {
    pub widths: Vec<Width>,
    pub decided: Vec<Decided>,
}

/// What the width rules read of each file, of what [`Walk`] found in each
/// frame: each place where two widths differ, once however many bodies
/// build it, and each comparison and shift whose widths decide its result.
pub(crate) fn by_file(
    elaboration: &Elaboration,
    walked: impl Iterator<Item = (Vec<Width>, Vec<Decided>)>,
) -> Vec<BuiltFindings> {
    let files = elaboration.design().files().count();
    let mut found = vec![BuiltFindings::default(); files];
    let mut seen = FxHashSet::default();
    let mut seen_decided = FxHashSet::default();
    for (widths, decided) in walked {
        for width in widths {
            let kind = match width.kind {
                WidthKind::Assign => 0,
                WidthKind::Connection { .. } => 1,
                WidthKind::Compare => 2,
                WidthKind::Override { .. } => 3,
                WidthKind::Argument { .. } => 4,
                WidthKind::Return { .. } => 5,
            };
            if seen.insert((width.file, width.source, kind)) {
                found[width.file.index()].widths.push(width);
            }
        }
        for decided in decided {
            if seen_decided.insert((decided.file, decided.at, decided.kind.is_shift())) {
                found[decided.file.index()].decided.push(decided);
            }
        }
    }
    found
}

/// The widths that differ in one frame, among the conversions it is given:
/// an assignment, a port connection, a comparison. A constant needs only
/// the bits of its value and takes any wider width but for a literal
/// written with a size, a sum may take its carry, and what sema cannot size
/// is silent. And each comparison and shift whose widths decide its result.
pub(crate) struct Walk<'a> {
    elaboration: &'a Elaboration,
    walked: &'a Walked<'a>,
    found: Vec<Width>,
    decided: Vec<Decided>,
}

impl<'a> Walk<'a> {
    /// A walk of the frame `walked` is of, which keeps its types and values.
    pub(crate) fn new(elaboration: &'a Elaboration, walked: &'a Walked<'a>) -> Walk<'a> {
        Walk {
            elaboration,
            walked,
            found: Vec::new(),
            decided: Vec::new(),
        }
    }

    /// What it found, for [`by_file`].
    pub(crate) fn finish(self) -> (Vec<Width>, Vec<Decided>) {
        (self.found, self.decided)
    }

    /// The widths of `conversion` in `frame`, if they differ. Nothing in a
    /// class is sized, nor what a branch a constant condition rules out
    /// holds, as the widths it is written for are other parameters'.
    pub(crate) fn conversion(&mut self, frame: &Frame, conversion: Conversion) {
        if conversion.in_class || conversion.unevaluated {
            return;
        }
        let hir = &self.elaboration.design()[frame.file];
        match conversion.kind {
            ConversionKind::Assign { op, lhs, rhs } => {
                let target = self.walked.expr_type(lhs);
                let into = matches!(hir[lhs].kind, ExprKind::Stream { .. });
                match op {
                    EQ | LT_EQ => self.given(
                        frame,
                        WidthKind::Assign,
                        hir[lhs].span,
                        &target,
                        rhs,
                        true,
                        into,
                    ),
                    // A shift's amount is no operand of its width, but may
                    // shift all of it out.
                    LT_LT_EQ | LT_LT_LT_EQ | GT_GT_EQ | GT_GT_GT_EQ => {
                        if let (Some(width), Some(at)) =
                            (target.width(), hir[lhs].span.cover(hir[rhs].span))
                        {
                            self.shift(frame, at, rhs, width);
                        }
                    }
                    // `a += b` computes at the wider of the two, so only a
                    // `b` wider than `a` loses bits, and nothing extends.
                    _ => self.assignment(frame, hir[lhs].span, &target, rhs, false),
                }
            }
            ConversionKind::Init { symbol, value } => {
                let at = SymbolRef {
                    file: frame.file,
                    symbol,
                };
                let target = self.elaboration.symbol_type(frame.body, at);
                self.assignment(frame, hir[symbol].name.span, &target, value, true);
            }
            ConversionKind::Default { parameter, value } => {
                let at = SymbolRef {
                    file: frame.file,
                    symbol: parameter,
                };
                let target = self.elaboration.symbol_type(frame.body, at);
                self.assignment(frame, hir[parameter].name.span, &target, value, true);
            }
            ConversionKind::Override {
                definition,
                body,
                parameter,
                value,
                ..
            } => {
                let design = self.elaboration.design();
                let kind = WidthKind::Override {
                    parameter: design[definition.file][parameter].name.text.clone(),
                    definition: design.symbol(definition).name.text.clone(),
                };
                let target = self.elaboration.type_of(body, parameter);
                self.given(frame, kind, hir[value].span, &target, value, true, false);
            }
            ConversionKind::Return { function, value } => {
                let kind = WidthKind::Return {
                    function: hir[function].name.text.clone(),
                };
                let at = SymbolRef {
                    file: frame.file,
                    symbol: function,
                };
                let target = self.elaboration.symbol_type(frame.body, at);
                self.given(frame, kind, hir[value].span, &target, value, true, false);
            }
            ConversionKind::Argument {
                subroutine,
                formal,
                value,
            } => {
                let design = self.elaboration.design();
                let kind = WidthKind::Argument {
                    formal: design[subroutine.file][formal].name.text.clone(),
                    subroutine: design.symbol(subroutine).name.text.clone(),
                };
                let at = SymbolRef {
                    file: subroutine.file,
                    symbol: formal,
                };
                let target = self.elaboration.symbol_type(frame.body, at);
                self.given(frame, kind, hir[value].span, &target, value, true, false);
            }
            ConversionKind::Connection {
                definition,
                body,
                port,
                output,
                connection,
                ..
            } => self.connection(frame, definition, body, port, output, connection),
            ConversionKind::Compare { op, lhs, rhs } => {
                self.comparison(frame, lhs, rhs);
                self.decided(frame, op, lhs, rhs);
                // The operands are computed at the wider of the two.
                let width = |expr| self.walked.expr_type(expr).width();
                if let (Some(left), Some(right)) = (width(lhs), width(rhs)) {
                    self.shifts(frame, lhs, left.max(right));
                    self.shifts(frame, rhs, left.max(right));
                }
            }
        }
    }

    fn report(&mut self, width: Width) {
        self.found.push(width);
    }

    /// `target = value`, the target of type `target`; truncated alone
    /// unless `extends`.
    fn assignment(&mut self, frame: &Frame, at: Span, target: &Ty, value: ExprId, extends: bool) {
        self.given(frame, WidthKind::Assign, at, target, value, extends, false);
    }

    /// `value` given to what `at` writes, of type `target`, as `kind`;
    /// truncated alone unless `extends`. `into` if what it is given to is
    /// a stream.
    #[allow(clippy::too_many_arguments)]
    fn given(
        &mut self,
        frame: &Frame,
        kind: WidthKind,
        at: Span,
        target: &Ty,
        value: ExprId,
        extends: bool,
        into: bool,
    ) {
        self.given_shifts(frame, target, value);
        let change = if matches!(target, Ty::Packed(_)) && self.rounded(frame, value) {
            Change::Rounded
        } else {
            match self.resized(frame, target, value) {
                Some(change) if extends || change.truncates() => change,
                _ => return,
            }
        };
        let hir = &self.elaboration.design()[frame.file];
        let streamed = match (into, &hir[value].kind) {
            (true, _) => Some(Streamed::Target),
            (false, ExprKind::Stream { .. }) => Some(Streamed::Source),
            _ => None,
        };
        self.report(Width {
            file: frame.file,
            kind,
            source: hir[value].span,
            target: at,
            change,
            streamed,
            path: frame.path.clone(),
        });
    }

    /// How `value` is taken to `target`'s width, if it is outside the
    /// widths it may be taken at.
    fn resized(&self, frame: &Frame, target: &Ty, value: ExprId) -> Option<Change> {
        let target = target.width()?;
        let source = outside(self.range(frame, value)?, target)?;
        Some(Change::Resized { source, target })
    }

    /// Whether `expr` is a real that an integral target rounds. A `$floor`
    /// or `$ceil` has rounded it already, and a constant whose value is a
    /// whole number loses nothing.
    fn rounded(&self, frame: &Frame, expr: ExprId) -> bool {
        if !matches!(self.walked.expr_type(expr), Ty::Real { .. }) {
            return false;
        }
        let hir = &self.elaboration.design()[frame.file];
        if let ExprKind::Call { callee, .. } = &hir[expr].kind
            && let ExprKind::System(name) = &hir[*callee].kind
            && matches!(&**name, "$floor" | "$ceil")
        {
            return false;
        }
        !matches!(self.walked.eval(expr), Value::Real(real) if real.fract() == 0.0)
    }

    /// The widths `expr` may be taken at without a word. `None` if it is
    /// not packed.
    fn range(&self, frame: &Frame, expr: ExprId) -> Option<Range> {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[frame.file];
        let own = self.walked.expr_type(expr).width()?;
        let ExprKind::Literal { value, size, .. } = &hir[expr].kind else {
            return Some(match self.walked.eval(expr) {
                // A time counts time units, and what it scales is meant to
                // reach all of its 64 bits.
                Value::Bits(bits) if !bits.has_unknown() && self.time(frame, expr) => Range {
                    grows: own,
                    ..Range::constant(needed(&bits), own)
                },
                Value::Bits(bits) if !bits.has_unknown() => Range::constant(needed(&bits), own),
                // A constant sema cannot evaluate may need any of its bits.
                Value::Unknown(_) if self.constant(frame, expr) => Range {
                    least: 1,
                    own,
                    room: u32::MAX,
                    grows: u32::MAX,
                },
                _ => self.operation(frame, expr, own),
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
    fn operation(&self, frame: &Frame, expr: ExprId, own: u32) -> Range {
        let hir = &self.elaboration.design()[frame.file];
        let range = |expr: ExprId| self.range(frame, expr).unwrap_or(Range::of(own));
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
    fn time(&self, frame: &Frame, expr: ExprId) -> bool {
        let elaboration = self.elaboration;
        let Some(Resolution::Declared(at)) = elaboration.names(frame.file).expr(expr) else {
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
    fn constant(&self, frame: &Frame, expr: ExprId) -> bool {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[frame.file];
        let all = |exprs: &[ExprId]| exprs.iter().all(|&expr| self.constant(frame, expr));
        match &hir[expr].kind {
            ExprKind::Literal { .. } | ExprKind::Time { .. } => true,
            ExprKind::Name(_) | ExprKind::Scoped { .. } => {
                match elaboration.names(frame.file).expr(expr) {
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
                    Some(Resolution::Unknown) => true,
                    _ => false,
                }
            }
            ExprKind::Unary { operand, .. } | ExprKind::Cast { operand, .. } => {
                self.constant(frame, *operand)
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
                all(&[*base, *index]) && range.is_none_or(|(_, end)| self.constant(frame, end))
            }
            ExprKind::Member { base, .. } => self.constant(frame, *base),
            ExprKind::Call { callee, args } => {
                matches!(hir[*callee].kind, ExprKind::System(_))
                    && args.iter().all(|arg| match arg {
                        Arg::Positional(Some(arg)) => self.constant(frame, *arg),
                        _ => false,
                    })
            }
            _ => false,
        }
    }

    fn comparison(&mut self, frame: &Frame, lhs: ExprId, rhs: ExprId) {
        let (Some(left), Some(right)) = (self.range(frame, lhs), self.range(frame, rhs)) else {
            return;
        };
        // The operands agree if some width is in both ranges.
        let (source, target, narrow, wide) = match () {
            _ if left.room < right.least => (lhs, rhs, left.own, right.least),
            _ if right.room < left.least => (rhs, lhs, right.own, left.least),
            _ => return,
        };
        let hir = &self.elaboration.design()[frame.file];
        self.report(Width {
            file: frame.file,
            kind: WidthKind::Compare,
            source: hir[source].span,
            target: hir[target].span,
            change: Change::Resized {
                source: narrow,
                target: wide,
            },
            streamed: None,
            path: frame.path.clone(),
        });
    }

    /// Each shift in `value` that shifts out every bit it is computed at,
    /// given to something of type `target`: the wider of the two widths.
    fn given_shifts(&mut self, frame: &Frame, target: &Ty, value: ExprId) {
        let own = self.walked.expr_type(value).width();
        if let (Some(target), Some(own)) = (target.width(), own) {
            self.shifts(frame, value, target.max(own));
        }
    }

    /// Each shift in `expr`, computed at `width` bits, and in what that
    /// width reaches through it, that shifts out all of them.
    fn shifts(&mut self, frame: &Frame, expr: ExprId, width: u32) {
        let hir = &self.elaboration.design()[frame.file];
        match hir[expr].kind {
            ExprKind::Binary { op, lhs, rhs } => match Operator::of(op) {
                Some(Operator::Context) => {
                    self.shifts(frame, lhs, width);
                    self.shifts(frame, rhs, width);
                }
                Some(Operator::Power) => self.shifts(frame, lhs, width),
                Some(Operator::Shift) => {
                    self.shift(frame, hir[expr].span, rhs, width);
                    self.shifts(frame, lhs, width);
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
                    self.shifts(frame, then_value, width);
                }
                if taken != Some(true) {
                    self.shifts(frame, else_value, width);
                }
            }
            ExprKind::Unary {
                op: PLUS | MINUS | TILDE,
                operand,
            } => self.shifts(frame, operand, width),
            _ => {}
        }
    }

    /// The shift at `at` by `amount`, of an operand computed at `width`
    /// bits, if the amount is a constant that shifts all of them out.
    fn shift(&mut self, frame: &Frame, at: Span, amount: ExprId, width: u32) {
        let Value::Bits(amount) = self.walked.eval(amount) else {
            return;
        };
        if amount.has_unknown() || amount.to_u64().is_some_and(|it| it < u64::from(width)) {
            return;
        }
        self.decided.push(Decided {
            file: frame.file,
            at,
            kind: DecidedKind::Shift { width },
            path: frame.path.clone(),
        });
    }

    /// The comparison of `lhs` and `rhs` by `op`, if its operands' widths
    /// decide its result. A constant on both sides is compared so on
    /// purpose, as a parameter often is.
    fn decided(&mut self, frame: &Frame, op: SyntaxKind, lhs: ExprId, rhs: ExprId) {
        let hir = &self.elaboration.design()[frame.file];
        let Some(at) = hir[lhs].span.cover(hir[rhs].span) else {
            return;
        };
        let kind = match (self.constant(frame, lhs), self.constant(frame, rhs)) {
            (false, false) if self.same(frame, lhs, rhs) => DecidedKind::Same {
                operand: hir[lhs].span,
            },
            (false, true) => match self.against(frame, op, lhs, rhs) {
                Some(kind) => kind,
                None => return,
            },
            (true, false) => match self.against(frame, mirrored(op), rhs, lhs) {
                Some(kind) => kind,
                None => return,
            },
            _ => return,
        };
        self.decided.push(Decided {
            file: frame.file,
            at,
            kind,
            path: frame.path.clone(),
        });
    }

    /// `operand op constant`, if `constant` decides it: a literal 0 that
    /// an unsigned `operand` is never below, or a constant outside what
    /// `operand` holds.
    fn against(
        &self,
        frame: &Frame,
        op: SyntaxKind,
        operand: ExprId,
        constant: ExprId,
    ) -> Option<DecidedKind> {
        let hir = &self.elaboration.design()[frame.file];
        let (Ty::Packed(own), Ty::Packed(theirs)) = (
            self.walked.expr_type(operand),
            self.walked.expr_type(constant),
        ) else {
            return None;
        };
        let Value::Bits(value) = self.walked.eval(constant) else {
            return None;
        };
        if value.has_unknown() {
            return None;
        }
        let signed = own.signed && theirs.signed;
        // A parameter that is 0 at one instance's values is often the
        // first of a list, as a base address is; a literal 0 is meant.
        if !signed
            && matches!(hir[constant].kind, ExprKind::Literal { .. })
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
            hir[operand].kind,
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
            operand: hir[operand].span,
            constant: hir[constant].span,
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
    fn same(&self, frame: &Frame, a: ExprId, b: ExprId) -> bool {
        let elaboration = self.elaboration;
        let hir = &elaboration.design()[frame.file];
        let constants = self.constant(frame, a) && self.constant(frame, b);
        if constants && self.literal(frame, a) && self.literal(frame, b) {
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
                let names = elaboration.names(frame.file);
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
            ) => name.text == other_name.text && self.same(frame, *base, *other),
            (
                ExprKind::Unary { op, operand },
                ExprKind::Unary {
                    op: other_op,
                    operand: other,
                },
            ) if constants => op == other_op && self.same(frame, *operand, *other),
            (
                ExprKind::Binary { op, lhs, rhs },
                ExprKind::Binary {
                    op: other_op,
                    lhs: other_lhs,
                    rhs: other_rhs,
                },
            ) if constants => {
                op == other_op
                    && self.same(frame, *lhs, *other_lhs)
                    && self.same(frame, *rhs, *other_rhs)
            }
            (
                ExprKind::Select { base, index, range },
                ExprKind::Select {
                    base: other,
                    index: other_index,
                    range: other_range,
                },
            ) => {
                self.same(frame, *base, *other)
                    && self.same(frame, *index, *other_index)
                    && match (range, other_range) {
                        (None, None) => true,
                        (Some((kind, end)), Some((other_kind, other_end))) => {
                            kind == other_kind && self.same(frame, *end, *other_end)
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    /// Whether `expr` is of literals and operators alone, a value no
    /// instance or iteration changes.
    fn literal(&self, frame: &Frame, expr: ExprId) -> bool {
        let hir = &self.elaboration.design()[frame.file];
        match &hir[expr].kind {
            ExprKind::Literal { .. } => true,
            ExprKind::Unary { operand, .. } => self.literal(frame, *operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.literal(frame, *lhs) && self.literal(frame, *rhs)
            }
            _ => false,
        }
    }

    /// A connection whose width differs from its port's, the port as the
    /// body it is built with sizes it.
    fn connection(
        &mut self,
        frame: &Frame,
        definition: SymbolRef,
        body: BodyId,
        port: SymbolId,
        output: bool,
        connection: Bound,
    ) {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let port_type = elaboration.type_of(body, port);
        if let (Bound::Expr(expr), false) = (connection, output) {
            self.given_shifts(frame, &port_type, expr);
        }
        // A name, `.name` or by `.*`, is resolved where the instance
        // stands.
        let (range, at, connected) = match connection {
            Bound::Expr(expr) => (
                self.range(frame, expr),
                design[frame.file][expr].span,
                self.walked.expr_type(expr),
            ),
            Bound::Name(Resolution::Declared(found), span) => {
                let connected = elaboration.symbol_type(frame.body, found);
                (connected.width().map(Range::of), span, connected)
            }
            Bound::Name(..) => return,
        };
        // An input takes its connection's value, and an output gives the
        // port's to it.
        let rounded = match (connection, output) {
            (Bound::Expr(expr), false) => {
                matches!(port_type, Ty::Packed(_)) && self.rounded(frame, expr)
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
            file: frame.file,
            kind: WidthKind::Connection {
                port: design[definition.file][port].name.text.clone(),
                definition: design.symbol(definition).name.text.clone(),
                output,
            },
            source: at,
            target: at,
            change,
            streamed: None,
            path: frame.path.clone(),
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

//! What the built rules read of the operations in what the tops build: a
//! constant select outside the range of what it selects from, and operands
//! of differing signedness.

use astli_sema::typed::{self, TypedBody};
use astli_sema::{
    Arg, Bound, Conversion, ConversionKind, Elaboration, ExprId, ExprKind, FileId, Frame, Operator,
    Packed, Parameter, Resolution, ScopeKind, Shape, StmtKind, SymbolKind, SymbolRef, Ty, Value,
    Walked,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

/// What the built rules read of one file's operations.
#[derive(Debug, Clone, Default)]
pub struct Operations {
    pub selects: Vec<Select>,
    pub mixed: Vec<Mixed>,
}

/// A constant select that reaches outside the range of what it selects from.
#[derive(Debug, Clone)]
pub struct Select {
    /// The select, `v[i]`.
    pub at: Span,
    /// What it selects from, `v`.
    pub base: Span,
    /// The lowest and highest index it reaches.
    pub low: i64,
    pub high: i64,
    /// Whether it is a part-select, rather than one bit or element.
    pub part: bool,
    /// The range of what it selects from, `[left:right]`.
    pub left: i64,
    pub right: i64,
    /// Whether it selects bits, rather than elements.
    pub bits: bool,
    /// Where in the tree it is built, the first place if several build it.
    pub path: Box<str>,
}

/// Operands of differing signedness, which makes the operation on them
/// unsigned, or an unsigned value given to a signed target as wide as it.
#[derive(Debug, Clone)]
pub struct Mixed {
    /// The operation, `a < b`, or the value given.
    pub at: Span,
    pub kind: MixedKind,
    /// Where it is built, the first place if several build it.
    pub path: Box<str>,
}

#[derive(Debug, Clone)]
pub enum MixedKind {
    /// A binary operator, as it is written, or `?:`, and its operands.
    Operands {
        op: &'static str,
        signed: Span,
        unsigned: Span,
    },
    /// An unsigned value given to a signed target as wide as it: what the
    /// target writes, or what it is said to be.
    Given { target: Target },
}

/// What a value is given to.
#[derive(Debug, Clone)]
pub enum Target {
    /// What is written at the span: an assignment's left side, or a
    /// declared name.
    Written(Span),
    /// The input `port` of an instance of `definition`.
    Port {
        port: Box<str>,
        definition: Box<str>,
    },
    /// What the output `port` of an instance of `definition` drives, its
    /// connection, which the value is.
    Output {
        port: Box<str>,
        definition: Box<str>,
    },
    /// The input `formal` of the subroutine `subroutine`.
    Argument {
        formal: Box<str>,
        subroutine: Box<str>,
    },
    /// What the function `function` returns.
    Return { function: Box<str> },
}

/// What the built rules read of each file's operations, by the file's
/// index, of what [`Walk`] found in each frame, once however many bodies
/// build each.
pub(crate) fn by_file(
    files: usize,
    walked: impl Iterator<Item = (FileId, Operations)>,
) -> Vec<Operations> {
    let mut by_file = vec![Operations::default(); files];
    let mut seen = FxHashSet::default();
    for (file, found) in walked {
        let into = &mut by_file[file.index()];
        for select in found.selects {
            if seen.insert((file, select.at, 0)) {
                into.selects.push(select);
            }
        }
        for mixed in found.mixed {
            let kind = 1 + u8::from(matches!(mixed.kind, MixedKind::Given { .. }));
            if seen.insert((file, mixed.at, kind)) {
                into.mixed.push(mixed);
            }
        }
    }
    by_file
}

/// The variables a `for` assigns in its header rather than declares, each
/// a loop's variable as much as one it declares.
pub(crate) fn counters(elaboration: &Elaboration) -> FxHashSet<SymbolRef> {
    let design = elaboration.design();
    let mut counters = FxHashSet::default();
    for (file, hir) in design.files() {
        for (_, stmt) in hir.stmts() {
            let StmtKind::For { header, .. } = &stmt.kind else {
                continue;
            };
            for &init in &header.init {
                if let ExprKind::Assign { lhs, .. } = hir[init].kind
                    && let Some(Resolution::Declared(at)) = design.names(file).expr(lhs)
                {
                    counters.insert(at);
                }
            }
        }
    }
    counters
}

/// The operations of one frame the built rules report, among those and the
/// conversions it is given: the conversions first, as what each value is
/// given to sizes the operation it is.
pub(crate) struct Walk<'a> {
    elaboration: &'a Elaboration,
    frame: &'a Frame,
    walked: &'a Walked<'a>,
    counters: &'a FxHashSet<SymbolRef>,
    /// How many of the low bits of a value of the frame are kept: as many
    /// as what it is given to has, and of an operand of an arithmetic or
    /// bitwise operator, as many as of the operation, whose low bits only
    /// its operands' low bits make.
    kept: FxHashMap<ExprId, u32>,
    found: Operations,
}

impl<'a> Walk<'a> {
    /// A walk of `frame`, which `walked` is of and keeps the types and
    /// values of, given the design's [`counters`].
    pub(crate) fn new(
        elaboration: &'a Elaboration,
        frame: &'a Frame,
        walked: &'a Walked<'a>,
        counters: &'a FxHashSet<SymbolRef>,
    ) -> Walk<'a> {
        Walk {
            elaboration,
            frame,
            walked,
            counters,
            kept: FxHashMap::default(),
            found: Operations::default(),
        }
    }

    /// What it found, for [`by_file`].
    pub(crate) fn finish(self) -> (FileId, Operations) {
        (self.frame.file, self.found)
    }

    /// The operations the frame evaluates, each before its operands, as how
    /// much of it is kept says how much of them is.
    pub(crate) fn operations(&mut self, body: &TypedBody) {
        for (_, expr) in body.exprs().rev().filter(|(_, it)| it.stands.evaluated()) {
            self.operation(body, expr);
        }
    }

    fn operation(&mut self, body: &TypedBody, expr: &typed::Expr) {
        let kept = self.kept.get(&expr.hir).copied();
        match expr.kind {
            typed::ExprKind::Select { base, index, range } => {
                let range = range.map(|(op, end)| (op, body[end].hir));
                self.select(expr, &body[base], body[index].hir, range)
            }
            // The operands of an arithmetic or bitwise operator, or of a
            // comparison, are taken at one type, signed only if both are.
            typed::ExprKind::Binary { op, lhs, rhs }
                if matches!(
                    Operator::of(op),
                    Some(Operator::Context | Operator::Compare)
                ) =>
            {
                let spelled = op.punctuation_text().unwrap_or("?");
                let reads = match op {
                    LT | LT_EQ | GT | GT_EQ | SLASH | PERCENT => Reads::Order,
                    _ if Operator::of(op) == Some(Operator::Compare) => Reads::Bits,
                    _ => Reads::Low(kept),
                };
                let (lhs, rhs) = (&body[lhs], &body[rhs]);
                if let Reads::Low(Some(kept)) = reads {
                    self.keep(lhs.hir, kept);
                    self.keep(rhs.hir, kept);
                }
                self.operands(expr, spelled, reads, lhs, rhs);
            }
            typed::ExprKind::Binary {
                op: LT_LT | LT_LT_LT,
                lhs: operand,
                ..
            }
            | typed::ExprKind::Unary {
                op: PLUS | MINUS | TILDE,
                operand,
            } => {
                if let Some(kept) = kept {
                    self.keep(body[operand].hir, kept);
                }
            }
            typed::ExprKind::Conditional {
                then_value,
                else_value,
                ..
            } => {
                let (then_value, else_value) = (&body[then_value], &body[else_value]);
                if let Some(kept) = kept {
                    self.keep(then_value.hir, kept);
                    self.keep(else_value.hir, kept);
                }
                self.operands(expr, "?:", Reads::Low(kept), then_value, else_value);
            }
            _ => {}
        }
    }

    /// Keeps the low `width` bits of `expr`, and of what a cast in it casts,
    /// as many of them as the cast keeps.
    fn keep(&mut self, mut expr: ExprId, mut width: u32) {
        let hir = &self.elaboration.design()[self.frame.file];
        loop {
            self.kept.insert(expr, width);
            let ExprKind::Cast { operand, .. } = hir[expr].kind else {
                return;
            };
            if let Some(cast) = self.walked.expr_type(expr).width() {
                width = width.min(cast);
            }
            expr = operand;
        }
    }

    /// `a` and `b`, the operands of `op` in `expr`, which `reads` so, where
    /// one is signed and the other not, so that the signed one is read as
    /// unsigned. A fill takes the other's signedness, and a signed constant
    /// that is not negative reads the same either way.
    fn operands(
        &mut self,
        expr: &typed::Expr,
        op: &'static str,
        reads: Reads,
        a: &typed::Expr,
        b: &typed::Expr,
    ) {
        let (Ty::Packed(of_a), Ty::Packed(of_b)) = (&a.own, &b.own) else {
            return;
        };
        if of_a.signed == of_b.signed {
            return;
        }
        let hir = &self.elaboration.design()[self.frame.file];
        if hir[a.hir].kind.is_fill() || hir[b.hir].kind.is_fill() {
            return;
        }
        let (signed, unsigned) = match of_a.signed {
            true => (a.hir, b.hir),
            false => (b.hir, a.hir),
        };
        let (narrow, wide) = match of_a.signed {
            true => (of_a.width, of_b.width),
            false => (of_b.width, of_a.width),
        };
        // Read as unsigned, the signed operand differs only in the bits it
        // is extended to with zeros where it would be with its sign.
        let differs = match reads {
            Reads::Order => true,
            Reads::Bits => narrow < wide,
            // A mask keeps no more bits than it has, `flags & 'h80`.
            Reads::Low(_)
                if op == "&" && self.mask(unsigned).is_some_and(|mask| mask <= narrow) =>
            {
                false
            }
            Reads::Low(kept) => narrow < kept.unwrap_or(wide),
        };
        if !differs || self.not_negative(signed) {
            return;
        }
        self.found.mixed.push(Mixed {
            at: hir[expr.hir].span,
            kind: MixedKind::Operands {
                op,
                signed: hir[signed].span,
                unsigned: hir[unsigned].span,
            },
            path: self.frame.path.clone(),
        });
    }

    /// How many bits `expr` needs, where it is a constant with neither an
    /// `x` nor a `z`.
    fn mask(&self, expr: ExprId) -> Option<u32> {
        match self.walked.eval(expr) {
            Value::Bits(bits) if !bits.has_unknown() => Some(bits.needed()),
            _ => None,
        }
    }

    /// Whether `expr` is a constant that is not negative, or one sema
    /// cannot evaluate, which may well not be either. One with an `x` or a
    /// `z` is no number to be negative.
    fn not_negative(&self, expr: ExprId) -> bool {
        let hir = &self.elaboration.design()[self.frame.file];
        match hir[expr].kind {
            // A power of two that scales a count, `1 << size`.
            ExprKind::Binary {
                op: LT_LT | LT_LT_LT | GT_GT | GT_GT_GT | STAR_STAR,
                lhs,
                ..
            } if self.not_negative(lhs) => return true,
            // A sum or a product of counts, `$clog2(n) + 1`.
            ExprKind::Binary {
                op: PLUS | STAR,
                lhs,
                rhs,
            } if self.not_negative(lhs) && self.not_negative(rhs) => return true,
            // A count, `$bits(t)` or `queue.size()`.
            ExprKind::Call { callee, .. } => match &hir[callee].kind {
                ExprKind::System(name)
                    if matches!(&**name, "$bits" | "$clog2" | "$countones" | "$size") =>
                {
                    return true;
                }
                ExprKind::Member { name, .. } if matches!(&*name.text, "size" | "num") => {
                    return true;
                }
                _ => {}
            },
            ExprKind::Conditional {
                then_value,
                else_value,
                ..
            } if self.not_negative(then_value) && self.not_negative(else_value) => return true,
            // An unsigned value cast to a wider signed type, `int'(count)`,
            // is extended with zeros.
            ExprKind::Cast { operand, .. } => {
                if let (Some(cast), Ty::Packed(from)) = (
                    self.walked.expr_type(expr).width(),
                    self.walked.expr_type(operand),
                ) && !from.signed
                    && from.width < cast
                {
                    return true;
                }
            }
            _ => {}
        }
        match self.walked.eval(expr) {
            Value::Bits(bits) => bits.has_unknown() || !bits.is_negative(),
            Value::Unknown(_) => self.constant(expr),
            _ => false,
        }
    }

    /// Whether `expr` is a constant: of literals, parameters, enum members
    /// and genvars, and names sema cannot see, which may be any of those. A
    /// loop's variable counts, as a loop with constant bounds is unrolled
    /// into one constant per iteration.
    fn constant(&self, expr: ExprId) -> bool {
        let elaboration = self.elaboration;
        let file = self.frame.file;
        let hir = &elaboration.design()[file];
        let all = |exprs: &[ExprId]| exprs.iter().all(|&expr| self.constant(expr));
        match &hir[expr].kind {
            ExprKind::Literal { .. } => true,
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match elaboration.names(file).expr(expr)
            {
                Some(Resolution::Declared(at)) => match elaboration.design().symbol(at).kind {
                    SymbolKind::Parameter(Parameter { is_type: false, .. })
                    | SymbolKind::EnumMember { .. }
                    | SymbolKind::Genvar(_) => true,
                    SymbolKind::Variable(_) => {
                        let home = elaboration.design().symbol(at).scope;
                        elaboration.design()[at.file][home].kind == ScopeKind::Loop
                            || self.counters.contains(&at)
                    }
                    _ => false,
                },
                Some(Resolution::Unknown) => true,
                _ => false,
            },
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

    /// An unsigned value given to a signed target as wide as it, whose top
    /// bit becomes the target's sign, and the width of what each value is
    /// given to. A constant sema knows is a pattern of bits its author
    /// chose, and what a class holds or a branch a constant condition rules
    /// out is not evaluated.
    pub(crate) fn conversion(&mut self, conversion: Conversion) {
        if conversion.in_class || conversion.unevaluated {
            return;
        }
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let file = self.frame.file;
        let hir = &design[file];
        let (value, target, to) = match conversion.kind {
            ConversionKind::Assign {
                op: EQ | LT_EQ,
                lhs,
                rhs,
            } => (
                rhs,
                self.walked.expr_type(lhs),
                Target::Written(hir[lhs].span),
            ),
            ConversionKind::Init { symbol, value } => {
                let target = elaboration.symbol_type(self.frame.body, SymbolRef { file, symbol });
                (value, target, Target::Written(hir[symbol].name.span))
            }
            ConversionKind::Connection {
                definition,
                body,
                port,
                output,
                connection: Bound::Expr(connection),
                ..
            } => {
                let ty = elaboration.type_of(body, port);
                if output {
                    // The port's value is given to its connection.
                    let into = self.walked.expr_type(connection);
                    if given(&ty, &into) {
                        self.found.mixed.push(Mixed {
                            at: hir[connection].span,
                            kind: MixedKind::Given {
                                target: Target::Output {
                                    port: design[definition.file][port].name.text.clone(),
                                    definition: design.symbol(definition).name.text.clone(),
                                },
                            },
                            path: self.frame.path.clone(),
                        });
                    }
                    return;
                }
                let to = Target::Port {
                    port: design[definition.file][port].name.text.clone(),
                    definition: design.symbol(definition).name.text.clone(),
                };
                (connection, ty, to)
            }
            ConversionKind::Argument {
                subroutine,
                formal,
                value,
            } => {
                let at = SymbolRef {
                    file: subroutine.file,
                    symbol: formal,
                };
                let to = Target::Argument {
                    formal: design[subroutine.file][formal].name.text.clone(),
                    subroutine: design.symbol(subroutine).name.text.clone(),
                };
                (value, elaboration.symbol_type(self.frame.body, at), to)
            }
            ConversionKind::Return { function, value } => {
                let at = SymbolRef {
                    file,
                    symbol: function,
                };
                let to = Target::Return {
                    function: hir[function].name.text.clone(),
                };
                (value, elaboration.symbol_type(self.frame.body, at), to)
            }
            _ => return,
        };
        if let Some(width) = target.width() {
            self.keep(value, width);
        }
        if hir[value].kind.is_fill() || matches!(self.walked.eval(value), Value::Bits(_)) {
            return;
        }
        if !given(&self.walked.expr_type(value), &target) {
            return;
        }
        self.found.mixed.push(Mixed {
            at: hir[value].span,
            kind: MixedKind::Given { target: to },
            path: self.frame.path.clone(),
        });
    }

    /// A select whose constant indices reach outside the range of what it
    /// selects from. A constant unpacked array's is `check`'s to report,
    /// and what sema cannot evaluate is silent.
    fn select(
        &mut self,
        expr: &typed::Expr,
        base: &typed::Expr,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    ) {
        let (left, right, bits) = match &base.own {
            Ty::Packed(packed) => match bounds(packed) {
                Some(bounds) => bounds,
                None => return,
            },
            Ty::Array(array) if !matches!(self.walked.eval(base.hir), Value::Array(_)) => {
                (array.left, array.right, false)
            }
            _ => return,
        };
        let Some((low, high)) = self.walked.reaches(index, range) else {
            return;
        };
        if low >= left.min(right) && high <= left.max(right) {
            return;
        }
        // `[W-1:0]` with `W` at 0 is `[-1:0]`, and `W-1` of an unsigned `W`
        // at 0 wraps past what an `int` holds: a width left at a
        // placeholder default no instance builds, not a design's.
        if (left.min(right), left.max(right)) == (-1, 0)
            || low < i64::from(i32::MIN)
            || high > i64::from(i32::MAX)
        {
            return;
        }
        let hir = &self.elaboration.design()[self.frame.file];
        self.found.selects.push(Select {
            at: hir[expr.hir].span,
            base: hir[base.hir].span,
            low,
            high,
            part: range.is_some(),
            left,
            right,
            bits,
            path: self.frame.path.clone(),
        });
    }
}

/// How an operator reads its operands.
#[derive(Clone, Copy)]
enum Reads {
    /// As numbers in an order: a relation, a division.
    Order,
    /// Bit by bit at the wider one's width: an equality.
    Bits,
    /// As many low bits of each as are kept of the operation, where that is
    /// known: an arithmetic or bitwise operator, `?:`.
    Low(Option<u32>),
}

/// Whether `source` is unsigned and `target` signed and as wide as it.
fn given(source: &Ty, target: &Ty) -> bool {
    matches!(
        (source, target),
        (Ty::Packed(source), Ty::Packed(target))
            if !source.signed && target.signed && source.width == target.width
    )
}

/// The range a select of `packed` indexes, and whether it selects bits: a
/// vector's, a packed array's outermost dimension, a packed struct's bits
/// numbered from 0, an enum's base type's. A single bit has none.
fn bounds(packed: &Packed) -> Option<(i64, i64, bool)> {
    match &packed.shape {
        Shape::Vector { left, right } => Some((*left, *right, true)),
        Shape::Array { left, right, .. } => Some((*left, *right, false)),
        Shape::Struct(_) => Some((i64::from(packed.width) - 1, 0, true)),
        Shape::Enum(ty) => bounds(&ty.base),
        Shape::Scalar => None,
    }
}

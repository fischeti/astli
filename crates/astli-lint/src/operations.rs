//! What the built rules read of the operations in what the tops build: a
//! constant select outside the range of what it selects from.

use astli_sema::{
    Elaboration, ExprId, FileId, Frame, Operation, OperationKind, Packed, Shape, Ty, Value, Walked,
};
use astli_syntax::SyntaxKind;
use astli_text::Span;
use rustc_hash::FxHashSet;

/// What the built rules read of one file's operations.
#[derive(Debug, Clone, Default)]
pub struct Operations {
    pub selects: Vec<Select>,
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
            if seen.insert((file, select.at)) {
                into.selects.push(select);
            }
        }
    }
    by_file
}

/// The operations of one frame the built rules report, among those it is
/// given.
pub(crate) struct Walk<'a> {
    elaboration: &'a Elaboration,
    frame: &'a Frame,
    walked: &'a Walked<'a>,
    found: Operations,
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
            found: Operations::default(),
        }
    }

    /// What it found, for [`by_file`].
    pub(crate) fn finish(self) -> (FileId, Operations) {
        (self.frame.file, self.found)
    }

    /// What a class holds is not evaluated, nor what a branch a constant
    /// condition rules out holds, as one parameter's value or another's
    /// guards it.
    pub(crate) fn operation(&mut self, operation: Operation) {
        if operation.in_class || operation.unevaluated {
            return;
        }
        if let OperationKind::Select {
            expr,
            base,
            index,
            range,
        } = operation.kind
        {
            self.select(expr, base, index, range);
        }
    }

    /// A select whose constant indices reach outside the range of what it
    /// selects from. A constant unpacked array's is `check`'s to report,
    /// and what sema cannot evaluate is silent.
    fn select(
        &mut self,
        expr: ExprId,
        base: ExprId,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    ) {
        let (left, right, bits) = match self.walked.expr_type(base) {
            Ty::Packed(packed) => match bounds(&packed) {
                Some(bounds) => bounds,
                None => return,
            },
            Ty::Array(array) if !matches!(self.walked.eval(base), Value::Array(_)) => {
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
            at: hir[expr].span,
            base: hir[base].span,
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

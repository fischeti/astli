//! Assignment patterns, `'{…}`: a value for each member of a struct or
//! element of an array, by position, by name or index, by type, or by
//! default; and concatenations assigned to an unpacked array.

use std::sync::Arc;

use astli_syntax::SyntaxKind::*;

use super::expr::ELEMENTS;
use super::{Cx, Elaboration};
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::{ArrayTy, DynamicTy, Packed, Shape, StructTy, Ty};
use crate::value::{Bits, Value};

/// What a pattern fills: one slot per member or element, and what the
/// slots' values make together.
struct Slots {
    tys: Vec<Ty>,
    /// A struct's member names; empty for an array.
    names: Vec<Box<str>>,
    /// An array's bounds, which an index key counts from.
    bounds: Option<(i64, i64)>,
    whole: Whole,
}

/// What fills a slot of a pattern: an item assigned to it, or a default
/// given to it.
#[derive(Clone, Copy, PartialEq)]
enum Filler {
    Assign(ExprId),
    Default(ExprId),
}

enum Whole {
    /// Bits side by side, the first slot most significant.
    Packed {
        signed: bool,
    },
    Array,
    Struct,
}

impl Elaboration {
    /// The value of the pattern `items` as a value of type `target`, each
    /// slot it leaves out given `inherited`, a default from a pattern around
    /// it.
    pub(super) fn pattern(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        target: &Ty,
    ) -> Value {
        let Some(slots) = self.slots(cx, items, target) else {
            return Value::Unknown;
        };
        let Some(values) = self.fill(cx, items, inherited, &slots) else {
            return Value::Unknown;
        };
        match slots.whole {
            Whole::Packed { signed } => {
                let mut parts = Vec::new();
                for value in values {
                    match value {
                        Value::Bits(bits) => parts.push(bits),
                        _ => return Value::Unknown,
                    }
                }
                Value::Bits(Bits::concat(&parts).with_signed(signed))
            }
            Whole::Array => Value::Array(values.into()),
            Whole::Struct => Value::Struct(values.into()),
        }
    }

    /// The slots the pattern `items` fills as a value of type `target`. A
    /// pattern for a dynamic array or a queue lists its elements, as many
    /// as it has.
    fn slots(&self, cx: Cx, items: &[PatternItem], target: &Ty) -> Option<Slots> {
        let Ty::Dynamic(dynamic) = target else {
            return slots(target);
        };
        if items.iter().any(|item| item.key.is_some()) {
            return None;
        }
        let positional = items.iter().map(|item| item.value).collect();
        match self.replicated(cx, positional)?.len() {
            0 => None,
            size => slots(&Ty::Array(Arc::new(dynamic.sized(size)))),
        }
    }

    /// The value of each slot.
    fn fill(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        slots: &Slots,
    ) -> Option<Vec<Value>> {
        let fillers = self.fillers(cx, items, inherited, slots)?;
        (fillers.into_iter().zip(&slots.tys))
            .map(|(filler, ty)| match filler? {
                Filler::Assign(value) => Some(self.eval_assign(cx, value, ty)),
                Filler::Default(value) => Some(self.defaulted(cx, value, ty)),
            })
            .collect()
    }

    /// What fills each slot, `None` for one nothing fills; `None` in all
    /// where an item fits none.
    fn fillers(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        slots: &Slots,
    ) -> Option<Vec<Option<Filler>>> {
        let hir = &self.design[cx.file];
        let positional: Vec<ExprId> = (items.iter())
            .filter(|item| item.key.is_none())
            .map(|item| item.value)
            .collect();
        if !positional.is_empty() {
            if positional.len() != items.len() {
                return None;
            }
            let positional = self.replicated(cx, positional)?;
            if positional.len() != slots.tys.len() {
                return None;
            }
            return Some(
                (positional.into_iter())
                    .map(|value| Some(Filler::Assign(value)))
                    .collect(),
            );
        }

        let mut fillers: Vec<Option<Filler>> = vec![None; slots.tys.len()];
        let mut by_type: Vec<(Ty, ExprId)> = Vec::new();
        let mut default = inherited;
        for item in items {
            let key = item.key.expect("positional items were handled");
            if let ExprKind::Keyword(DEFAULT_KW) = hir[key].kind {
                default = Some(item.value);
                continue;
            }
            // A member's name first, then an index, then a type.
            let named = match &hir[key].kind {
                ExprKind::Name(name) => slots.names.iter().position(|it| it == name),
                _ => None,
            };
            let indexed = match (named, slots.bounds) {
                (None, Some((left, right))) if self.is_value(cx, key) => {
                    let index = self.integer(cx, key)?;
                    let position = match left <= right {
                        true => index - left,
                        false => left - index,
                    };
                    let position = usize::try_from(position).ok()?;
                    Some(position).filter(|&position| position < fillers.len())
                }
                _ => named,
            };
            match indexed {
                Some(slot) => fillers[slot] = Some(Filler::Assign(item.value)),
                // A value that names no member and indexes nothing is an
                // error the pattern's compiler reports.
                None if self.is_value(cx, key) => return None,
                None => match self.type_or_expr(cx, key) {
                    Ty::Unknown => return None,
                    ty => by_type.push((ty, item.value)),
                },
            }
        }
        for (filler, ty) in fillers.iter_mut().zip(&slots.tys) {
            if filler.is_some() {
                continue;
            }
            // The last key of a type wins, as a later item overrides.
            *filler = match by_type.iter().rev().find(|(it, _)| it == ty) {
                Some((_, value)) => Some(Filler::Assign(*value)),
                None => default.map(Filler::Default),
            };
        }
        Some(fillers)
    }

    /// `default: value` given to a slot of type `ty`: assigned to it if it
    /// is a vector or of the value's own type, and to each of its members or
    /// elements otherwise.
    fn defaulted(&self, cx: Cx, value: ExprId, ty: &Ty) -> Value {
        match self.spreads(cx, value, ty) {
            true => self.pattern(cx, &[], Some(value), ty),
            false => self.eval_assign(cx, value, ty),
        }
    }

    /// Whether `default: value` given to a slot of type `ty` is given to
    /// each of its members or elements rather than to it.
    fn spreads(&self, cx: Cx, value: ExprId, ty: &Ty) -> bool {
        let aggregate = match ty {
            Ty::Packed(packed) => matches!(packed.shape, Shape::Array { .. } | Shape::Struct(_)),
            Ty::Array(_) | Ty::Struct(_) => true,
            _ => false,
        };
        aggregate && self.self_type(cx, value) != *ty
    }

    /// Each item of the pattern `items`, given as a value of type `target`
    /// with `inherited` the default around it, and the type of each slot it
    /// fills: once per type, as a default fills slots of many. An item that
    /// fills no slot, or of a pattern whose slots sema cannot tell, fills
    /// one of no type sema knows.
    pub(super) fn pattern_items(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        target: &Ty,
        f: &mut dyn FnMut(ExprId, &Ty),
    ) {
        let slots = self.slots(cx, items, target);
        let fillers = (slots.as_ref()).and_then(|slots| self.fillers(cx, items, inherited, slots));
        let mut given: Vec<(Filler, &Ty)> = Vec::new();
        if let (Some(slots), Some(fillers)) = (&slots, &fillers) {
            for (filler, ty) in fillers.iter().zip(&slots.tys) {
                if let Some(filler) = *filler
                    && !given.contains(&(filler, ty))
                {
                    given.push((filler, ty));
                }
            }
        }
        for &(filler, ty) in &given {
            match filler {
                Filler::Default(value) if self.spreads(cx, value, ty) => {
                    self.pattern_items(cx, &[], Some(value), ty, f)
                }
                Filler::Assign(value) | Filler::Default(value) => f(value, ty),
            }
        }
        for item in items {
            let filled = |(filler, _): &(Filler, &Ty)| match filler {
                Filler::Assign(value) | Filler::Default(value) => *value == item.value,
            };
            if !given.iter().any(filled) {
                f(item.value, &Ty::Unknown);
            }
        }
    }

    /// Whether `expr` is a value rather than a type.
    pub(super) fn is_value(&self, cx: Cx, expr: ExprId) -> bool {
        let hir = &self.design[cx.file];
        match &hir[expr].kind {
            ExprKind::Type(_) | ExprKind::Keyword(_) => false,
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match self.resolution(cx, expr) {
                Some(Resolution::Declared(at)) => !matches!(
                    &self.design.symbol(at).kind,
                    SymbolKind::Typedef(_) | SymbolKind::Parameter(Parameter { is_type: true, .. })
                ),
                _ => true,
            },
            _ => true,
        }
    }

    /// The items of `'{n{a, b}}` repeated, or `items` as they are.
    fn replicated(&self, cx: Cx, items: Vec<ExprId>) -> Option<Vec<ExprId>> {
        let hir = &self.design[cx.file];
        let [single] = items.as_slice() else {
            return Some(items);
        };
        let ExprKind::Replication { count, concat } = hir[*single].kind else {
            return Some(items);
        };
        let ExprKind::Concat(parts) = &hir[concat].kind else {
            return None;
        };
        let count = usize::try_from(self.count(cx, count)?).ok()?;
        if count.checked_mul(parts.len())? > ELEMENTS as usize {
            return None;
        }
        Some(parts.repeat(count))
    }

    /// `{a, b}` assigned to a dynamic array or a queue: an element each, but
    /// for a part that is itself an unpacked array of such elements, which
    /// gives each of its own.
    pub(super) fn dynamic_concat(&self, cx: Cx, parts: &[ExprId], dynamic: &DynamicTy) -> Value {
        let nested = matches!(dynamic.element, Ty::Array(_) | Ty::Dynamic(_));
        let mut values = Vec::new();
        for &part in parts {
            match self.self_type(cx, part) {
                Ty::Array(_) | Ty::Dynamic(_) if !nested => match self.eval_self(cx, part) {
                    Value::Array(elements) => values.extend(
                        (elements.iter()).map(|it| self.convert(it.clone(), &dynamic.element)),
                    ),
                    _ => return Value::Unknown,
                },
                _ => values.push(self.eval_assign(cx, part, &dynamic.element)),
            }
            if values.len() as u64 > ELEMENTS {
                return Value::Unknown;
            }
        }
        Value::Array(values.into())
    }

    /// `{a, b}` assigned to an unpacked array: an element each.
    pub(super) fn unpacked_concat(&self, cx: Cx, parts: &[ExprId], array: &ArrayTy) -> Value {
        let size = array.left.abs_diff(array.right) + 1;
        if parts.len() as u64 != size {
            return Value::Unknown;
        }
        let values = (parts.iter()).map(|&part| self.eval_assign(cx, part, &array.element));
        Value::Array(values.collect())
    }
}

/// The slots a pattern for a value of type `target` fills.
fn slots(target: &Ty) -> Option<Slots> {
    let elements = |left: i64, right: i64, element: Ty, whole: Whole| {
        let size = left.abs_diff(right) + 1;
        (size <= ELEMENTS).then(|| Slots {
            tys: vec![element; size as usize],
            names: Vec::new(),
            bounds: Some((left, right)),
            whole,
        })
    };
    let members = |ty: &StructTy, whole: Whole| {
        (!ty.union).then(|| Slots {
            tys: ty.members.iter().map(|member| member.ty.clone()).collect(),
            names: ty
                .members
                .iter()
                .map(|member| member.name.clone())
                .collect(),
            bounds: None,
            whole,
        })
    };
    match target {
        Ty::Packed(packed) => {
            let whole = Whole::Packed {
                signed: packed.signed,
            };
            match &packed.shape {
                Shape::Vector { left, right } => {
                    let bit = Ty::Packed(Packed::scalar(false, packed.four_state));
                    elements(*left, *right, bit, whole)
                }
                Shape::Array {
                    left,
                    right,
                    element,
                } => elements(*left, *right, Ty::Packed((**element).clone()), whole),
                Shape::Struct(ty) => members(ty, whole),
                Shape::Scalar | Shape::Enum(_) => None,
            }
        }
        Ty::Array(array) => elements(array.left, array.right, array.element.clone(), Whole::Array),
        Ty::Struct(ty) => members(ty, Whole::Struct),
        _ => None,
    }
}

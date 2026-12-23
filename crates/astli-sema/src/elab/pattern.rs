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
use crate::unknown::Reason;
use crate::value::{self, Bits, Value};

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
        let slots = match self.slots(cx, items, target) {
            Ok(slots) => slots,
            Err(reason) => return Value::unknown(reason),
        };
        let values = match self.fill(cx, items, inherited, &slots) {
            Ok(values) => values,
            Err(reason) => return Value::unknown(reason),
        };
        match slots.whole {
            Whole::Packed { signed } => {
                let mut parts = Vec::new();
                for value in values {
                    match value {
                        Value::Bits(bits) => parts.push(bits),
                        value => return value::derived([&value], Reason::Invalid),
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
    fn slots(&self, cx: Cx, items: &[PatternItem], target: &Ty) -> Result<Slots, Reason> {
        let Ty::Dynamic(dynamic) = target else {
            return slots(target);
        };
        if items.iter().any(|item| item.key.is_some()) {
            return Err(Reason::Invalid);
        }
        let positional = items.iter().map(|item| item.value).collect();
        match self.replicated(cx, positional)?.len() {
            0 => Err(Reason::Invalid),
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
    ) -> Result<Vec<Value>, Reason> {
        let fillers = self.fillers(cx, items, inherited, slots)?;
        (fillers.into_iter().zip(&slots.tys))
            .map(|(filler, ty)| match filler {
                Some(Filler::Assign(value)) => Ok(self.eval_assign(cx, value, ty)),
                Some(Filler::Default(value)) => Ok(self.defaulted(cx, value, ty)),
                // A slot no item fills is an error the pattern's compiler
                // reports.
                None => Err(Reason::Invalid),
            })
            .collect()
    }

    /// What fills each slot, `None` for one nothing fills; why not where an
    /// item fits none.
    fn fillers(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        slots: &Slots,
    ) -> Result<Vec<Option<Filler>>, Reason> {
        let hir = &self.design[cx.file];
        let positional: Vec<ExprId> = (items.iter())
            .filter(|item| item.key.is_none())
            .map(|item| item.value)
            .collect();
        if !positional.is_empty() {
            if positional.len() != items.len() {
                return Err(Reason::Invalid);
            }
            let positional = self.replicated(cx, positional)?;
            if positional.len() != slots.tys.len() {
                return Err(Reason::Invalid);
            }
            return Ok((positional.into_iter())
                .map(|value| Some(Filler::Assign(value)))
                .collect());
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
                    usize::try_from(position)
                        .ok()
                        .filter(|&position| position < fillers.len())
                }
                _ => named,
            };
            match indexed {
                Some(slot) => fillers[slot] = Some(Filler::Assign(item.value)),
                // A value that names no member and indexes nothing is an
                // error the pattern's compiler reports.
                None if self.is_value(cx, key) => return Err(Reason::Invalid),
                None => match self.type_or_expr(cx, key) {
                    Ty::Unknown(why) => return Err(why.reason()),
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
        Ok(fillers)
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
    /// each of its members or elements rather than to it, as a packed
    /// union, whose members share their bits, is.
    fn spreads(&self, cx: Cx, value: ExprId, ty: &Ty) -> bool {
        let aggregate = match ty {
            Ty::Packed(packed) => match &packed.shape {
                Shape::Array { .. } => true,
                Shape::Struct(ty) => !ty.union,
                _ => false,
            },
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
        // An entry each, or what an entry not written reads.
        if let Ty::Associative(array) = target {
            return items.iter().for_each(|item| f(item.value, &array.element));
        }
        let slots = self.slots(cx, items, target);
        let fillers = (slots.as_ref()).map_err(|reason| *reason);
        let fillers = fillers.and_then(|slots| self.fillers(cx, items, inherited, slots));
        let mut given: Vec<(Filler, &Ty)> = Vec::new();
        if let (Ok(slots), Ok(fillers)) = (&slots, &fillers) {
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
                let reason = fillers.as_ref().err().copied();
                f(item.value, &Ty::unknown(reason.unwrap_or(Reason::Invalid)));
            }
        }
    }

    /// Where in a value of type `target` each value the pattern `items`
    /// gives it goes, `inherited` the default around it: the first bit, from
    /// `offset` on, as [`reach`](crate::Elaboration::reach) counts them, the
    /// value and the type of the slot. `None` where sema cannot tell, or a
    /// slot has no fixed size.
    pub(super) fn filled(
        &self,
        cx: Cx,
        items: &[PatternItem],
        inherited: Option<ExprId>,
        target: &Ty,
        offset: u64,
        found: &mut Vec<(u64, ExprId, Ty)>,
    ) -> Option<()> {
        let slots = self.slots(cx, items, target).ok()?;
        let fillers = self.fillers(cx, items, inherited, &slots).ok()?;
        // A packed value's first slot is its most significant.
        let packed = matches!(slots.whole, Whole::Packed { .. });
        let mut at = match packed {
            true => offset + target.bits()?,
            false => offset,
        };
        for (filler, ty) in fillers.into_iter().zip(&slots.tys) {
            let bits = ty.bits()?;
            if packed {
                at -= bits;
            }
            match filler? {
                Filler::Default(value) if self.spreads(cx, value, ty) => {
                    self.filled(cx, &[], Some(value), ty, at, found)?;
                }
                Filler::Assign(value) | Filler::Default(value) => {
                    found.push((at, value, ty.clone()));
                }
            }
            if !packed {
                at += bits;
            }
        }
        Some(())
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
    fn replicated(&self, cx: Cx, items: Vec<ExprId>) -> Result<Vec<ExprId>, Reason> {
        let hir = &self.design[cx.file];
        let [single] = items.as_slice() else {
            return Ok(items);
        };
        let ExprKind::Replication { count, concat } = hir[*single].kind else {
            return Ok(items);
        };
        let ExprKind::Concat(parts) = &hir[concat].kind else {
            return Err(Reason::Invalid);
        };
        let count = usize::try_from(self.count(cx, count)?).map_err(|_| Reason::Budget)?;
        match count.checked_mul(parts.len()) {
            Some(elements) if elements <= ELEMENTS as usize => Ok(parts.repeat(count)),
            _ => Err(Reason::Budget),
        }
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
                    value => return value::derived([&value], Reason::Invalid),
                },
                _ => values.push(self.eval_assign(cx, part, &dynamic.element)),
            }
            if values.len() as u64 > ELEMENTS {
                return Value::unknown(Reason::Budget);
            }
        }
        values.truncate(dynamic.limit.unwrap_or(values.len()));
        Value::Array(values.into())
    }

    /// `{a, b}` assigned to an unpacked array: an element each.
    pub(super) fn unpacked_concat(&self, cx: Cx, parts: &[ExprId], array: &ArrayTy) -> Value {
        let size = array.left.abs_diff(array.right) + 1;
        if parts.len() as u64 != size {
            return Value::unknown(Reason::Invalid);
        }
        let values = (parts.iter()).map(|&part| self.eval_assign(cx, part, &array.element));
        Value::Array(values.collect())
    }
}

/// The slots a pattern for a value of type `target` fills.
fn slots(target: &Ty) -> Result<Slots, Reason> {
    let elements = |left: i64, right: i64, element: Ty, whole: Whole| {
        let size = left.abs_diff(right) + 1;
        if size > ELEMENTS {
            return Err(Reason::Budget);
        }
        Ok(Slots {
            tys: vec![element; size as usize],
            names: Vec::new(),
            bounds: Some((left, right)),
            whole,
        })
    };
    let members = |ty: &StructTy, whole: Whole| match ty.union {
        true => Err(Reason::Unmodelled(Construct::Union)),
        false => Ok(Slots {
            tys: ty.members.iter().map(|member| member.ty.clone()).collect(),
            names: ty
                .members
                .iter()
                .map(|member| member.name.clone())
                .collect(),
            bounds: None,
            whole,
        }),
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
                Shape::Scalar | Shape::Enum(_) => Err(Reason::Invalid),
            }
        }
        Ty::Array(array) => elements(array.left, array.right, array.element.clone(), Whole::Array),
        Ty::Struct(ty) => members(ty, Whole::Struct),
        Ty::Associative(_) => Err(Reason::Unmodelled(Construct::AssociativeArray)),
        Ty::Unknown(why) => Err(why.reason()),
        _ => Err(Reason::Invalid),
    }
}

//! Which values of its selector each item of a `case` statement matches.
//!
//! The selector's values are counted where they are few: an enum's members,
//! or every two-state value of an integral type of at most
//! [`Coverage::WIDEST`] bits. A value is matched as the statement compares
//! it: exactly, with a `casez` or `casex` pattern's wildcard bits, or within
//! a `case … inside` range. A label sema cannot evaluate may match any
//! value, so a reader asking what no item matches gets no answer.

use astli_syntax::SyntaxKind::{self, *};

use super::{BodyId, Cx, Elaboration};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::types::{Packed, Shape, Ty};
use crate::value::{Bit, Bits, Value};

/// Which values of its selector each item of a `case` statement matches,
/// in one body.
#[derive(Debug, Clone)]
pub struct Coverage {
    selector: Selector,
    items: Vec<Option<Matched>>,
}

/// The values a selector may take, each counted by its index.
#[derive(Debug, Clone)]
enum Selector {
    /// An enum's members, in the order declared.
    Members(Vec<SymbolRef>),
    /// Every value of an integral type, each its own index.
    Integral { width: u32, signed: bool },
}

/// The values of its selector one item of a `case` matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    /// A bit per value of the selector, set where a label sema evaluates
    /// matches it.
    known: Vec<u64>,
    /// Whether a label sema cannot evaluate may match values besides these.
    pub partial: bool,
}

/// One value of a `case`'s selector.
#[derive(Debug, Clone, PartialEq)]
pub enum CaseValue {
    /// A member of the selector's enum.
    Member(SymbolRef),
    /// A value of the selector's integral type.
    Bits(Bits),
}

impl Coverage {
    /// The widest integral selector whose values are counted, 65,536 of
    /// them; an enum's members are counted however wide it is.
    pub const WIDEST: u32 = 16;

    /// How many values the selector may take.
    pub fn len(&self) -> usize {
        match &self.selector {
            Selector::Members(members) => members.len(),
            Selector::Integral { width, .. } => 1 << width,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The selector's value at `index`: an enum's members in the order
    /// declared, an integral type's values from 0.
    pub fn value(&self, index: usize) -> CaseValue {
        match &self.selector {
            Selector::Members(members) => CaseValue::Member(members[index]),
            Selector::Integral { width, signed } => {
                CaseValue::Bits(Bits::from_u64(*width, *signed, index as u64))
            }
        }
    }

    /// What each item matches, in the order the statement lists them;
    /// `None` for `default`.
    pub fn items(&self) -> &[Option<Matched>] {
        &self.items
    }

    /// The first value no item matches, `default` aside; `None` where the
    /// items match every value, or one sema cannot evaluate may match the
    /// rest.
    pub fn unmatched(&self) -> Option<CaseValue> {
        let mut union = vec![0u64; self.len().div_ceil(64)];
        for matched in self.items.iter().flatten() {
            if matched.partial {
                return None;
            }
            for (word, known) in union.iter_mut().zip(&matched.known) {
                *word |= known;
            }
        }
        let index = (0..self.len()).find(|&index| union[index / 64] >> (index % 64) & 1 == 0)?;
        Some(self.value(index))
    }
}

impl Matched {
    /// Whether a label sema evaluates matches the value at `index`.
    pub fn contains(&self, index: usize) -> bool {
        self.known[index / 64] >> (index % 64) & 1 == 1
    }

    /// The indices of the values the labels sema evaluates match, in order.
    pub fn values(&self) -> impl Iterator<Item = usize> + '_ {
        (self.known.iter().enumerate()).flat_map(|(at, &word)| {
            (0..64)
                .filter(move |bit| word >> bit & 1 == 1)
                .map(move |bit| at * 64 + bit)
        })
    }
}

/// What one label matches, at the width its `case` compares at.
enum Label {
    /// Each value whose `care` bits are those of `value`.
    Pattern {
        care: u64,
        value: u64,
    },
    /// Each value from `lo` to `hi`, each `None` for `$`.
    Range {
        lo: Option<u64>,
        hi: Option<u64>,
    },
    /// No two-state value: one with an `x` or `z` that is no wildcard.
    Never,
    Unknown,
}

impl Elaboration {
    /// Which values of its selector each item of `stmt`, a `case` written
    /// in `body`, matches. `None` for a `randcase` or a `case … matches`,
    /// a selector that is neither an enum nor integral of at most
    /// [`Coverage::WIDEST`] bits, or one that is a constant: which item
    /// such a `case` takes is the parameters' to decide, and each label of
    /// `case (1'b1)` is a condition.
    pub fn coverage(&self, body: BodyId, stmt: StmtId) -> Option<Coverage> {
        let cx = self.cx(body);
        let hir = &self.design[cx.file];
        let StmtKind::Case {
            keyword,
            inside,
            matches: false,
            selector: Some(selector),
            items,
            ..
        } = &hir[stmt].kind
        else {
            return None;
        };
        if *keyword == RANDCASE_KW || !matches!(self.eval_self(cx, *selector), Value::Unknown(_)) {
            return None;
        }
        let Ty::Packed(packed) = self.self_type(cx, *selector) else {
            return None;
        };
        let (selector_values, values) = match &packed.shape {
            // Wider than a value is held.
            _ if packed.width > 64 => return None,
            Shape::Enum(ty) => {
                let value = |member: SymbolRef| match self.symbol_value(cx, member) {
                    Value::Bits(bits) if !bits.has_unknown() => Some(raw(&bits, packed.width)),
                    _ => None,
                };
                let values: Option<Vec<u64>> = ty.members.iter().map(|&it| value(it)).collect();
                (Selector::Members(ty.members.clone()), values?)
            }
            _ if packed.width <= Coverage::WIDEST => {
                let values = (0..1u64 << packed.width).collect();
                let selector = Selector::Integral {
                    width: packed.width,
                    signed: packed.signed,
                };
                (selector, values)
            }
            _ => return None,
        };
        // The selector and the labels are compared at the widest of them,
        // signed only if all are. A label whose type is unknown is left out,
        // as it widens with zeros, which change no comparison, unless its
        // signing would.
        let labels: Vec<ExprId> = (items.iter().flat_map(|item| &item.labels).copied())
            .filter(|&label| !self.set_type(cx, *selector, &[label]).is_unknown())
            .collect();
        let typed = items.iter().map(|item| item.labels.len()).sum::<usize>() == labels.len();
        let common = match self.set_type(cx, *selector, &labels) {
            Ty::Packed(common) if common.width <= 64 && (typed || !common.signed) => common,
            _ => return None,
        };
        let values: Vec<u64> = (values.iter())
            .map(|&value| extend(value, &packed, &common))
            .collect();
        let words = values.len().div_ceil(64);
        let items = items.iter().map(|item| {
            if item.labels.is_empty() {
                return None;
            }
            let mut matched = Matched {
                known: vec![0; words],
                partial: false,
            };
            for &label in &item.labels {
                let label = self.label(cx, *keyword, *inside, label, &common);
                if let Label::Unknown = label {
                    matched.partial = true;
                    continue;
                }
                for (index, &value) in values.iter().enumerate() {
                    if label.matches(value, &common) {
                        matched.known[index / 64] |= 1 << (index % 64);
                    }
                }
            }
            Some(matched)
        });
        Some(Coverage {
            selector: selector_values,
            items: items.collect(),
        })
    }

    /// What `label` matches, compared at `common` as `keyword` compares,
    /// or as `inside` does.
    fn label(
        &self,
        cx: Cx,
        keyword: SyntaxKind,
        inside: bool,
        label: ExprId,
        common: &Packed,
    ) -> Label {
        let hir = &self.design[cx.file];
        let ty = Ty::Packed(common.clone());
        if inside && let ExprKind::Range { op, lo, hi } = &hir[label].kind {
            if *op != COLON {
                return Label::Unknown;
            }
            let bound = |bound: ExprId| match hir[bound].kind {
                ExprKind::Keyword(DOLLAR) => Ok(None),
                _ => match self.eval_at(cx, bound, &ty) {
                    Value::Bits(bits) if !bits.has_unknown() => Ok(Some(raw(&bits, common.width))),
                    // A bound with an `x` or `z` compares as `x`, which
                    // matches nothing.
                    Value::Bits(_) => Err(Label::Never),
                    _ => Err(Label::Unknown),
                },
            };
            return match (bound(*lo), bound(*hi)) {
                (Ok(lo), Ok(hi)) => Label::Range { lo, hi },
                (Err(Label::Unknown), _) | (_, Err(Label::Unknown)) => Label::Unknown,
                _ => Label::Never,
            };
        }
        let Value::Bits(bits) = self.eval_at(cx, label, &ty) else {
            return Label::Unknown;
        };
        // `inside` and `casex` take an `x` or a `z` as a wildcard, `casez`
        // only a `z`; elsewhere they match only themselves, never a value
        // counted here.
        let (z_wild, x_wild) = match keyword {
            _ if inside => (true, true),
            CASEZ_KW => (true, false),
            CASEX_KW => (true, true),
            _ => (false, false),
        };
        let (mut care, mut value) = (0, 0);
        for index in 0..common.width {
            match bits.bit(index) {
                Bit::Zero => care |= 1 << index,
                Bit::One => {
                    care |= 1 << index;
                    value |= 1 << index;
                }
                Bit::Z if z_wild => {}
                Bit::X if x_wild => {}
                Bit::Z | Bit::X => return Label::Never,
            }
        }
        Label::Pattern { care, value }
    }
}

impl Label {
    /// Whether it matches `value`, of `common`'s width.
    fn matches(&self, value: u64, common: &Packed) -> bool {
        let order = |it: u64| match common.signed {
            true => sign_extend(it, common.width) as i64 as i128,
            false => it as i128,
        };
        match *self {
            Label::Pattern { care, value: bits } => (value ^ bits) & care == 0,
            Label::Range { lo, hi } => {
                lo.is_none_or(|lo| order(lo) <= order(value))
                    && hi.is_none_or(|hi| order(value) <= order(hi))
            }
            Label::Never | Label::Unknown => false,
        }
    }
}

/// The low `width` bits of `bits`, all known, as a number.
fn raw(bits: &Bits, width: u32) -> u64 {
    (0..width.min(bits.width())).fold(0, |raw, index| match bits.bit(index) {
        Bit::One => raw | 1 << index,
        _ => raw,
    })
}

/// `value`, of the selector's type, at the type it is compared at: with
/// its sign bit repeated where all are signed, and zeros elsewhere.
fn extend(value: u64, selector: &Packed, common: &Packed) -> u64 {
    match common.signed {
        true => sign_extend(value, selector.width) & mask(common.width),
        false => value,
    }
}

/// `value`, `width` bits wide, with its top bit repeated to 64.
fn sign_extend(value: u64, width: u32) -> u64 {
    let shift = 64 - width;
    (((value << shift) as i64) >> shift) as u64
}

fn mask(width: u32) -> u64 {
    match width {
        64 => u64::MAX,
        width => (1 << width) - 1,
    }
}

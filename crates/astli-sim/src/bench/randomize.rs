//! `randomize`: draws values for variables until all constraints hold.
//!
//! No solver stands behind it. What a constraint says of a variable by itself,
//! that it is less than something else or among some values, is kept to from the
//! start, which is all there is to most; any other is tried, and if nothing
//! drawn meets it, the run ends and says so.

use std::rc::Rc;

use astli_sema::{Bit, Bits, Ty, Value};
use astli_syntax::SyntaxKind::{self, *};

use super::code::*;
use super::eval::{At, Cx, same, shaped};
use super::run::{Activation, World};

/// How often it draws.
const TRIES: usize = 10_000;

/// Numbers from one to another.
type Range = (i128, i128);

/// What a variable may be.
#[derive(Clone)]
struct May {
    /// By the value of its bits, a signed one from its lowest on. None is a
    /// variable too wide for it.
    range: Option<Range>,
    among: Option<Vec<(Range, Weighs)>>,
}

#[derive(Clone, Copy)]
enum Weighs {
    Each(u64),
    All(u64),
}

/// The constraints of a caller, for the object that it randomizes.
pub struct Extra {
    object: Value,
    at: Activation,
    constraints: Rc<[Constraint]>,
}

impl World {
    /// Calls the `randomize` of an object, for which `constraints` have to hold
    /// too.
    pub fn constrained(
        &mut self,
        cx: Cx,
        (kept, object): &(Place, Expr),
        constraints: &Rc<[Constraint]>,
        call: &Expr,
    ) -> Value {
        let object = self.eval(cx, object);
        let kept = self.place(cx, kept);
        self.poke(&kept, object.clone());
        self.extra.push(Extra {
            object,
            at: cx.at.clone(),
            constraints: constraints.clone(),
        });
        let value = self.eval(cx, call);
        self.extra.pop();
        value
    }

    /// Whether there are values that meet all constraints, which the variables
    /// then have.
    pub fn randomize(&mut self, cx: Cx, of: &Randomize) -> bool {
        let extra = of.object.as_ref().and_then(|object| {
            let object = self.place(cx, object);
            let object = self.read(&object)?;
            let found = self
                .extra
                .iter()
                .rev()
                .find(|it| same(&it.object, &object))?;
            Some((found.at.clone(), found.constraints.clone()))
        });
        let mut all: Vec<(Cx, &Constraint)> = of.constraints.iter().map(|it| (cx, it)).collect();
        if let Some((at, constraints)) = &extra {
            let codes = cx.codes;
            all.extend(constraints.iter().map(|it| (Cx { codes, at }, it)));
        }
        let drawn = &of.drawn;
        let places: Vec<At> = drawn.iter().map(|it| self.place(cx, &it.place)).collect();
        let mut may: Vec<May> = (drawn.iter())
            .map(|it| May {
                range: whole_range(&it.place.ty),
                among: None,
            })
            .collect();
        // What bounds one that is drawn may bound another by it.
        for _ in 0..drawn.len() {
            let ranges: Vec<Option<Range>> = may.iter().map(|it| it.range).collect();
            for (cx, constraint) in all.iter().filter(|it| it.1.when.is_empty()) {
                for (at, says) in &constraint.says {
                    self.narrow(*cx, &mut may[*at], says, &ranges);
                }
            }
        }
        let before: Vec<Option<Value>> = places.iter().map(|at| self.read(at)).collect();
        for _ in 0..TRIES {
            let mut values = Vec::new();
            for (it, may) in drawn.iter().zip(&may) {
                let Some(value) = self.drawn(it, may) else {
                    return false;
                };
                values.push(value);
            }
            // Nobody is told of one that is only tried.
            for (at, value) in places.iter().zip(&values) {
                self.poke(at, value.clone());
            }
            let holds = self.follows(&all, drawn, &places, &may, &mut values)
                && (all.iter()).all(|(cx, it)| {
                    !self.applies(*cx, it) || self.truth(*cx, &it.holds) == Bit::One
                });
            for (at, value) in places.iter().zip(&before) {
                if let Some(value) = value {
                    self.poke(at, value.clone());
                }
            }
            if holds {
                for (at, value) in places.iter().zip(values) {
                    self.set(cx.codes, at, value);
                }
                return true;
            }
        }
        self.fail("no values found that meet these constraints".to_string());
        false
    }

    /// Draws again what a constraint that stands under a condition bounds, as
    /// the values are now. False if there is nothing left to draw.
    fn follows(
        &mut self,
        all: &[(Cx, &Constraint)],
        drawn: &[Drawn],
        places: &[At],
        may: &[May],
        values: &mut [Value],
    ) -> bool {
        if all.iter().all(|it| it.1.when.is_empty()) {
            return true;
        }
        let mut may = may.to_vec();
        for (cx, constraint) in all.iter().filter(|it| !it.1.when.is_empty()) {
            if constraint.says.is_empty() || !self.applies(*cx, constraint) {
                continue;
            }
            for (at, says) in &constraint.says {
                let at = *at;
                let now: Vec<Option<Range>> = (values.iter())
                    .map(|it| number(it).map(|it| (it, it)))
                    .collect();
                self.narrow(*cx, &mut may[at], says, &now);
                let is_in =
                    |(low, high): Range| now[at].is_some_and(|it| low <= it.0 && it.1 <= high);
                if matches!(says, Says::Compares(..)) && may[at].range.is_none_or(is_in) {
                    continue;
                }
                let Some(value) = self.drawn(&drawn[at], &may[at]) else {
                    return false;
                };
                self.poke(&places[at], value.clone());
                values[at] = value;
            }
        }
        true
    }

    fn applies(&mut self, cx: Cx, constraint: &Constraint) -> bool {
        (constraint.when.iter()).all(|(when, is)| (self.truth(cx, when) == Bit::One) == *is)
    }

    /// Keeps `may` to what a constraint says, as the others drawn may be
    /// `others`.
    fn narrow(&mut self, cx: Cx, may: &mut May, says: &Says, others: &[Option<Range>]) {
        let Some(range) = may.range else { return };
        match says {
            Says::Compares(op, than) => {
                let than = match than {
                    Than::Value(than) => number(&self.eval(cx, than)).map(|it| (it, it)),
                    Than::Drawn(other) => others[*other],
                };
                if let Some(than) = than {
                    may.range = Some(compared(range, *op, than));
                }
            }
            // Of several the first decides what is drawn.
            Says::Among(_) if may.among.is_some() => {}
            Says::Among(choices) => {
                let mut among = Vec::new();
                for choice in choices {
                    let mut end = |it: &Option<Expr>, or: i128| match it {
                        Some(it) => number(&self.eval(cx, it)),
                        None => Some(or),
                    };
                    let of = match &choice.of {
                        Among::One(one) => number(&self.eval(cx, one)).map(|it| (it, it)),
                        Among::Range(low, high) => {
                            end(low, range.0).and_then(|low| Some((low, end(high, range.1)?)))
                        }
                    };
                    let weight = match &choice.weight {
                        Some(weight) => number(&self.eval(cx, weight)),
                        None => Some(1),
                    };
                    let weight = weight.and_then(|it| u64::try_from(it).ok()).unwrap_or(0);
                    if let Some(of) = of {
                        among.push(match choice.shared {
                            true => (of, Weighs::All(weight)),
                            false => (of, Weighs::Each(weight)),
                        });
                    }
                }
                may.among = Some(among);
            }
        }
    }

    /// A value that `drawn` may be, if there is any.
    fn drawn(&mut self, drawn: &Drawn, may: &May) -> Option<Value> {
        let (Some(whole), Ty::Packed(ty)) = (may.range, &drawn.place.ty) else {
            let ty = &drawn.place.ty;
            let width = ty.bits().expect("it is made of bits") as u32;
            let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| self.draw()).collect();
            return Some(shaped(&Bits::from_words(width, &words), ty));
        };
        // The values of an enum that are in a range, or how many numbers are.
        let members = |(low, high): Range| {
            let is_in = move |it: &&Value| number(it).is_some_and(|it| low <= it && it <= high);
            drawn.among.iter().map(|it| &it.0).filter(is_in)
        };
        let count = |range: Range| match drawn.among.is_empty() {
            true => (range.1 - range.0 + 1).max(0) as u128,
            false => members(range).count() as u128,
        };
        let range = match &may.among {
            None => whole,
            Some(among) => {
                let weighed = among.iter().map(|&(range, weight)| {
                    let range = (range.0.max(whole.0), range.1.min(whole.1));
                    let weight = match (weight, count(range)) {
                        (_, 0) => 0,
                        (Weighs::All(weight), _) => u128::from(weight),
                        (Weighs::Each(weight), count) => u128::from(weight) * count,
                    };
                    (range, weight)
                });
                let weighed: Vec<(Range, u128)> = weighed.collect();
                let all = weighed.iter().map(|it| it.1).sum();
                let mut left = self.below(all)?;
                let found = weighed.iter().find(|(_, weight)| {
                    let is_it = left < *weight;
                    left = left.saturating_sub(*weight);
                    is_it
                });
                found.expect("it is less than all of them").0
            }
        };
        let at = self.below(count(range))?;
        if !drawn.among.is_empty() {
            return members(range).nth(at as usize).cloned();
        }
        let bits = (range.0 + at as i128) as u64;
        Some(Value::Bits(Bits::from_u64(ty.width, ty.signed, bits)))
    }

    /// A random number less than `all`, if there is one.
    fn below(&mut self, all: u128) -> Option<u128> {
        let word = u128::from(self.draw());
        match all {
            0 => None,
            _ if all <= 1 << 64 => Some(word % all),
            _ => Some((word << 64 | u128::from(self.draw())) % all),
        }
    }
}

fn compared(range: Range, op: SyntaxKind, (low, high): Range) -> Range {
    match op {
        GT => (range.0.max(low + 1), range.1),
        GT_EQ => (range.0.max(low), range.1),
        LT => (range.0, range.1.min(high - 1)),
        LT_EQ => (range.0, range.1.min(high)),
        _ => (range.0.max(low), range.1.min(high)),
    }
}

/// All values of a type of at most 64 bits.
fn whole_range(ty: &Ty) -> Option<Range> {
    match ty {
        Ty::Packed(ty) if ty.width <= 64 => Some(match ty.signed {
            true => (-(1 << (ty.width - 1)), (1 << (ty.width - 1)) - 1),
            false => (0, (1 << ty.width) - 1),
        }),
        _ => None,
    }
}

/// What a value counts.
fn number(value: &Value) -> Option<i128> {
    let bits = value.bits()?;
    match bits.is_signed() {
        true => bits.to_i64().map(i128::from),
        false => bits.to_u64().map(i128::from),
    }
}

/// Whether what a comparison says of a variable of type `own`, taken to type
/// `at` for it, is so of the variable too.
pub fn keeps_order(own: &Ty, at: &Ty) -> bool {
    match (own, at) {
        (Ty::Packed(own), Ty::Packed(at)) => {
            at.width <= 64
                && match (own.signed, at.signed) {
                    (false, true) => own.width < at.width,
                    (true, false) => false,
                    _ => own.width <= at.width,
                }
        }
        _ => false,
    }
}

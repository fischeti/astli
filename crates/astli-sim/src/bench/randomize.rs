//! `std::randomize`: draws values for variables until all constraints hold.
//!
//! No solver stands behind it. What a constraint that compares a variable with
//! something else says of its range is kept to from the start, which is all
//! there is to most; any other is tried, and if nothing drawn meets it, the run
//! ends and says so.

use astli_sema::{Bit, Bits, Ty, Value};
use astli_syntax::SyntaxKind::*;

use super::code::*;
use super::eval::{At, Cx, shaped};
use super::run::World;

/// How often it draws.
const TRIES: usize = 10_000;

impl World {
    /// Whether there are values for `drawn` that meet all constraints, which
    /// they then have.
    pub fn randomize(&mut self, cx: Cx, drawn: &[Drawn], constraints: &[Constraint]) -> bool {
        let places: Vec<At> = drawn.iter().map(|it| self.place(cx, &it.place)).collect();
        // By the value of its bits, a signed one from its lowest on.
        let mut ranges: Vec<Option<(i128, i128)>> =
            drawn.iter().map(|it| whole_range(&it.place.ty)).collect();
        // What bounds one that is drawn may bound another by it.
        for _ in drawn {
            for (at, op, than) in constraints.iter().flat_map(|it| &it.bounds) {
                let than = match than {
                    Than::Value(than) => number(&self.eval(cx, than)).map(|it| (it, it)),
                    Than::Drawn(other) => ranges[*other],
                };
                let (Some(range), Some((low, high))) = (&mut ranges[*at], than) else {
                    continue;
                };
                match op {
                    GT => range.0 = range.0.max(low + 1),
                    GT_EQ => range.0 = range.0.max(low),
                    LT => range.1 = range.1.min(high - 1),
                    LT_EQ => range.1 = range.1.min(high),
                    _ => *range = (range.0.max(low), range.1.min(high)),
                }
            }
        }
        if ranges.iter().flatten().any(|(low, high)| low > high) {
            return false;
        }
        let before: Vec<Option<Value>> = places.iter().map(|at| self.read(at)).collect();
        for _ in 0..TRIES {
            let mut values = Vec::new();
            for (it, range) in drawn.iter().zip(&ranges) {
                values.push(self.drawn(it, *range));
            }
            // Nobody is told of one that is only tried.
            for (at, value) in places.iter().zip(&values) {
                self.poke(at, value.clone());
            }
            let holds = (constraints.iter()).all(|it| self.truth(cx, &it.holds) == Bit::One);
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

    fn drawn(&mut self, drawn: &Drawn, range: Option<(i128, i128)>) -> Value {
        let ty = &drawn.place.ty;
        if !drawn.among.is_empty() {
            let at = self.draw() % drawn.among.len() as u64;
            return drawn.among[at as usize].0.clone();
        }
        if let (Some((low, high)), Ty::Packed(ty)) = (range, ty) {
            let count = (high - low) as u128 + 1;
            let bits = (low + (u128::from(self.draw()) % count) as i128) as u64;
            return Value::Bits(Bits::from_u64(ty.width, ty.signed, bits));
        }
        let width = ty.bits().expect("it is made of bits") as u32;
        let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| self.draw()).collect();
        shaped(&Bits::from_words(width, &words), ty)
    }
}

/// All values of a type of at most 64 bits.
fn whole_range(ty: &Ty) -> Option<(i128, i128)> {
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

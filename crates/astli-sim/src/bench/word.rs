//! What most expressions are made of: known values of at most 64 bits. An
//! expression of nothing else is computed in one word, and only if an `x` is
//! among them as any other is, with what each [`Bits`] needs.

use astli_sema::{Bit, Bits, Ty, Value};
use astli_syntax::SyntaxKind::*;

use super::code::*;
use super::eval::Cx;
use super::run::World;

/// A value without an `x`, 0 above its width.
#[derive(Debug, Clone, Copy)]
pub struct Word {
    pub bits: u64,
    width: u32,
    signed: bool,
}

impl Word {
    fn new(bits: u64, width: u32, signed: bool) -> Word {
        let bits = bits & (u64::MAX >> (64 - width));
        Word {
            bits,
            width,
            signed,
        }
    }

    fn of(bits: &Bits, signed: bool) -> Option<Word> {
        let bits = (bits.width() <= 64).then(|| Some((bits.to_u64()?, bits.width())));
        bits.flatten()
            .map(|(bits, width)| Word::new(bits, width, signed))
    }

    fn bit(is_one: bool) -> Word {
        Word::new(is_one.into(), 1, false)
    }

    pub fn value(self) -> Value {
        Value::Bits(Bits::from_u64(self.width, self.signed, self.bits))
    }

    /// Its number, if that is an `i64`.
    pub fn whole(self) -> Option<i64> {
        match self.signed {
            true => Some(self.extended()),
            false => i64::try_from(self.bits).ok(),
        }
    }

    /// Its sign in all bits above its width.
    fn extended(self) -> i64 {
        let over = 64 - self.width;
        ((self.bits << over) as i64) >> over
    }

    fn resized(self, width: u32) -> Word {
        let bits = match self.signed {
            true => self.extended() as u64,
            false => self.bits,
        };
        Word::new(bits, width, self.signed)
    }

    /// By its sign, for two of one width and sign.
    fn order(self) -> (bool, u64) {
        let is_negative = self.signed && self.bits >> (self.width - 1) == 1;
        (!is_negative, self.bits)
    }
}

/// The width of a type whose values are words.
fn width(ty: &Ty) -> Option<u32> {
    match ty {
        Ty::Packed(ty) if ty.width <= 64 => Some(ty.width),
        _ => None,
    }
}

/// `expr`, and that it is one of words if so.
pub fn marked(mut expr: Expr) -> Expr {
    let of_words = |expr: &Expr| match expr {
        Expr::Word(_) => true,
        Expr::Const(Value::Bits(bits)) => Word::of(bits, false).is_some(),
        _ => false,
    };
    let is_one = match &expr {
        Expr::Read(place) => {
            let is_part = match &place.walk[..] {
                [] => true,
                [Walk::Bits { index, .. }] => of_words(index),
                _ => false,
            };
            is_part && !matches!(place.var, Var::Ref { .. }) && width(&place.ty).is_some()
        }
        Expr::Unary(op, of) => matches!(op, MINUS | TILDE | BANG | AMP | PIPE) && of_words(of),
        Expr::Binary(op, of) => {
            matches!(
                op,
                PLUS | MINUS
                    | STAR
                    | AMP
                    | PIPE
                    | CARET
                    | LT_LT
                    | GT_GT
                    | EQ_EQ
                    | BANG_EQ
                    | EQ_EQ_EQ
                    | BANG_EQ_EQ
                    | LT
                    | LT_EQ
                    | GT
                    | GT_EQ
            ) && of.iter().all(of_words)
        }
        Expr::Logical(op, of) => matches!(op, AMP_AMP | PIPE_PIPE) && of.iter().all(of_words),
        Expr::Conditional(of) => of.iter().all(of_words),
        Expr::Operand(of, ty) | Expr::Given(of, ty) => width(ty).is_some() && of_words(of),
        _ => false,
    };
    if !is_one {
        return expr;
    }
    // Only the whole of it need say so.
    let bare = |expr: &mut Expr| {
        if let Expr::Word(inner) = expr {
            *expr = std::mem::replace(inner, Expr::Const(Value::Real(0.0)));
        }
    };
    match &mut expr {
        Expr::Read(place) => {
            if let [Walk::Bits { index, .. }] = &mut place.walk[..] {
                bare(index);
            }
        }
        Expr::Unary(_, of) | Expr::Operand(of, _) | Expr::Given(of, _) => bare(of),
        Expr::Binary(_, of) | Expr::Logical(_, of) => of.iter_mut().for_each(bare),
        Expr::Conditional(of) => of.iter_mut().for_each(bare),
        _ => {}
    }
    Expr::Word(Box::new(expr))
}

impl World {
    /// What an expression of words gives, if nothing in it is an `x`. It has
    /// done nothing by then if not.
    pub fn word(&self, cx: Cx, expr: &Expr) -> Option<Word> {
        Some(match expr {
            Expr::Word(of) => self.word(cx, of)?,
            Expr::Const(Value::Bits(bits)) => Word::of(bits, bits.is_signed())?,
            Expr::Read(place) => {
                let Ty::Packed(ty) = &place.ty else {
                    return None;
                };
                let lowest = match &place.walk[..] {
                    [
                        Walk::Bits {
                            index, base, slope, ..
                        },
                    ] => Some(base + slope * self.word(cx, index)?.whole()?),
                    _ => None,
                };
                let read = |value: &Value| match (value, lowest) {
                    (Value::Bits(bits), None) => Word::of(bits, ty.signed),
                    (Value::Bits(bits), Some(low)) => {
                        Word::of(&bits.slice(low, ty.width), ty.signed)
                    }
                    _ => None,
                };
                self.look(cx, place.var, read)??
            }
            Expr::Unary(op, of) => {
                let of = self.word(cx, of)?;
                let all = u64::MAX >> (64 - of.width);
                match op {
                    MINUS => Word::new(of.bits.wrapping_neg(), of.width, of.signed),
                    TILDE => Word::new(!of.bits, of.width, of.signed),
                    BANG => Word::bit(of.bits == 0),
                    AMP => Word::bit(of.bits == all),
                    PIPE => Word::bit(of.bits != 0),
                    _ => return None,
                }
            }
            Expr::Binary(op, sides) => {
                let (a, b) = (self.word(cx, &sides[0])?, self.word(cx, &sides[1])?);
                let as_a = |bits| Word::new(bits, a.width, a.signed);
                let shifted = |by: fn(u64, u32) -> u64| match b.bits < u64::from(a.width) {
                    true => as_a(by(a.bits, b.bits as u32)),
                    false => as_a(0),
                };
                match op {
                    PLUS => as_a(a.bits.wrapping_add(b.bits)),
                    MINUS => as_a(a.bits.wrapping_sub(b.bits)),
                    STAR => as_a(a.bits.wrapping_mul(b.bits)),
                    AMP => as_a(a.bits & b.bits),
                    PIPE => as_a(a.bits | b.bits),
                    CARET => as_a(a.bits ^ b.bits),
                    LT_LT => shifted(|bits, by| bits << by),
                    GT_GT => shifted(|bits, by| bits >> by),
                    EQ_EQ | EQ_EQ_EQ => Word::bit(a.bits == b.bits),
                    BANG_EQ | BANG_EQ_EQ => Word::bit(a.bits != b.bits),
                    LT => Word::bit(a.order() < b.order()),
                    LT_EQ => Word::bit(a.order() <= b.order()),
                    GT => Word::bit(a.order() > b.order()),
                    GT_EQ => Word::bit(a.order() >= b.order()),
                    _ => return None,
                }
            }
            Expr::Logical(op, sides) => {
                let first = self.word(cx, &sides[0])?.bits != 0;
                let is_decided = first == (*op == PIPE_PIPE);
                match is_decided {
                    true => Word::bit(first),
                    false => Word::bit(self.word(cx, &sides[1])?.bits != 0),
                }
            }
            Expr::Conditional(parts) => match self.word(cx, &parts[0])?.bits {
                0 => self.word(cx, &parts[2])?,
                _ => self.word(cx, &parts[1])?,
            },
            Expr::Operand(of, Ty::Packed(ty)) => {
                let of = self.word(cx, of)?;
                let signed = Word {
                    signed: ty.signed,
                    ..of
                };
                signed.resized(ty.width)
            }
            Expr::Given(of, Ty::Packed(ty)) => Word {
                signed: ty.signed,
                ..self.word(cx, of)?.resized(ty.width)
            },
            _ => return None,
        })
    }

    /// The truth of an expression of words.
    pub fn word_truth(&self, cx: Cx, expr: &Expr) -> Option<Bit> {
        match expr {
            Expr::Word(of) => Some(Bit::from(self.word(cx, of)?.bits != 0)),
            _ => None,
        }
    }
}

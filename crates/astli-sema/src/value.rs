//! Values: what a constant expression evaluates to.

mod bits;
mod literal;

use std::fmt;
use std::sync::Arc;

pub use bits::{Bit, Bits};
pub(crate) use literal::size;
pub use literal::{Literal, literal};

use crate::types::{Packed, Shape, Ty};
use crate::unknown::{Reason, Unknown};

/// The value of a constant expression.
#[derive(Debug, Clone)]
pub enum Value {
    /// An integral value: a vector of bits, each 0, 1, `x` or `z`.
    Bits(Bits),
    Real(f64),
    String(Box<[u8]>),
    /// An unpacked array's elements, from its left bound to its right.
    Array(Arc<[Value]>),
    /// An unpacked struct's members, in order.
    Struct(Arc<[Value]>),
    /// A handle, by the number of what it refers to: `None` is `null`. Sema
    /// makes none, as an object is there only in a simulation.
    Handle(Option<Arc<usize>>),
    /// What sema cannot evaluate: it depends on what sema does not model,
    /// or on what only elaborating the design decides. It absorbs what is
    /// computed from it, keeping its reason, and is never an error:
    /// [unknown is silent](crate#unknown-is-silent).
    Unknown(Unknown),
}

/// A real that is no number equals itself, so that this is `Eq`, as a type
/// that holds a value has to be.
impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Bits(a), Value::Bits(b)) => a == b,
            (Value::Real(a), Value::Real(b)) => a == b || a.is_nan() && b.is_nan(),
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Array(a), Value::Array(b)) | (Value::Struct(a), Value::Struct(b)) => a == b,
            (Value::Handle(a), Value::Handle(b)) => a == b,
            (Value::Unknown(a), Value::Unknown(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl Value {
    pub fn unknown(reason: Reason) -> Value {
        Value::Unknown(Unknown::new(reason))
    }

    /// Why it is unknown, if it is.
    pub fn reason(&self) -> Option<Reason> {
        match self {
            Value::Unknown(unknown) => Some(unknown.reason()),
            _ => None,
        }
    }

    /// Whether it is unknown, or an element or a member of it is.
    pub(crate) fn holds_unknown(&self) -> bool {
        match self {
            Value::Unknown(_) => true,
            Value::Array(values) | Value::Struct(values) => values.iter().any(Value::holds_unknown),
            Value::Bits(_) | Value::Real(_) | Value::String(_) | Value::Handle(_) => false,
        }
    }

    /// Its integral value, if it has one.
    pub fn bits(&self) -> Option<&Bits> {
        match self {
            Value::Bits(bits) => Some(bits),
            _ => None,
        }
    }

    /// What it is made of, as a value of type `ty`: a struct's members or an
    /// array's elements, packed or not; `None` if `ty` is neither, or for a
    /// value that is not one of its.
    pub fn parts<'a>(&self, ty: &'a Ty) -> Option<Parts<'a>> {
        let mut parts = match (self, ty) {
            (Value::Bits(bits), Ty::Packed(packed)) => {
                let mut end = packed.width;
                // The next part down, the first the most significant.
                let mut part = |packed: &Packed| {
                    end = end.checked_sub(packed.width)?;
                    let part = bits.slice(i64::from(end), packed.width);
                    Some(Value::Bits(part.with_signed(packed.signed)))
                };
                match &packed.shape {
                    Shape::Struct(ty) => {
                        let members = ty.members.iter().map(|member| {
                            let packed = member.ty.packed()?;
                            let value = match ty.union {
                                true => Value::Bits(
                                    bits.slice(0, packed.width).with_signed(packed.signed),
                                ),
                                false => part(packed)?,
                            };
                            Some((&*member.name, member.ty.clone(), value))
                        });
                        Parts::Members(members.collect::<Option<_>>()?)
                    }
                    Shape::Array {
                        left,
                        right,
                        element,
                    } => {
                        let elements = (0..=left.abs_diff(*right)).map(|_| part(element));
                        Parts::Elements(
                            Ty::Packed((**element).clone()),
                            elements.collect::<Option<_>>()?,
                        )
                    }
                    Shape::Scalar | Shape::Vector { .. } | Shape::Enum(_) => return None,
                }
            }
            (Value::Struct(values), Ty::Struct(ty)) => Parts::Members(
                (ty.members.iter().zip(values.iter()))
                    .map(|(member, value)| (&*member.name, member.ty.clone(), value.clone()))
                    .collect(),
            ),
            (Value::Array(values), Ty::Array(array)) => {
                Parts::Elements(array.element.clone(), values.to_vec())
            }
            (Value::Array(values), Ty::Dynamic(array)) => {
                Parts::Elements(array.element.clone(), values.to_vec())
            }
            _ => return None,
        };
        // Both kinds of array hold the element at the left bound first.
        if let (Parts::Elements(_, values), Some((left, right))) = (&mut parts, ty.dimension(1))
            && left > right
        {
            values.reverse();
        }
        Some(parts)
    }
}

/// What a [`Value`] is made of, each part with its type.
#[derive(Debug, Clone, PartialEq)]
pub enum Parts<'a> {
    /// A struct's members, or a union's, by name and in the order declared.
    Members(Vec<(&'a str, Ty, Value)>),
    /// An array's elements, of one type, from the lowest index up.
    Elements(Ty, Vec<Value>),
}

/// As a literal that means the same, or `unknown`.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bits(bits) => write!(f, "{bits}"),
            Value::Real(real) => write!(f, "{real:?}"),
            Value::String(bytes) => {
                f.write_str("\"")?;
                for &byte in bytes.iter() {
                    match byte {
                        b'"' => f.write_str("\\\"")?,
                        b'\\' => f.write_str("\\\\")?,
                        b'\n' => f.write_str("\\n")?,
                        b'\t' => f.write_str("\\t")?,
                        0x20..=0x7e => write!(f, "{}", byte as char)?,
                        _ => write!(f, "\\x{byte:02x}")?,
                    }
                }
                f.write_str("\"")
            }
            Value::Array(values) | Value::Struct(values) => {
                f.write_str("'{")?;
                for (index, value) in values.iter().enumerate() {
                    let separator = if index == 0 { "" } else { ", " };
                    write!(f, "{separator}{value}")?;
                }
                f.write_str("}")
            }
            Value::Handle(None) => f.write_str("null"),
            Value::Handle(Some(object)) => write!(f, "object {object}"),
            Value::Unknown(_) => f.write_str("unknown"),
        }
    }
}

/// Unknown for the reason of the first of `values` that is, else for
/// `otherwise`: what an operation on them gives where it has no value.
pub(crate) fn derived<'a>(values: impl IntoIterator<Item = &'a Value>, otherwise: Reason) -> Value {
    Value::unknown(cause(values, otherwise))
}

/// The reason of the first of `values` that is unknown, else `otherwise`.
pub(crate) fn cause<'a>(values: impl IntoIterator<Item = &'a Value>, otherwise: Reason) -> Reason {
    let reason = values.into_iter().find_map(Value::reason);
    reason.unwrap_or(otherwise)
}

/// A string as bits, eight a character, the first most significant; an
/// empty string is one zero byte.
pub(crate) fn string_bits(bytes: &[u8]) -> Bits {
    if bytes.is_empty() {
        return Bits::from_u64(8, false, 0);
    }
    let parts: Vec<Bits> = (bytes.iter())
        .map(|&byte| Bits::from_u64(8, false, u64::from(byte)))
        .collect();
    Bits::concat(&parts)
}

/// Bits as a string, eight a character, its zero bytes left out.
pub(crate) fn bits_string(bits: &Bits) -> Box<[u8]> {
    let bytes = bits.width().div_ceil(8);
    let wide = bits.resize(bytes * 8);
    (0..bytes)
        .rev()
        .filter_map(|index| wide.slice(i64::from(index) * 8, 8).to_u64())
        .map(|byte| byte as u8)
        .filter(|&byte| byte != 0)
        .collect()
}

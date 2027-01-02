//! Types: what a declaration holds and what an expression yields, as far as
//! constants and widths need them.

use std::fmt;
use std::sync::Arc;

use astli_text::Span;

use crate::design::{FileId, SymbolRef};
use crate::elab::BodyId;
use crate::unknown::{Reason, Unknown};
use crate::value::Value;

/// The type of a declaration or an expression.
///
/// It is `Eq`, as each type it holds is, so that two sharing an `Arc`
/// compare by its pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    /// A packed type: a vector of bits, however they are organised.
    Packed(Packed),
    /// `real` or `realtime`, a double, or `shortreal`, a single held as a
    /// double.
    Real {
        short: bool,
    },
    String,
    /// An unpacked array of a fixed size.
    Array(Arc<ArrayTy>),
    /// A dynamic array or a queue, whose size is its value's.
    Dynamic(Arc<DynamicTy>),
    /// An associative array, whose entries only running the design decides.
    Associative(Arc<AssociativeTy>),
    /// An unpacked struct or union.
    Struct(Arc<StructTy>),
    /// A handle to an object of a class, or of one extending it. Every
    /// specialization of a parameterized class is the one class.
    Class(Arc<ClassTy>),
    /// An interface: what an instance of one and an interface port are, and
    /// a virtual interface refers to.
    Interface(Arc<InterfaceTy>),
    /// `null`, which any handle or virtual interface may hold.
    Null,
    /// A type sema does not model, or cannot decide. It keeps its reason.
    Unknown(Unknown),
}

/// A class, by the declaration that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassTy {
    pub name: Box<str>,
    pub class: SymbolRef,
    /// The body its members are read in, one for each set of values its
    /// parameters are given: `None` for a class with parameters where its
    /// own declaration names it, which is every one of them.
    pub body: Option<BodyId>,
}

/// An interface, by its definition and the parameters it is built with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceTy {
    /// Its definition's name, with the value of each parameter where they are
    /// known, as `bus_if #(W = 8)`.
    pub name: Box<str>,
    pub definition: SymbolRef,
    /// The body its members are read in: the instance's, or for a virtual
    /// interface the definition's built with the parameters it writes.
    pub body: BodyId,
    /// The definition's body with these parameters and nothing else an
    /// instance decides, so that two of equal parameters have one.
    pub parameters: BodyId,
    /// Whether each parameter an instance may override is known: not in a
    /// class, whose own parameters have no value, nor for a port that no
    /// instance connects.
    pub decided: bool,
    /// The modport selected of it, `phy` of `virtual bus_if.phy`, or the
    /// clocking block an expression names, as `bus.cb` does.
    pub modport: Option<Box<str>>,
    /// Whether it is a virtual interface, a variable that refers to an
    /// instance, rather than an instance or a port connected to one.
    pub is_virtual: bool,
}

impl InterfaceTy {
    /// Whether it is `other` but for their modports: one definition built
    /// with the same parameters, or with some sema does not know.
    pub(crate) fn alike(&self, other: &InterfaceTy) -> bool {
        self.definition == other.definition
            && (self.parameters == other.parameters || !self.decided || !other.decided)
    }

    /// Whether a virtual interface of this type may refer to an `other`: one
    /// alike that selects no other modport, nor any where this has none.
    pub(crate) fn takes(&self, other: &InterfaceTy) -> bool {
        self.alike(other) && (other.modport.is_none() || self.modport == other.modport)
    }
}

/// A packed type, by its bits and how they are organised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packed {
    pub width: u32,
    pub signed: bool,
    /// Whether a bit may be `x` or `z`: `logic` and `integer`, not `bit` or
    /// `int`.
    pub four_state: bool,
    pub shape: Shape,
}

/// How a packed type's bits are organised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// A single bit: `logic`, `bit`.
    Scalar,
    /// A vector of single bits, indexed `[left:right]`: `logic [7:0]`, `int`.
    Vector {
        left: i64,
        right: i64,
    },
    /// A packed array of wider elements, `[left:right]` its outermost
    /// dimension: `logic [3:0][7:0]`, `byte_t [1:0]`.
    Array {
        left: i64,
        right: i64,
        element: Arc<Packed>,
    },
    /// A packed struct or union, its first member the most significant.
    Struct(Arc<StructTy>),
    Enum(Arc<EnumTy>),
}

/// An unpacked array of a fixed size, indexed `[left:right]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrayTy {
    pub left: i64,
    pub right: i64,
    pub element: Ty,
}

/// A dynamic array, `[]`, or a queue, `[$]`: indexed from 0 to its size
/// less one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicTy {
    pub queue: bool,
    /// The most elements a bounded queue holds, 4 for `[$:3]`: those past
    /// it are dropped.
    pub limit: Option<usize>,
    pub element: Ty,
}

impl DynamicTy {
    /// The fixed array a value of `size` elements is.
    pub fn sized(&self, size: usize) -> ArrayTy {
        ArrayTy {
            left: 0,
            right: size as i64 - 1,
            element: self.element.clone(),
        }
    }
}

/// An associative array: an entry of type `element` for each key written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssociativeTy {
    /// The type of a key, `string` in `[string]`; `None` for `[*]`, which
    /// any integral value indexes.
    pub index: Option<Ty>,
    pub element: Ty,
}

/// A struct or union, packed or not.
///
/// Two are the same type only if they are declared in the same place, as
/// their members' declarations tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructTy {
    /// The name of the typedef that declares it, if one does.
    pub name: Option<Box<str>>,
    pub typedef: Option<SymbolRef>,
    pub union: bool,
    pub members: Vec<MemberTy>,
}

impl StructTy {
    /// How many bits the members of an unpacked union share, each from the
    /// lowest on: what its value is made of. `None` unless all are packed.
    pub fn shared(&self) -> Option<u32> {
        let mut widths = self.members.iter().map(|member| member.ty.width());
        match self.union {
            true => widths.try_fold(0, |most, width| Some(most.max(width?))),
            false => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberTy {
    pub name: Box<str>,
    /// The file the member is declared in, whose session `span` resolves
    /// against.
    pub file: FileId,
    /// Where the member is declared.
    pub span: Span,
    pub ty: Ty,
    /// The value its declaration gives it, which a variable without one of
    /// its own starts with; only an unpacked struct's has one.
    pub initial: Option<Value>,
}

/// An enum: its base type and its members, each a symbol whose value a
/// body gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumTy {
    /// The name of the typedef that declares it, if one does.
    pub name: Option<Box<str>>,
    pub typedef: Option<SymbolRef>,
    pub base: Packed,
    pub members: Vec<SymbolRef>,
}

impl Packed {
    pub const fn scalar(signed: bool, four_state: bool) -> Packed {
        Packed {
            width: 1,
            signed,
            four_state,
            shape: Shape::Scalar,
        }
    }

    /// `width` bits indexed `[width-1:0]`.
    pub const fn vector(width: u32, signed: bool, four_state: bool) -> Packed {
        Packed {
            width,
            signed,
            four_state,
            shape: Shape::Vector {
                left: width as i64 - 1,
                right: 0,
            },
        }
    }

    /// The bounds a select indexes: a vector's or a packed array's own, a
    /// struct's or an enum's bits as `[width-1:0]`; `None` for a scalar.
    pub fn range(&self) -> Option<(i64, i64)> {
        match &self.shape {
            Shape::Scalar => None,
            Shape::Vector { left, right } | Shape::Array { left, right, .. } => {
                Some((*left, *right))
            }
            Shape::Struct(_) | Shape::Enum(_) => Some((i64::from(self.width) - 1, 0)),
        }
    }

    /// What one index of [`range`](Packed::range) selects: an element of a
    /// packed array, or a bit.
    pub fn element(&self) -> Packed {
        match &self.shape {
            Shape::Array { element, .. } => (**element).clone(),
            _ => Packed::scalar(false, self.four_state),
        }
    }
}

/// Unknown for the reason of the first of `types` that is, else for
/// `otherwise`: what an operation on values of them gives where it has no
/// type.
pub(crate) fn derived<'a>(types: impl IntoIterator<Item = &'a Ty>, otherwise: Reason) -> Ty {
    let reason = types.into_iter().find_map(Ty::reason);
    Ty::unknown(reason.unwrap_or(otherwise))
}

impl Ty {
    pub fn unknown(reason: Reason) -> Ty {
        Ty::Unknown(Unknown::new(reason))
    }

    /// Why it is unknown, if it is.
    pub fn reason(&self) -> Option<Reason> {
        match self {
            Ty::Unknown(unknown) => Some(unknown.reason()),
            _ => None,
        }
    }

    /// Whether sema does not know it.
    pub fn is_unknown(&self) -> bool {
        matches!(self, Ty::Unknown(_))
    }

    /// `int`: 32 bits, signed, two states.
    pub const INT: Ty = Ty::Packed(Packed::vector(32, true, false));

    /// Whether an unpacked array of it takes text: an 8-bit integral type
    /// other than an enum, which takes only its own values.
    pub(crate) fn is_byte(&self) -> bool {
        matches!(self, Ty::Packed(packed) if packed.width == 8 && !matches!(packed.shape, Shape::Enum(_)))
    }

    /// `real`.
    pub const REAL: Ty = Ty::Real { short: false };

    /// `shortreal`.
    pub const SHORTREAL: Ty = Ty::Real { short: true };

    /// `integer`: 32 bits, signed, four states.
    pub const INTEGER: Ty = Ty::Packed(Packed::vector(32, true, true));

    /// A single bit that may be `x`: a comparison of four-state operands.
    pub const LOGIC: Ty = Ty::Packed(Packed::scalar(false, true));

    /// A single bit that may not: a comparison of two-state operands.
    pub const BIT: Ty = Ty::Packed(Packed::scalar(false, false));

    /// A single bit, `x` only if `four_state`.
    pub const fn bit(four_state: bool) -> Ty {
        Ty::Packed(Packed::scalar(false, four_state))
    }

    /// Whether a value of it may hold an `x` or `z` anywhere: a four-state
    /// packed type, or an aggregate of one. A real, a string or a handle
    /// may not. Nor, by assumption, may a type sema does not model.
    pub fn four_state(&self) -> bool {
        match self {
            Ty::Packed(packed) => packed.four_state,
            Ty::Array(array) => array.element.four_state(),
            Ty::Dynamic(dynamic) => dynamic.element.four_state(),
            Ty::Associative(array) => array.element.four_state(),
            Ty::Struct(ty) => ty.members.iter().any(|member| member.ty.four_state()),
            Ty::Real { .. }
            | Ty::String
            | Ty::Class(_)
            | Ty::Interface(_)
            | Ty::Null
            | Ty::Unknown(_) => false,
        }
    }

    /// Whether a member anywhere in it is declared with a value of its own.
    pub fn holds_initial(&self) -> bool {
        match self {
            Ty::Array(array) => array.element.holds_initial(),
            Ty::Struct(ty) => (ty.members.iter())
                .any(|member| member.initial.is_some() || member.ty.holds_initial()),
            _ => false,
        }
    }

    /// Whether it is unknown, or an element or a member of it is.
    pub(crate) fn holds_unknown(&self) -> bool {
        match self {
            Ty::Unknown(_) => true,
            Ty::Array(array) => array.element.holds_unknown(),
            Ty::Dynamic(dynamic) => dynamic.element.holds_unknown(),
            Ty::Associative(array) => {
                array.element.holds_unknown() || array.index.as_ref().is_some_and(Ty::holds_unknown)
            }
            Ty::Struct(ty) => ty.members.iter().any(|member| member.ty.holds_unknown()),
            Ty::Interface(interface) => !interface.decided,
            Ty::Packed(_) | Ty::Real { .. } | Ty::String | Ty::Class(_) | Ty::Null => false,
        }
    }

    /// Whether it is equivalent to `other`: packed types of one width,
    /// signing and states, an enum only to itself; unpacked arrays of as
    /// many equivalent elements, dynamic ones and queues of equivalent
    /// elements, whatever a queue's bound, and associative ones of
    /// equivalent keys too; an interface of one definition and equal
    /// parameters, unless each selects a modport of its own. What sema cannot type is equivalent to anything.
    ///
    /// A packed struct or union is its bits, as a packed array is, so its
    /// members do not matter: it is equivalent to a vector of its width,
    /// signing and states. An enum is not: its values are a set its type
    /// names, which a vector of its width does not keep to.
    pub fn equivalent(&self, other: &Ty) -> bool {
        match (self, other) {
            (Ty::Packed(a), Ty::Packed(b)) => match (&a.shape, &b.shape) {
                (Shape::Enum(_), _) | (_, Shape::Enum(_)) => a == b,
                _ => a.width == b.width && a.signed == b.signed && a.four_state == b.four_state,
            },
            (Ty::Array(a), Ty::Array(b)) => {
                a.left.abs_diff(a.right) == b.left.abs_diff(b.right)
                    && a.element.equivalent(&b.element)
            }
            (Ty::Dynamic(a), Ty::Dynamic(b)) => {
                a.queue == b.queue && a.element.equivalent(&b.element)
            }
            (Ty::Associative(a), Ty::Associative(b)) => {
                let keys = match (&a.index, &b.index) {
                    (Some(a), Some(b)) => a.equivalent(b),
                    (a, b) => a.is_none() && b.is_none(),
                };
                keys && a.element.equivalent(&b.element)
            }
            (Ty::Interface(a), Ty::Interface(b)) => a.takes(b) || b.takes(a),
            (Ty::Class(a), Ty::Class(b)) => a.class == b.class,
            (Ty::Unknown(_), _) | (_, Ty::Unknown(_)) => true,
            _ => self == other,
        }
    }

    /// Whether an unpacked array of this type, not an associative one, takes
    /// an array of type `source`: fixed, dynamic or a queue, of equivalent
    /// elements, and of as many where both sizes are fixed. A dimension
    /// further in may be of another kind too, as the standard's own example
    /// gives an `int [][]` to an `int [2][100]`.
    pub(crate) fn takes_array(&self, source: &Ty) -> bool {
        let (mine, theirs) = match (self, source) {
            (Ty::Array(a), Ty::Array(b)) => {
                if a.left.abs_diff(a.right) != b.left.abs_diff(b.right) {
                    return false;
                }
                (&a.element, &b.element)
            }
            (Ty::Array(a), Ty::Dynamic(b)) => (&a.element, &b.element),
            (Ty::Dynamic(a), Ty::Array(b)) => (&a.element, &b.element),
            (Ty::Dynamic(a), Ty::Dynamic(b)) => (&a.element, &b.element),
            _ => return false,
        };
        mine.equivalent(theirs) || mine.takes_array(theirs)
    }

    pub fn packed(&self) -> Option<&Packed> {
        match self {
            Ty::Packed(packed) => Some(packed),
            _ => None,
        }
    }

    /// Its width in bits, if it is packed.
    pub fn width(&self) -> Option<u32> {
        self.packed().map(|packed| packed.width)
    }

    /// How many bits it holds, if that is fixed: what `$bits` says.
    pub fn bits(&self) -> Option<u64> {
        match self {
            Ty::Packed(packed) => Some(u64::from(packed.width)),
            Ty::Real { short } => Some(if *short { 32 } else { 64 }),
            Ty::Array(array) => {
                let size = array.left.abs_diff(array.right) + 1;
                array.element.bits()?.checked_mul(size)
            }
            Ty::Struct(ty) => {
                let mut members = ty.members.iter().map(|member| member.ty.bits());
                match ty.union {
                    true => members.try_fold(0, |max, bits| Some(max.max(bits?))),
                    false => members.try_fold(0u64, |sum, bits| sum.checked_add(bits?)),
                }
            }
            Ty::String
            | Ty::Dynamic(_)
            | Ty::Associative(_)
            | Ty::Class(_)
            | Ty::Interface(_)
            | Ty::Null
            | Ty::Unknown(_) => None,
        }
    }

    /// The type of a `foreach`'s variable that walks its `n`th dimension,
    /// unpacked ones first, counting from 0: an `int`, as the standard
    /// gives for a fixed-size array, packed or not, a dynamic array, a
    /// queue and a string, which is one of bytes, and an associative
    /// array's key type. Unknown for the reason of a type on the way that
    /// sema does not know, and invalid past the last dimension and for a
    /// `[*]`, whose keys have no one type and no loop may walk.
    pub fn index(&self, n: usize) -> Ty {
        let element = match self {
            Ty::Unknown(_) => return self.clone(),
            Ty::Associative(array) if n == 0 => {
                return (array.index.clone()).unwrap_or(Ty::unknown(Reason::Invalid));
            }
            Ty::Associative(array) => array.element.clone(),
            Ty::Array(array) => array.element.clone(),
            Ty::Dynamic(dynamic) => dynamic.element.clone(),
            Ty::String => Ty::Packed(Packed::vector(8, true, false)),
            Ty::Packed(packed) if packed.range().is_some() => Ty::Packed(packed.element()),
            _ => return Ty::unknown(Reason::Invalid),
        };
        match n {
            0 => Ty::INT,
            n => element.index(n - 1),
        }
    }

    /// The bounds of its `n`th dimension, unpacked ones first, counting from
    /// 1; what `$left` and its kind read. A dynamic or an associative
    /// array's own is its value's, which a type does not know.
    pub fn dimension(&self, n: u32) -> Option<(i64, i64)> {
        let inner = || n.checked_sub(1).filter(|&n| n > 0);
        let range = match self {
            Ty::Dynamic(dynamic) => return dynamic.element.dimension(inner()?),
            Ty::Associative(array) => return array.element.dimension(inner()?),
            Ty::Array(array) => (array.left, array.right),
            Ty::Packed(packed) => packed.range()?,
            _ => return None,
        };
        match n {
            0 => None,
            1 => Some(range),
            n => match self {
                Ty::Array(array) => array.element.dimension(n - 1),
                Ty::Packed(packed) => Ty::Packed(packed.element()).dimension(n - 1),
                _ => None,
            },
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Packed(packed) => write!(f, "{packed}"),
            Ty::Real { short: false } => f.write_str("real"),
            Ty::Real { short: true } => f.write_str("shortreal"),
            Ty::String => f.write_str("string"),
            Ty::Array(array) => write!(
                f,
                "array [{}:{}] of {}",
                array.left, array.right, array.element
            ),
            Ty::Dynamic(dynamic) => match dynamic.queue {
                true => write!(f, "queue of {}", dynamic.element),
                false => write!(f, "dynamic array of {}", dynamic.element),
            },
            Ty::Associative(array) => match &array.index {
                Some(index) => write!(f, "associative array [{index}] of {}", array.element),
                None => write!(f, "associative array [*] of {}", array.element),
            },
            Ty::Struct(ty) => write!(f, "{ty}"),
            Ty::Class(class) => f.write_str(&class.name),
            Ty::Interface(interface) => {
                if interface.is_virtual {
                    f.write_str("virtual ")?;
                }
                f.write_str(&interface.name)?;
                match &interface.modport {
                    Some(modport) => write!(f, ".{modport}"),
                    None => Ok(()),
                }
            }
            Ty::Null => f.write_str("null"),
            Ty::Unknown(_) => f.write_str("unknown"),
        }
    }
}

impl fmt::Display for Packed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signing = if self.signed { " signed" } else { "" };
        let state = if self.four_state { "logic" } else { "bit" };
        // The innermost element names the type; the dimensions follow it,
        // outermost first.
        let mut dims = String::new();
        let mut at = self;
        loop {
            match &at.shape {
                Shape::Scalar => return write!(f, "{state}{signing}{dims}"),
                Shape::Vector { left, right } => {
                    return write!(f, "{state}{signing}{dims} [{left}:{right}]");
                }
                Shape::Array {
                    left,
                    right,
                    element,
                } => {
                    dims.push_str(&format!(" [{left}:{right}]"));
                    at = element;
                }
                Shape::Struct(ty) => return write!(f, "{ty}{signing}{dims}"),
                Shape::Enum(ty) => {
                    return match &ty.name {
                        Some(name) => write!(f, "{name}{dims}"),
                        None => write!(f, "enum {}{dims}", ty.base),
                    };
                }
            }
        }
    }
}

impl fmt::Display for StructTy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = &self.name {
            return f.write_str(name);
        }
        f.write_str(if self.union { "union {" } else { "struct {" })?;
        for (index, member) in self.members.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{}: {}", member.name, member.ty)?;
        }
        f.write_str("}")
    }
}

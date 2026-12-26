//! Why a value, a type or what a name refers to is unknown.

use std::hash::{Hash, Hasher};

use crate::design::{FileId, SymbolRef};
use crate::hir::{Construct, OpaqueId};

/// What a [`Value::Unknown`](crate::Value::Unknown), a
/// [`Ty::Unknown`](crate::Ty::Unknown) or a
/// [`Resolution::Unknown`](crate::Resolution::Unknown) holds: the [`Reason`]
/// it is unknown, that of the root it derives from.
///
/// One unknown is the same as any other whatever its reason: it compares
/// equal to every other and hashes to nothing, so that values and types
/// compare, share bodies and key what is kept as they would without it.
/// [`reason`](Unknown::reason) is what tells two apart.
#[derive(Debug, Clone, Copy)]
pub struct Unknown(Reason);

impl Unknown {
    pub const fn new(reason: Reason) -> Unknown {
        Unknown(reason)
    }

    pub fn reason(self) -> Reason {
        self.0
    }
}

impl From<Reason> for Unknown {
    fn from(reason: Reason) -> Unknown {
        Unknown(reason)
    }
}

impl PartialEq for Unknown {
    fn eq(&self, _: &Unknown) -> bool {
        true
    }
}

impl Eq for Unknown {}

impl Hash for Unknown {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

/// Why sema leaves a value or a type unknown. An unknown computed from
/// another keeps that one's reason, the first operand's where two are
/// unknown, so a reason names a root, never what follows from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// A region of a file the lowering left opaque, which says what it
    /// stands for and where: a construct not lowered, text the parser kept
    /// as written, an `` `include `` not found.
    Opaque(FileId, OpaqueId),
    /// A construct sema reads but does not evaluate or type yet.
    Unmodelled(Construct),
    /// What only running the design decides: a net, a variable or a port,
    /// a handle, a system function that reads the simulation, a function
    /// that is not constant.
    Runtime,
    /// What has no value or type: an operand an operator does not take, a
    /// conversion the standard does not allow, a literal the lexer could
    /// not read, a type or a property where a value stands. `check`
    /// reports what of it is an error.
    Invalid,
    /// A name sema could not resolve, whose resolution is unknown: what
    /// hides it, an opaque region, a package no file declares or a class
    /// that extends what sema cannot see, is the resolution's to say.
    Unresolved,
    /// A member of a package two files declare, or an interface two do,
    /// which depends on which of the two a compiler keeps. It is the one
    /// sema keeps.
    Twice(SymbolRef),
    /// What depends on what is built where sema cannot tell: a member of an
    /// instance or a generate block not built, as under a generate
    /// construct sema cannot decide, or of a definition read from outside
    /// its instances.
    Undecided,
    /// A parameter given no value: declared without a default, and given
    /// none where its body is built, or one only an instance gives, in a
    /// definition no top builds, or in the interface a port there names.
    Unset,
    /// What runs past a bound that keeps sema from hanging or from holding
    /// too much: the statements and nested calls of a constant function, a
    /// value's width or an array's elements.
    Budget,
    /// What depends on itself while it is being computed.
    Cycle,
}

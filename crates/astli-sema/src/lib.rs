//! Semantic analysis of SystemVerilog: what a tree means.
//!
//! [`lower`] turns one file's tree into its [`Hir`]: the scopes it declares
//! names in, the [`Symbol`]s declared there, and the statements and
//! expressions that use them, each addressed by an id and carrying its
//! [`Span`](astli_text::Span). Syntax variants are gone by then: ANSI and
//! non-ANSI ports are one port list, a generate `if` with its `else if`s is
//! one list of arms.
//!
//! ```
//! use astli_parse::parse_expanded;
//! use astli_preproc::Session;
//! use astli_sema::{SymbolKind, lower};
//!
//! let mut session = Session::new();
//! let file = session.add("top.sv", "module top (input a, output b);\n  assign b = a;\nendmodule\n".into());
//! let expanded = session.expand(file);
//! let parsed = parse_expanded(&session, &expanded.tokens);
//!
//! let hir = lower(&parsed);
//! let ports = hir.symbols().filter(|(_, symbol)| matches!(symbol.kind, SymbolKind::Port(_)));
//! assert_eq!(ports.count(), 2);
//! ```
//!
//! A [`Design`] holds the HIRs of a design's files and resolves the names
//! each uses. A file's [`Sites`], made from the design and the origins its
//! spans resolve against, say what stands at each place it spells a name,
//! the way in from a cursor. An [`Elaboration`] over it says what the
//! design means once its parameters have values: the [`Value`] of each
//! constant and the [`Ty`] of each declaration, computed when first asked.
//!
//! # Unknown is absorbed, and told at its root
//!
//! What sema does not model is lowered as [`Opaque`]: a construct the parser
//! kept as written, an `` `include `` not followed, a statement or a type sema
//! has no shape for. It keeps the names it spells, each of which may be a
//! use of anything by that name, so an analysis concludes nothing from what
//! an opaque region might hide; and where it stands, the [`Construct`] it
//! stands for, and whether it [`Holds`] code, so that a report can name it.
//! A false error costs more trust than a missed one.
//!
//! A [`Value`] or [`Ty`] sema cannot compute is unknown, and says why with
//! a [`Reason`]: the region or the construct at the root, a budget spent, a
//! package two files declare. What is computed from an unknown keeps its
//! reason, so a cascade leads back to one root. Two unknowns are equal
//! whatever their reasons, so that a reason never splits what is shared.
//!
//! No check concludes anything from an unknown. [`check`] says instead what
//! it could not read, once per root and where the root stands: each region
//! holding code, and each construct or limit that leaves a check undone,
//! with a code of [`UNSUPPORTED`].
//!
//! # Threads
//!
//! A [`Hir`] holds no syntax node, so files lower in parallel and their HIRs
//! outlive their trees. Its spans resolve against the session its tree was
//! parsed in. A [`Design`] shares its HIRs and resolves each file's names
//! once, from whichever thread asks first. An [`Elaboration`] owns its
//! design and is shared across threads, which run its queries at once.

mod access;
mod alike;
mod bind;
mod built;
mod check;
mod control;
mod conversions;
mod design;
mod diagnostics;
mod display;
mod drivers;
mod elab;
mod hierarchy;
mod hir;
mod latch;
mod lower;
mod operations;
mod resolve;
mod sites;
pub mod typed;
mod types;
mod typing;
mod unknown;
mod unread;
mod value;

pub use access::{Access, Driver, Write, accesses};
pub use bind::{Bound, bind};
pub use built::{Built, Frame};
pub use check::{check, check_built, is_constant_function, is_type_query};
pub use conversions::{Conversion, ConversionKind};
pub use design::{Design, FileId, SymbolRef};
pub use diagnostics::{EVALUATION_LIMIT, UNSUPPORTED, UNSUPPORTED_CONSTRUCT};
pub use elab::{
    Blocks, BodyId, CaseValue, Child, ChildKind, Context, Coverage, Elaboration, Matched, Operator,
    Root, TopError, TopSetting, TopValue, Walked,
};
pub use hierarchy::{
    BodyEntry, ChildEntry, Connected, Connection, DefinitionEntry, EntryKind, Hierarchy,
    ParameterEntry, ParameterValue, PortEntry,
};
pub use hir::{
    Arg, Attribute, Attributed, Bind, BindId, Bins, Bounds, CaseItem, Class, Clocking,
    ClockingSignal, Construct, CoverOption, Covergroup, Coverpoint, Data, Dim, Enum, EnumId, Event,
    Expr, ExprId, ExprKind, Field, For, GenerateArm, Hir, Holds, Import, Instance, Member,
    ModportItem, Name, Node, Opaque, OpaqueId, Parameter, ParameterKind, PatternItem, PatternStep,
    Port, Process, Property, PropertyArm, PropertySpec, Scope, ScopeId, ScopeKind, Stmt, StmtId,
    StmtKind, Symbol, SymbolId, SymbolKind, Timing, Type, TypeKind, With,
};
pub use latch::{Branch, Unassigned};
pub use lower::lower;
pub use operations::{Operation, OperationKind};
pub use resolve::{Names, Resolution, Searched};
pub use sites::{Site, SiteKind, Sites};
pub use types::{
    ArrayTy, AssociativeTy, ClassTy, DynamicTy, EnumTy, InterfaceTy, MemberTy, Packed, Shape,
    StructTy, Ty,
};
pub use unknown::{Reason, Unknown};
pub use value::{Bit, Bits, Literal, Value, literal};

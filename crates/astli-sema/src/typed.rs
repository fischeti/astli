//! The typed body of a frame: what a body or a generate block of a
//! [`Built`] holds once elaborated and sized, for every reader that would
//! otherwise type it again.
//!
//! Its members stand in source order, each generate construct replaced by
//! the blocks it builds. Each expression carries its own type and the type
//! it is evaluated at where it stands, and where a value computed at one
//! type is used at another, a [`Convert`](ExprKind::Convert) stands between
//! them. A constant carries its value there, and keeps the expression it is
//! folded from. Each name is resolved to a [`Place`], the frame and the
//! symbol, so the variable of each iteration of a generate loop is one place
//! of its own. Statements stay statements, in their order and with their
//! timing controls.
//!
//! It adds no meaning of its own: each expression's types are
//! [`Walked::context`]'s, each value [`Walked::eval_in`]'s, each
//! declaration's type and value the [`Elaboration`]'s. The tree of each
//! expression is the one `context` walks, so the two cannot drift apart. It
//! holds nothing between runs: a walk's result, dropped when its reader is
//! done.

mod dump;
#[cfg(test)]
mod tests;

use std::ops::Index;

use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rayon::prelude::*;

use crate::bind::{Bound, bind};
use crate::built::Built;
use crate::design::{FileId, SymbolRef};
use crate::elab::{BodyId, ChildKind, Context, Elaboration, Operator, Root, Step, Walked};
use crate::hir::{self, Hir, OpaqueId, ScopeId, SymbolId, SymbolKind};
use crate::resolve::Resolution;
use crate::types::Ty;
use crate::unknown::Reason;
use crate::value::Value;

/// An [`Expr`] of a [`TypedBody`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExprId(u32);

/// A [`Stmt`] of a [`TypedBody`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StmtId(u32);

impl ExprId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl StmtId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One frame of a [`Built`], elaborated and sized: its members in source
/// order, and the statements and expressions they hold, in arenas.
#[derive(Debug, Clone)]
pub struct TypedBody {
    frame: usize,
    body: BodyId,
    file: FileId,
    members: Vec<Member>,
    stmts: Vec<Stmt>,
    exprs: Vec<Expr>,
}

impl Index<ExprId> for TypedBody {
    type Output = Expr;

    fn index(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
}

impl Index<StmtId> for TypedBody {
    type Output = Stmt;

    fn index(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.index()]
    }
}

/// Where a name's declaration lives once built.
///
/// The typed body of that frame lists the declaration: among its members,
/// or those of a class; as a formal of a subroutine; or as a local of what
/// declares it. It lists none for a label of a block or a statement, for a
/// constant a block or a subroutine declares, a `localparam` or an enum's
/// member, for the iterator of a `with`, and for a file's top level, which
/// has no typed body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// What a frame of the [`Built`] declares, by the frame's place in
    /// [`Built::frames`]: its body's or its generate block's, and a loop's
    /// genvar, whose frame is the block that iteration builds. What a
    /// statement or a subroutine declares, a `foreach`'s variable among
    /// them, is at the frame it stands in, told apart by its symbol.
    Frame { frame: usize, symbol: SymbolRef },
    /// What a package or a file's top level declares, which has one body
    /// however it is reached: a package's is typed in that body's frame of
    /// [`Built::packages`], which [`Built::frame_of`] finds. A file's top
    /// level is no frame.
    Shared { body: BodyId, symbol: SymbolRef },
}

/// One thing standing in a frame, or in a class it declares.
#[derive(Debug, Clone)]
pub enum Member {
    /// A net or a variable.
    Data(Data),
    Parameter(Parameter),
    /// Any other declaration: a port, a typedef, a genvar and an enum's
    /// member with their types, the member with its value too, and the
    /// genvar at the block an iteration builds; and what has neither, a
    /// modport, a clocking block, a covergroup, a property, whose contents
    /// are not typed.
    Declare {
        symbol: SymbolId,
        ty: Option<Ty>,
        value: Option<Value>,
    },
    /// An instance of a module, an interface or a program, and the body it
    /// builds.
    Instance(Instance),
    /// A gate, a switch, or an instance of a definition no file declares:
    /// its connections in the order written, each by itself.
    Leaf {
        symbol: SymbolId,
        connections: Vec<ExprId>,
    },
    /// An instance a `bind` adds at the end of a definition's body. Its
    /// overrides and connections are written in the `bind`'s file, and are
    /// not typed here.
    Added {
        instance: SymbolRef,
        definition: SymbolRef,
        body: BodyId,
        frame: Option<usize>,
    },
    /// A continuous assignment, each of its [`ExprKind::Assign`]s.
    Assign(Vec<ExprId>),
    Process(Process),
    Subroutine(Subroutine),
    /// A class: typed in the frame's body but not elaborated, so what its
    /// parameters decide is unknown.
    Class {
        symbol: SymbolId,
        members: Vec<Member>,
    },
    /// A generate block built where its construct stands.
    Block(Block),
    /// A generate construct sema cannot decide: any of these scopes may be
    /// built, or none.
    Undecided(Vec<ScopeId>),
    /// `alias`, the nets it joins.
    Alias(Vec<ExprId>),
    /// `default disable iff`.
    DefaultDisable(ExprId),
    /// `$fatal`, `$error`, `$warning` or `$info` among items.
    ElaborationTask(ExprId),
    /// A region sema did not lower, which may hold anything.
    Opaque(OpaqueId),
}

/// A net or a variable, a frame's or a block's local one.
#[derive(Debug, Clone)]
pub struct Data {
    /// [`Design::symbol`](crate::design::Design::symbol) gives an implicit
    /// net's, which the HIR does not hold.
    pub symbol: SymbolId,
    /// Whether it is a net its first use declares, with no declaration
    /// written.
    pub implicit: bool,
    pub ty: Ty,
    /// A net's delay.
    pub delay: Option<Timing>,
    /// Its initialiser, given to its type.
    pub init: Option<ExprId>,
}

#[derive(Debug, Clone)]
pub struct Parameter {
    pub symbol: SymbolId,
    /// Its type, or the type a type parameter names.
    pub ty: Ty,
    /// Its value in the frame; `None` for a type parameter.
    pub value: Option<Value>,
    /// Its default, given to its type in the frame's body, whether or not
    /// an instance overrides it: the instances sharing a body may differ in
    /// that, and each one's overrides say which it gives. An override is
    /// typed where the instance stands.
    pub default: Option<ExprId>,
}

/// An instance and the body it builds.
#[derive(Debug, Clone)]
pub struct Instance {
    pub symbol: SymbolId,
    pub definition: SymbolRef,
    /// The body its overrides build, shared by every instance given the
    /// same.
    pub body: BodyId,
    /// The frame of `body`, by its place in [`Built::frames`]: `None` where
    /// the `Built` did not build it for sure.
    pub frame: Option<usize>,
    /// Whether it is an array of instances, which share `body`.
    pub array: bool,
    /// Each parameter it overrides with a value, given to the parameter's
    /// type in `body`, in the order written.
    pub overrides: Vec<(SymbolId, ExprId)>,
    /// One per port of its definition, in the definition's order; two
    /// for a port connected twice, which is an error.
    pub connections: Vec<Connection>,
}

/// What an instance connects to one port of its definition.
#[derive(Debug, Clone)]
pub struct Connection {
    /// The port, its definition's symbol.
    pub port: SymbolId,
    pub direction: Option<SyntaxKind>,
    /// The port's type in the body the instance builds.
    pub ty: Ty,
    pub value: Connected,
}

#[derive(Debug, Clone)]
pub enum Connected {
    /// Nothing: the port left out, `.p()`, or a position left empty.
    Nothing,
    /// An input's, given to the port's type; any other's by itself, an
    /// output's a target the port's value is converted to. An array of
    /// instances gives each element a part of what it connects, so its
    /// connections stand by themselves.
    Expr(ExprId),
    /// What `.*` connects, which no expression spells: the declaration of
    /// the port's name where the instance stands, and the `.*`.
    Wildcard { place: Option<Place>, span: Span },
}

#[derive(Debug, Clone)]
pub struct Process {
    /// Its keyword: `ALWAYS_FF_KW`, `ASSERT_KW` and so on.
    pub kind: SyntaxKind,
    pub body: StmtId,
    pub span: Span,
}

/// A function or a task, its statements typed in the frame.
#[derive(Debug, Clone)]
pub struct Subroutine {
    /// Its own symbol, which its implicit return variable is a name of.
    pub symbol: SymbolId,
    /// Its arguments, in the order declared.
    pub formals: Vec<Formal>,
    /// What a function returns, and its implicit return variable's type;
    /// `None` for a task.
    pub returns: Option<Ty>,
    /// The variables it declares.
    pub locals: Vec<Data>,
    pub body: Vec<StmtId>,
}

/// An argument a subroutine declares.
#[derive(Debug, Clone)]
pub struct Formal {
    pub symbol: SymbolId,
    /// Its direction, or where none is written the one before it has, and
    /// the first an input's.
    pub direction: SyntaxKind,
    pub ty: Ty,
    /// What a call that leaves it out gives it: an input's given to its
    /// type, any other's by itself.
    pub default: Option<ExprId>,
}

/// A generate block built.
#[derive(Debug, Clone)]
pub struct Block {
    /// Its label, or `genblk` and its construct's place, `[i]` after it for
    /// a loop's iteration.
    pub name: Box<str>,
    /// Its scope: the arm of an `if` or a `case` that is built, or a loop's
    /// body.
    pub scope: ScopeId,
    /// Its frame, by its place in [`Built::frames`]: `None` past the
    /// generate blocks the walk enters, where nothing is built below it.
    pub frame: Option<usize>,
}

/// A statement, as the HIR's with its expressions typed.
#[derive(Debug, Clone)]
pub struct Stmt {
    pub hir: hir::StmtId,
    pub kind: StmtKind,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Empty,
    Expr(ExprId),
    Block {
        join: Option<SyntaxKind>,
        locals: Vec<Data>,
        stmts: Vec<StmtId>,
    },
    If {
        qualifier: Option<SyntaxKind>,
        /// The variables the condition's patterns declare.
        locals: Vec<Data>,
        condition: ExprId,
        then_branch: Option<StmtId>,
        else_branch: Option<StmtId>,
    },
    /// The selector and the labels at the type they are compared at,
    /// [`Walked::case_type`]'s; by themselves in a `randcase` and a
    /// `case … matches`.
    Case {
        qualifier: Option<SyntaxKind>,
        keyword: SyntaxKind,
        inside: bool,
        matches: bool,
        selector: Option<ExprId>,
        items: Vec<CaseItem>,
    },
    For {
        locals: Vec<Data>,
        init: Vec<ExprId>,
        condition: Option<ExprId>,
        step: Vec<ExprId>,
        body: Option<StmtId>,
    },
    Foreach {
        array: ExprId,
        /// Its variables, each of its array's index type. Which dimension
        /// one walks is its HIR type's [`hir::TypeKind::Index`].
        locals: Vec<Data>,
        body: Option<StmtId>,
    },
    Loop {
        keyword: SyntaxKind,
        condition: Option<ExprId>,
        body: Option<StmtId>,
    },
    Timed {
        timing: Timing,
        body: Option<StmtId>,
    },
    Wait {
        condition: Option<ExprId>,
        body: Option<StmtId>,
    },
    Disable(Option<ExprId>),
    /// In a function that returns a value, given to its return type.
    Return(Option<ExprId>),
    Break,
    Continue,
    Trigger(ExprId),
    ProceduralAssign {
        keyword: SyntaxKind,
        expr: ExprId,
    },
    Assertion {
        keyword: SyntaxKind,
        condition: ExprId,
        pass: Option<StmtId>,
        fail: Option<StmtId>,
    },
    /// Its property has no value and is not typed: the HIR's.
    ConcurrentAssertion {
        keyword: SyntaxKind,
        clock: Option<Timing>,
        disable: Option<ExprId>,
        property: hir::ExprId,
        pass: Option<StmtId>,
        fail: Option<StmtId>,
    },
    Opaque(OpaqueId),
}

#[derive(Debug, Clone)]
pub struct CaseItem {
    /// The variables its pattern declares.
    pub locals: Vec<Data>,
    /// Empty for `default`.
    pub labels: Vec<ExprId>,
    pub body: Option<StmtId>,
}

/// An event or delay control, its expressions each by itself.
#[derive(Debug, Clone)]
pub enum Timing {
    Delay(SyntaxKind, Vec<ExprId>),
    Events(Vec<Event>),
    Star,
    Repeat(ExprId, Vec<Event>),
}

#[derive(Debug, Clone)]
pub struct Event {
    pub edge: Option<SyntaxKind>,
    pub expr: ExprId,
    pub iff: Option<ExprId>,
}

/// An expression where it stands.
#[derive(Debug, Clone)]
pub struct Expr {
    /// The HIR expression it is, or converts: its span, and what a message
    /// names.
    pub hir: hir::ExprId,
    /// `hir`'s type by itself, [`Walked::expr_type`].
    pub own: Ty,
    /// The type its value has: its own, or one the expression around it
    /// evaluates it at, or for a conversion the type it converts to.
    pub ty: Ty,
    /// Its value at `ty`, where it is a constant: unknown, with its reason,
    /// where sema cannot evaluate one.
    pub value: Option<Box<Value>>,
    pub kind: ExprKind,
}

/// What an expression is, its operands typed where they stand.
#[derive(Debug, Clone)]
pub enum ExprKind {
    /// A number, a string or a time.
    Literal,
    /// A name, a package's member or a hierarchical name, at the place it
    /// resolves to; `None` where sema sees no declaration, or no frame
    /// built for it.
    Name(Option<Place>),
    /// A system function or task, named alone or called.
    System(Box<str>),
    Unary {
        op: SyntaxKind,
        operand: ExprId,
    },
    Postfix {
        op: SyntaxKind,
        operand: ExprId,
    },
    Binary {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    },
    Conditional {
        /// The variables the condition's patterns declare.
        locals: Vec<Data>,
        condition: ExprId,
        then_value: ExprId,
        else_value: ExprId,
    },
    Select {
        base: ExprId,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    },
    /// A member of a struct, a union or an object, `a.b`.
    Member {
        base: ExprId,
        name: Box<str>,
    },
    Call {
        callee: ExprId,
        args: Vec<Argument>,
    },
    Concat(Vec<ExprId>),
    Replication {
        count: ExprId,
        concat: ExprId,
    },
    /// `'{…}` or `T'{…}`: each item's value given to the slot it fills, in
    /// the order written, a `default:` once for each type of slot it fills.
    Pattern(Vec<ExprId>),
    /// `T'(x)`: its operand given to `T`, or by itself where `T` is a
    /// signing.
    Cast(ExprId),
    Inside {
        expr: ExprId,
        set: Vec<ExprId>,
    },
    /// `[lo:hi]` in an `inside` set, or a tolerance range by its operator.
    Range {
        op: SyntaxKind,
        lo: ExprId,
        hi: ExprId,
    },
    /// An assignment, its right side given to its left's type but for a
    /// compound one, whose operator sizes it. An intra-assignment timing
    /// control's expressions stand by themselves.
    Assign {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
        timing: Option<Timing>,
    },
    /// `{>>{…}}` or `{<<n{…}}`: its parts and a slice that is a value, each
    /// by itself. A slice that is a type is the HIR's.
    Stream {
        op: SyntaxKind,
        slice: Option<ExprId>,
        parts: Vec<ExprId>,
    },
    /// An implicit conversion of `operand` to this expression's type.
    Convert {
        operand: ExprId,
        change: Change,
        how: How,
    },
    /// What has a type but nothing this view sizes: a keyword, a type
    /// where a value may stand, a tagged member, `with`, what a property's
    /// or a constraint's operators build. Its operands, each by itself,
    /// where the walk gives them.
    Other(Vec<ExprId>),
}

/// How a conversion takes its operand's bits to its type, which differs
/// for one change of width: extended on the left, or padded on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// An operand taken to the type the expression around it evaluates it
    /// at: extended on the left by that type's signing.
    Operand,
    /// A value given to a target, as an assignment gives it: resized on
    /// the left by its own signing, then truncated on the left or
    /// converted.
    Given,
    /// A stream given to a target: left-aligned, zeros filling a wider
    /// one from the right, and a narrower one, which is an error, taking
    /// its leftmost bits.
    Stream,
    /// A value given to a stream it is unpacked into, which takes its
    /// leftmost bits; a narrower one is an error. It has no value, as what
    /// a target holds is not evaluated.
    Unpacked,
}

/// An argument of a call.
#[derive(Debug, Clone)]
pub struct Argument {
    /// The formal it is given to, where the callee is a subroutine sema
    /// resolves.
    pub formal: Option<SymbolRef>,
    /// An input's given to its type; any other by itself.
    pub value: ExprId,
}

/// What an implicit conversion changes: as many as it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Change {
    /// Its width: extended or truncated.
    pub width: bool,
    /// Its signing.
    pub sign: bool,
    /// Whether a bit may be `x` or `z`: from two states to four, or from
    /// four to two, which turns them into 0.
    pub states: bool,
    /// What kind of type it is: an integral value to a real, a string or
    /// an aggregate, or back. Between packed types, a conversion that
    /// changes none of these reads the same bits as another packed type,
    /// an enum or a struct as a vector, or the other way.
    pub ty: bool,
}

impl Change {
    fn between(from: &Ty, to: &Ty) -> Change {
        match (from, to) {
            (Ty::Packed(from), Ty::Packed(to)) => Change {
                width: from.width != to.width,
                sign: from.signed != to.signed,
                states: from.four_state != to.four_state,
                ty: false,
            },
            _ => Change {
                ty: true,
                ..Change::default()
            },
        }
    }
}

impl TypedBody {
    /// The typed body of `built`'s frame at `frame`, its place in
    /// [`Built::frames`].
    pub fn new(elaboration: &Elaboration, built: &Built, frame: usize) -> TypedBody {
        let at = &built.frames()[frame];
        let hir = &elaboration.design()[at.file];
        let mut builder = Builder {
            elaboration,
            built,
            frame,
            body: at.body,
            file: at.file,
            hir,
            walked: &elaboration.walk(at.body),
            function: None,
            stmts: Vec::new(),
            exprs: Vec::with_capacity(64),
        };
        let mut members = builder.frame_members(at.scope);
        builder.added(at.scope, &mut members);
        TypedBody {
            frame,
            body: at.body,
            file: at.file,
            members,
            stmts: builder.stmts,
            exprs: builder.exprs,
        }
    }

    /// `f` of each frame's typed body, in the order of [`Built::frames`]:
    /// built in parallel, a frame per task, each dropped once `f` is done
    /// with it unless `f` keeps it. A thread holds one at a time, so what
    /// it holds is bounded by the largest frame. The packages' are those of
    /// [`Built::packages`], a `Built` of their own, as what the tops build
    /// holds none.
    pub fn each<R: Send>(
        elaboration: &Elaboration,
        built: &Built,
        f: impl Fn(TypedBody) -> R + Sync,
    ) -> Vec<R> {
        (0..built.frames().len())
            .into_par_iter()
            .with_max_len(1)
            .map(|frame| f(TypedBody::new(elaboration, built, frame)))
            .collect()
    }

    /// Its frame, by its place in [`Built::frames`].
    pub fn frame(&self) -> usize {
        self.frame
    }

    pub fn body(&self) -> BodyId {
        self.body
    }

    /// The file its HIR ids are of.
    pub fn file(&self) -> FileId {
        self.file
    }

    /// What the frame holds: the genvar of the iteration it is and its
    /// implicit nets, then what is written in source order, then what a
    /// `bind` adds.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Every expression, each after its operands.
    pub fn exprs(&self) -> impl Iterator<Item = (ExprId, &Expr)> {
        (self.exprs.iter().enumerate()).map(|(i, expr)| (ExprId(i as u32), expr))
    }

    /// Every statement, each after what it holds.
    pub fn stmts(&self) -> impl Iterator<Item = (StmtId, &Stmt)> {
        (self.stmts.iter().enumerate()).map(|(i, stmt)| (StmtId(i as u32), stmt))
    }

    /// The operands of `expr`, as its kind holds them, in order.
    pub fn operands(&self, expr: ExprId, mut f: impl FnMut(ExprId)) {
        match &self[expr].kind {
            ExprKind::Literal | ExprKind::Name(_) | ExprKind::System(_) => {}
            ExprKind::Unary { operand, .. }
            | ExprKind::Postfix { operand, .. }
            | ExprKind::Cast(operand)
            | ExprKind::Convert { operand, .. } => f(*operand),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Range {
                lo: lhs, hi: rhs, ..
            }
            | ExprKind::Assign { lhs, rhs, .. } => {
                f(*lhs);
                f(*rhs);
            }
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => {
                f(*condition);
                f(*then_value);
                f(*else_value);
            }
            ExprKind::Select { base, index, range } => {
                f(*base);
                f(*index);
                if let Some((_, end)) = range {
                    f(*end);
                }
            }
            ExprKind::Member { base, .. } => f(*base),
            ExprKind::Call { callee, args } => {
                f(*callee);
                args.iter().for_each(|arg| f(arg.value));
            }
            ExprKind::Replication { count, concat } => {
                f(*count);
                f(*concat);
            }
            ExprKind::Inside { expr, set } => {
                f(*expr);
                set.iter().copied().for_each(f);
            }
            ExprKind::Stream { slice, parts, .. } => slice.iter().chain(parts).copied().for_each(f),
            ExprKind::Concat(items) | ExprKind::Pattern(items) | ExprKind::Other(items) => {
                items.iter().copied().for_each(f)
            }
        }
    }
}

/// Whether an operator applied at its context's type takes its operands
/// there, rather than computing at its own type and being converted: as
/// `a + b` given to a wider target computes its carry.
fn transparent(hir: &Hir, expr: hir::ExprId, ty: &Ty) -> bool {
    match &hir[expr].kind {
        hir::ExprKind::Literal { .. } | hir::ExprKind::Conditional { .. } => true,
        hir::ExprKind::Unary { op, .. } => matches!(op, PLUS | MINUS | TILDE),
        hir::ExprKind::Binary { op, .. } => matches!(
            Operator::of(*op),
            Some(Operator::Context | Operator::Power | Operator::Shift)
        ),
        hir::ExprKind::Pattern { ty: None, .. } => true,
        // Given to an unpacked array, each part fills an element.
        hir::ExprKind::Concat(_) => matches!(ty, Ty::Array(_) | Ty::Dynamic(_)),
        _ => false,
    }
}

/// When an expression is folded to a constant.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    Never,
    /// Where each operand is a constant.
    Operands,
    /// Where each operand is, or where its value is known whatever they
    /// are: a system function, a method, a member, which may ask only a
    /// type, as `$bits(x)` does.
    Known,
    Always,
}

/// What a constant is folded to.
struct Folded {
    /// At the type its node has.
    node: Box<Value>,
    /// At the type it stands at, where it is converted to it.
    operand: Option<Box<Value>>,
    /// Given to its target, where it is.
    given: Option<Box<Value>>,
}

struct Builder<'a> {
    elaboration: &'a Elaboration,
    built: &'a Built,
    frame: usize,
    body: BodyId,
    file: FileId,
    hir: &'a Hir,
    walked: &'a Walked<'a>,
    /// The function whose body is typed, if it returns a value.
    function: Option<SymbolId>,
    stmts: Vec<Stmt>,
    exprs: Vec<Expr>,
}

impl Builder<'_> {
    fn symbol_type(&self, symbol: SymbolId) -> Ty {
        let at = SymbolRef {
            file: self.file,
            symbol,
        };
        self.elaboration.symbol_type(self.body, at)
    }

    // ------------------------------------------------------------- members

    /// The members of the frame's scope, each generate construct replaced
    /// by what it builds.
    fn frame_members(&mut self, scope: ScopeId) -> Vec<Member> {
        let elaboration = self.elaboration;
        let children = elaboration.children(self.body);
        let mut built = (children.iter())
            .filter(|child| {
                matches!(
                    child.kind,
                    ChildKind::Block { .. } | ChildKind::Undecided { .. }
                )
            })
            .peekable();
        let mut members = self.unwritten(scope);
        for member in &self.hir[scope].members {
            let arms: Vec<ScopeId> = match member {
                hir::Member::GenerateIf(arms) | hir::Member::GenerateCase { arms, .. } => {
                    arms.iter().map(|arm| arm.body).collect()
                }
                hir::Member::GenerateFor { body, .. } | hir::Member::Generate(body) => {
                    vec![*body]
                }
                member => {
                    self.member(member, &mut members);
                    continue;
                }
            };
            // The blocks a construct builds follow one another, in the order
            // of the constructs.
            while let Some(child) = built.next_if(|child| match &child.kind {
                ChildKind::Block { body } => arms.contains(&elaboration.scope(*body).1),
                ChildKind::Undecided { scopes, .. } => scopes.iter().all(|it| arms.contains(it)),
                _ => false,
            }) {
                members.push(match &child.kind {
                    ChildKind::Block { body } => Member::Block(Block {
                        name: child.name.clone(),
                        scope: elaboration.scope(*body).1,
                        frame: self.built.frame_of(*body),
                    }),
                    ChildKind::Undecided { scopes, .. } => Member::Undecided(scopes.clone()),
                    _ => unreachable!("only blocks are taken"),
                });
            }
        }
        members
    }

    /// What the frame declares with no declaration written in its scope:
    /// the genvar of the iteration it is, and the nets names in it declare
    /// by their use, in the order of their first.
    fn unwritten(&mut self, scope: ScopeId) -> Vec<Member> {
        let elaboration = self.elaboration;
        let genvar = elaboration.loop_genvar(self.body).map(|(symbol, value)| {
            let ty = Some(self.symbol_type(symbol));
            let value = Some(value);
            Member::Declare { symbol, ty, value }
        });
        let nets = (elaboration.names(self.file).implicit())
            .filter(|(_, net)| net.scope == scope)
            .filter_map(|(symbol, net)| match &net.kind {
                SymbolKind::Net(data) => Some(Member::Data(self.data(symbol, data))),
                _ => None,
            });
        genvar.into_iter().chain(nets).collect()
    }

    /// The members of a class's scope.
    fn members(&mut self, scope: ScopeId) -> Vec<Member> {
        let mut members = Vec::new();
        for member in &self.hir[scope].members {
            self.member(member, &mut members);
        }
        members
    }

    fn member(&mut self, member: &hir::Member, members: &mut Vec<Member>) {
        let own = |builder: &mut Self, exprs: &[hir::ExprId]| -> Vec<ExprId> {
            (exprs.iter())
                .map(|&expr| builder.root(expr, Root::Own))
                .collect()
        };
        match member {
            hir::Member::Declare(symbol) => {
                if let Some(member) = self.declared(*symbol) {
                    members.push(member);
                }
            }
            hir::Member::Assign(assignments) => {
                members.push(Member::Assign(own(self, assignments)))
            }
            hir::Member::Process(process) => {
                let body = self.stmt(process.body);
                members.push(Member::Process(Process {
                    kind: process.kind,
                    body,
                    span: process.span,
                }));
            }
            hir::Member::Alias(nets) => members.push(Member::Alias(own(self, nets))),
            hir::Member::DefaultDisable(expr) => {
                members.push(Member::DefaultDisable(self.root(*expr, Root::Own)))
            }
            hir::Member::ElaborationTask(expr) => {
                members.push(Member::ElaborationTask(self.root(*expr, Root::Own)))
            }
            hir::Member::Opaque(opaque) => members.push(Member::Opaque(*opaque)),
            // What elaboration has applied already, or names alone.
            hir::Member::Import(_)
            | hir::Member::Bind(_)
            | hir::Member::Defparam(_)
            | hir::Member::DefaultClocking(_) => {}
            hir::Member::GenerateIf(_)
            | hir::Member::GenerateCase { .. }
            | hir::Member::GenerateFor { .. }
            | hir::Member::Generate(_) => {}
        }
    }

    fn declared(&mut self, symbol: SymbolId) -> Option<Member> {
        let hir = self.hir;
        Some(match &hir[symbol].kind {
            SymbolKind::Net(data) | SymbolKind::Variable(data) => {
                Member::Data(self.data(symbol, data))
            }
            SymbolKind::Parameter(parameter) => {
                let ty = self.symbol_type(symbol);
                let default = (parameter.value)
                    .filter(|_| !parameter.is_type)
                    .map(|value| self.root(value, Root::Given(&ty)));
                let value = (!parameter.is_type).then(|| self.elaboration.value(self.body, symbol));
                Member::Parameter(Parameter {
                    symbol,
                    ty,
                    value,
                    default,
                })
            }
            SymbolKind::Port(_) | SymbolKind::Typedef(_) | SymbolKind::Genvar(_) => {
                Member::Declare {
                    symbol,
                    ty: Some(self.symbol_type(symbol)),
                    value: None,
                }
            }
            SymbolKind::EnumMember { .. } => Member::Declare {
                symbol,
                ty: Some(self.symbol_type(symbol)),
                value: Some(self.elaboration.value(self.body, symbol)),
            },
            SymbolKind::Instance(instance) => self.instance(symbol, instance),
            SymbolKind::Subroutine {
                scope,
                ports,
                returns,
                body,
                ..
            } => {
                let formals = self.formals(ports);
                let outer = std::mem::replace(&mut self.function, returns.as_ref().map(|_| symbol));
                let locals = self.locals(*scope);
                let body = body.iter().map(|&stmt| self.stmt(stmt)).collect();
                self.function = outer;
                Member::Subroutine(Subroutine {
                    symbol,
                    formals,
                    returns: returns.as_ref().map(|_| self.symbol_type(symbol)),
                    locals,
                    body,
                })
            }
            SymbolKind::Class(class) => Member::Class {
                symbol,
                members: self.members(class.scope),
            },
            // Reached through the statement or the construct holding it.
            SymbolKind::Block(_) | SymbolKind::Label(_) => return None,
            _ => Member::Declare {
                symbol,
                ty: None,
                value: None,
            },
        })
    }

    fn data(&mut self, symbol: SymbolId, data: &hir::Data) -> Data {
        let ty = self.symbol_type(symbol);
        let init = data.init.map(|init| self.root(init, Root::Given(&ty)));
        let delay = data.delay.as_ref().map(|delay| self.timing(delay));
        let at = SymbolRef {
            file: self.file,
            symbol,
        };
        Data {
            symbol,
            implicit: self.elaboration.design().is_implicit(at),
            ty,
            delay,
            init,
        }
    }

    /// The arguments a subroutine declares, its `ports`.
    fn formals(&mut self, ports: &[SymbolId]) -> Vec<Formal> {
        let hir = self.hir;
        let mut direction = INPUT_KW;
        let mut formals = Vec::new();
        for &symbol in ports {
            let SymbolKind::Port(port) = &hir[symbol].kind else {
                continue;
            };
            direction = port.direction.unwrap_or(direction);
            let ty = self.symbol_type(symbol);
            let stands = match direction {
                INPUT_KW => Root::Given(&ty),
                _ => Root::Own,
            };
            let default = port.default.map(|default| self.root(default, stands));
            formals.push(Formal {
                symbol,
                direction,
                ty,
                default,
            });
        }
        formals
    }

    /// The variables patterns declare, in the scope they match in.
    fn matched(&mut self, scope: Option<ScopeId>) -> Vec<Data> {
        scope.map_or_else(Vec::new, |scope| self.locals(scope))
    }

    /// The variables a block, a loop's header or a subroutine declares.
    fn locals(&mut self, scope: ScopeId) -> Vec<Data> {
        let hir = self.hir;
        let mut locals = Vec::new();
        for member in &hir[scope].members {
            if let hir::Member::Declare(symbol) = member
                && let SymbolKind::Variable(data) = &hir[*symbol].kind
            {
                locals.push(self.data(*symbol, data));
            }
        }
        locals
    }

    fn instance(&mut self, symbol: SymbolId, instance: &hir::Instance) -> Member {
        let elaboration = self.elaboration;
        let at = SymbolRef {
            file: self.file,
            symbol,
        };
        let built = match instance.gate {
            Some(_) => None,
            None => elaboration.child(self.body, at),
        };
        let Some((definition, body)) = built else {
            let connections = (instance.connections.iter())
                .filter_map(|arg| match arg {
                    hir::Arg::Positional(value) | hir::Arg::Named { value, .. } => *value,
                    hir::Arg::Implicit { value, .. } => Some(*value),
                    hir::Arg::Wildcard(_) => None,
                })
                .map(|value| self.root(value, Root::Own))
                .collect();
            return Member::Leaf {
                symbol,
                connections,
            };
        };
        let theirs = &elaboration.design()[definition.file];
        let mut overrides = Vec::new();
        for (parameter, value) in elaboration.overrides(at) {
            if let SymbolKind::Parameter(hir::Parameter { is_type: false, .. }) =
                theirs[parameter].kind
            {
                let ty = elaboration.type_of(body, parameter);
                overrides.push((parameter, self.root(value, Root::Given(&ty))));
            }
        }
        let array = !instance.dims.is_empty();
        let bound = elaboration.connections(at);
        let ports = match &theirs[definition.symbol].kind {
            SymbolKind::Definition { ports, .. } => ports.as_slice(),
            _ => &[],
        };
        let mut connections = Vec::new();
        for &port in ports {
            let at = SymbolRef {
                file: definition.file,
                symbol: port,
            };
            let direction = match &theirs[port].kind {
                // It is given no value, whatever the port before it is.
                _ if elaboration.interface_port(at).is_some() => None,
                SymbolKind::Port(port) => port.direction,
                _ => None,
            };
            let ty = elaboration.type_of(body, port);
            let given = direction == Some(INPUT_KW) && !array;
            let stands = match given {
                true => Root::Given(&ty),
                false => Root::Own,
            };
            // A port connected twice, which is an error, has both.
            let mut values: Vec<Connected> = (bound.iter())
                .filter(|(it, _)| *it == port)
                .map(|(_, bound)| match bound {
                    Bound::Expr(value) => Connected::Expr(self.root(*value, stands)),
                    Bound::Name(found, span) => {
                        // A `.name` spells its name; a `.*` spells none.
                        let spelled = instance.connections.iter().find_map(|arg| match arg {
                            hir::Arg::Implicit { name, value } if name.span == *span => {
                                Some(*value)
                            }
                            _ => None,
                        });
                        match spelled {
                            Some(value) => Connected::Expr(self.root(value, stands)),
                            None => Connected::Wildcard {
                                place: match found {
                                    Resolution::Declared(at) => self.declaration(*at),
                                    _ => None,
                                },
                                span: *span,
                            },
                        }
                    }
                })
                .collect();
            if values.is_empty() {
                values.push(Connected::Nothing);
            }
            for value in values {
                connections.push(Connection {
                    port,
                    direction,
                    ty: ty.clone(),
                    value,
                });
            }
        }
        Member::Instance(Instance {
            symbol,
            definition,
            body,
            frame: self.built.frame_of(body),
            array,
            overrides,
            connections,
        })
    }

    /// The instances a `bind` adds to the frame's body, at its end.
    fn added(&mut self, scope: ScopeId, members: &mut Vec<Member>) {
        for child in self.elaboration.children(self.body).iter() {
            let ChildKind::Instance {
                symbol,
                definition,
                body,
                ..
            } = child.kind
            else {
                continue;
            };
            let design = self.elaboration.design();
            if symbol.file == self.file && design.symbol(symbol).scope == scope {
                continue;
            }
            members.push(Member::Added {
                instance: symbol,
                definition,
                body,
                frame: self.built.frame_of(body),
            });
        }
    }

    // ---------------------------------------------------------- statements

    fn stmt(&mut self, id: hir::StmtId) -> StmtId {
        let hir = self.hir;
        let branch =
            |builder: &mut Self, stmt: &Option<hir::StmtId>| stmt.map(|it| builder.stmt(it));
        let own = |builder: &mut Self, expr: hir::ExprId| builder.root(expr, Root::Own);
        let kind = match &hir[id].kind {
            hir::StmtKind::Empty => StmtKind::Empty,
            hir::StmtKind::Expr(expr) => StmtKind::Expr(own(self, *expr)),
            hir::StmtKind::Block { scope, join, stmts } => StmtKind::Block {
                join: *join,
                locals: self.locals(*scope),
                stmts: stmts.iter().map(|&stmt| self.stmt(stmt)).collect(),
            },
            hir::StmtKind::If {
                qualifier,
                matched,
                condition,
                then_branch,
                else_branch,
            } => StmtKind::If {
                qualifier: *qualifier,
                locals: self.matched(*matched),
                condition: own(self, *condition),
                then_branch: branch(self, then_branch),
                else_branch: branch(self, else_branch),
            },
            hir::StmtKind::Case {
                qualifier,
                keyword,
                inside,
                matches,
                selector,
                items,
            } => {
                let labels: Vec<hir::ExprId> = items
                    .iter()
                    .flat_map(|item| item.labels.iter().copied())
                    .collect();
                // A `randcase`'s labels are weights, and a `case … matches`'s
                // patterns.
                let compared = selector
                    .filter(|_| !*matches && *keyword != RANDCASE_KW)
                    .map(|selector| self.walked.case_type(selector, &labels));
                let at = |builder: &mut Self, expr: hir::ExprId| match &compared {
                    Some(ty) => builder.root(expr, Root::At(ty)),
                    None => builder.root(expr, Root::Own),
                };
                let selector = selector.map(|selector| at(self, selector));
                let items = (items.iter())
                    .map(|item| CaseItem {
                        locals: self.matched(item.matched),
                        labels: item.labels.iter().map(|&label| at(self, label)).collect(),
                        body: branch(self, &item.body),
                    })
                    .collect();
                StmtKind::Case {
                    qualifier: *qualifier,
                    keyword: *keyword,
                    inside: *inside,
                    matches: *matches,
                    selector,
                    items,
                }
            }
            hir::StmtKind::For { header, body } => StmtKind::For {
                locals: self.locals(header.scope),
                init: header.init.iter().map(|&it| own(self, it)).collect(),
                condition: header.condition.map(|it| own(self, it)),
                step: header.step.iter().map(|&it| own(self, it)).collect(),
                body: branch(self, body),
            },
            hir::StmtKind::Foreach { scope, array, body } => StmtKind::Foreach {
                array: own(self, *array),
                locals: self.locals(*scope),
                body: branch(self, body),
            },
            hir::StmtKind::Loop {
                keyword,
                condition,
                body,
            } => StmtKind::Loop {
                keyword: *keyword,
                condition: condition.map(|it| own(self, it)),
                body: branch(self, body),
            },
            hir::StmtKind::Timed { timing, body } => StmtKind::Timed {
                timing: self.timing(timing),
                body: branch(self, body),
            },
            hir::StmtKind::Wait { condition, body } => StmtKind::Wait {
                condition: condition.map(|it| own(self, it)),
                body: branch(self, body),
            },
            hir::StmtKind::Disable(name) => StmtKind::Disable(name.map(|it| own(self, it))),
            hir::StmtKind::Return(value) => {
                StmtKind::Return(value.map(|value| match self.function {
                    Some(function) => {
                        let ty = self.symbol_type(function);
                        self.root(value, Root::Given(&ty))
                    }
                    None => own(self, value),
                }))
            }
            hir::StmtKind::Break => StmtKind::Break,
            hir::StmtKind::Continue => StmtKind::Continue,
            hir::StmtKind::Trigger(event) => StmtKind::Trigger(own(self, *event)),
            hir::StmtKind::ProceduralAssign { keyword, expr } => StmtKind::ProceduralAssign {
                keyword: *keyword,
                expr: own(self, *expr),
            },
            hir::StmtKind::Assertion {
                keyword,
                condition,
                pass,
                fail,
            } => StmtKind::Assertion {
                keyword: *keyword,
                condition: own(self, *condition),
                pass: branch(self, pass),
                fail: branch(self, fail),
            },
            hir::StmtKind::ConcurrentAssertion {
                keyword,
                spec,
                pass,
                fail,
            } => StmtKind::ConcurrentAssertion {
                keyword: *keyword,
                clock: spec.clock.as_ref().map(|clock| self.timing(clock)),
                disable: spec.disable.map(|it| own(self, it)),
                property: spec.property,
                pass: branch(self, pass),
                fail: branch(self, fail),
            },
            hir::StmtKind::Opaque(opaque) => StmtKind::Opaque(*opaque),
        };
        self.stmts.push(Stmt { hir: id, kind });
        StmtId(self.stmts.len() as u32 - 1)
    }

    fn timing(&mut self, timing: &hir::Timing) -> Timing {
        match timing {
            hir::Timing::Delay(op, values) => Timing::Delay(
                *op,
                values.iter().map(|&it| self.root(it, Root::Own)).collect(),
            ),
            hir::Timing::Events(events) => Timing::Events(self.events(events)),
            hir::Timing::Star => Timing::Star,
            hir::Timing::Repeat(count, events) => {
                Timing::Repeat(self.root(*count, Root::Own), self.events(events))
            }
        }
    }

    fn events(&mut self, events: &[hir::Event]) -> Vec<Event> {
        (events.iter())
            .map(|event| Event {
                edge: event.edge,
                expr: self.root(event.expr, Root::Own),
                iff: event.iff.map(|iff| self.root(iff, Root::Own)),
            })
            .collect()
    }

    // --------------------------------------------------------- expressions

    /// `root`, standing as `stands` says, and what it is made of, each where
    /// it stands.
    fn root(&mut self, root: hir::ExprId, stands: Root) -> ExprId {
        let walked = self.walked;
        // What the walk is inside of: each expression, and where its
        // operands start in `done`, and what they are made of in `exprs`.
        let mut around: Vec<(Context, usize, usize)> = Vec::new();
        let mut done = Vec::new();
        walked.nested(root, stands, |step| match step {
            Step::Into(context) => around.push((context, done.len(), self.exprs.len())),
            Step::Out => {
                let (context, from, start) = around.pop().expect("left once entered");
                let expr = context.expr;
                let id = self.node(context, &done[from..], start);
                done.truncate(from);
                done.push((expr, id));
            }
        });
        let (_, root) = done.pop().expect("a root is walked");
        root
    }

    /// The expression `context` gives, from its `operands`, each with the
    /// HIR expression it stands for: converted as it stands, and folded
    /// where it is a constant. Its operands' nodes are those from `start`
    /// on.
    fn node(
        &mut self,
        context: Context,
        operands: &[(hir::ExprId, ExprId)],
        start: usize,
    ) -> ExprId {
        let hir = self.hir;
        let expr = context.expr;
        let (kind, fold) = self.kind(expr, operands);
        // A hierarchical name's base names a scope, not a value of the
        // name's.
        let operands = match kind {
            ExprKind::Name(_) if !operands.is_empty() => {
                self.exprs.truncate(start);
                &[]
            }
            _ => operands,
        };
        let transparent = transparent(hir, expr, &context.ty);
        let folded = self.values(&context, &kind, fold, operands, transparent);
        let (value, operand, given) = match folded {
            Some(folded) => (Some(folded.node), folded.operand, folded.given),
            None => (None, None, None),
        };
        let Context {
            own, ty, target, ..
        } = context;
        let converted = (!transparent && ty != own).then(|| ty.clone());
        let mut id = self.push(Expr {
            hir: expr,
            ty: if transparent { ty } else { own.clone() },
            own,
            value,
            kind,
        });
        if let Some(ty) = converted {
            id = self.convert(id, ty, How::Operand, operand);
        }
        if let Some(target) = target {
            if target != self[id].ty {
                let how = match hir[expr].kind {
                    hir::ExprKind::Stream { .. } => How::Stream,
                    _ => How::Given,
                };
                id = self.convert(id, target, how, given);
            } else if given.is_some() {
                // Given to what it is already, it is evaluated as given: a
                // concatenation's parts as an unpacked array's elements.
                self.exprs[id.index()].value = given;
            }
        }
        id
    }

    /// What the expression `context` gives, of `kind`, is folded to, where
    /// it is a constant.
    fn values(
        &self,
        context: &Context,
        kind: &ExprKind,
        fold: Fold,
        operands: &[(hir::ExprId, ExprId)],
        transparent: bool,
    ) -> Option<Folded> {
        let folded = match fold {
            Fold::Never => return None,
            Fold::Always => true,
            // A call's callee is no operand to fold.
            Fold::Operands | Fold::Known => match kind {
                ExprKind::Call { args, .. } => args.iter().all(|arg| self.is_constant(arg.value)),
                _ => operands.iter().all(|(_, it)| self.is_constant(*it)),
            },
        };
        if !folded && fold != Fold::Known {
            return None;
        }
        let at = |ty: &Ty| {
            self.walked.eval_in(&Context {
                expr: context.expr,
                own: context.own.clone(),
                ty: ty.clone(),
                target: None,
            })
        };
        let node = at(match transparent {
            true => &context.ty,
            false => &context.own,
        });
        // Of what may ask only a type, a value known whatever the operands
        // are.
        if !folded && node.reason().is_some() {
            return None;
        }
        let converted = !transparent && context.ty != context.own;
        Some(Folded {
            node: node.into(),
            operand: converted.then(|| at(&context.ty).into()),
            given: (context.target.is_some()).then(|| self.walked.eval_in(context).into()),
        })
    }

    fn convert(&mut self, operand: ExprId, to: Ty, how: How, value: Option<Box<Value>>) -> ExprId {
        let from = &self[operand];
        let expr = Expr {
            hir: from.hir,
            own: from.own.clone(),
            value,
            kind: ExprKind::Convert {
                operand,
                change: Change::between(&from.ty, &to),
                how,
            },
            ty: to,
        };
        self.push(expr)
    }

    fn push(&mut self, expr: Expr) -> ExprId {
        self.exprs.push(expr);
        ExprId(self.exprs.len() as u32 - 1)
    }

    fn is_constant(&self, expr: ExprId) -> bool {
        self[expr].value.is_some()
    }

    /// What `expr` is, from its operands, and when it is folded. Where the
    /// walk did not give an operand, as it gives none of what has no value,
    /// the operands it did give stand by themselves.
    fn kind(&mut self, expr: hir::ExprId, operands: &[(hir::ExprId, ExprId)]) -> (ExprKind, Fold) {
        (self.operator(expr, operands)).unwrap_or_else(|| {
            let all = operands.iter().map(|it| it.1).collect();
            (ExprKind::Other(all), Fold::Never)
        })
    }

    fn operator(
        &mut self,
        expr: hir::ExprId,
        operands: &[(hir::ExprId, ExprId)],
    ) -> Option<(ExprKind, Fold)> {
        use Fold::*;
        let hir = self.hir;
        let find = |hir: hir::ExprId| operands.iter().find(|(it, _)| *it == hir).map(|it| it.1);
        let list = |exprs: &[hir::ExprId]| exprs.iter().map(|&it| find(it)).collect::<Option<_>>();
        Some(match &hir[expr].kind {
            hir::ExprKind::Literal { .. } | hir::ExprKind::Time { .. } => {
                (ExprKind::Literal, Always)
            }
            hir::ExprKind::Name(_) | hir::ExprKind::Scoped { .. } => {
                let resolved = self.resolved(expr);
                (ExprKind::Name(self.place(expr)), self.fold_name(resolved))
            }
            // A callee, or what only running gives, as `$time`.
            hir::ExprKind::System(name) => (ExprKind::System(name.clone()), Never),
            hir::ExprKind::Unary { op, operand } => {
                let fold = match op {
                    PLUS_PLUS | MINUS_MINUS | NEW_KW => Never,
                    _ => Operands,
                };
                let operand = find(*operand)?;
                (ExprKind::Unary { op: *op, operand }, fold)
            }
            hir::ExprKind::Postfix { op, operand } => {
                let operand = find(*operand)?;
                (ExprKind::Postfix { op: *op, operand }, Never)
            }
            hir::ExprKind::Binary { op, lhs, rhs } => {
                let (lhs, rhs) = (find(*lhs)?, find(*rhs)?);
                (ExprKind::Binary { op: *op, lhs, rhs }, Operands)
            }
            hir::ExprKind::Conditional {
                matched,
                condition,
                then_value,
                else_value,
            } => {
                let kind = ExprKind::Conditional {
                    locals: self.matched(*matched),
                    condition: find(*condition)?,
                    then_value: find(*then_value)?,
                    else_value: find(*else_value)?,
                };
                (kind, Operands)
            }
            hir::ExprKind::Select { base, index, range } => {
                let range = match range {
                    Some((op, end)) => Some((*op, find(*end)?)),
                    None => None,
                };
                let (base, index) = (find(*base)?, find(*index)?);
                (ExprKind::Select { base, index, range }, Operands)
            }
            hir::ExprKind::Member { base, name } => {
                let cx = self.elaboration.cx(self.body);
                match self.elaboration.hierarchy(cx, *base) {
                    // A name through an instance, a generate block or an
                    // interface: a place of the body it names.
                    Some(body) => {
                        let (file, scope) = self.elaboration.scope(body);
                        let design = self.elaboration.design();
                        let at = (self.resolved(expr)).or_else(|| {
                            let symbol = design.declared(file, scope, &name.text)?;
                            Some(SymbolRef { file, symbol })
                        });
                        let place = at.and_then(|symbol| {
                            let frame = self.built.frame_of(body)?;
                            Some(Place::Frame { frame, symbol })
                        });
                        (ExprKind::Name(place), self.fold_name(at))
                    }
                    None => {
                        let base = find(*base)?;
                        let name = name.text.clone();
                        (ExprKind::Member { base, name }, Known)
                    }
                }
            }
            hir::ExprKind::Call { callee, args } => {
                let callee_typed = find(*callee)?;
                let formals = self.arguments(*callee, args);
                let args = (args.iter())
                    .filter_map(|arg| match arg {
                        hir::Arg::Positional(value) | hir::Arg::Named { value, .. } => *value,
                        hir::Arg::Implicit { value, .. } => Some(*value),
                        hir::Arg::Wildcard(_) => None,
                    })
                    .filter_map(|value| {
                        let formal = formals.iter().find(|(it, _)| *it == value);
                        let formal = formal.map(|it| it.1);
                        Some(Argument {
                            formal,
                            value: find(value)?,
                        })
                    })
                    .collect();
                let fold = match &hir[*callee].kind {
                    hir::ExprKind::System(_) | hir::ExprKind::Member { .. } => Known,
                    _ => Operands,
                };
                let callee = callee_typed;
                (ExprKind::Call { callee, args }, fold)
            }
            hir::ExprKind::Concat(parts) => (ExprKind::Concat(list(parts)?), Operands),
            hir::ExprKind::Replication { count, concat } => {
                let (count, concat) = (find(*count)?, find(*concat)?);
                (ExprKind::Replication { count, concat }, Operands)
            }
            hir::ExprKind::Pattern { .. } => {
                let items = operands.iter().map(|it| it.1).collect();
                (ExprKind::Pattern(items), Operands)
            }
            hir::ExprKind::Stream { op, slice, concat } => {
                let hir::ExprKind::Concat(parts) = &hir[*concat].kind else {
                    return None;
                };
                let slice = slice.and_then(find);
                let parts = list(parts)?;
                (
                    ExprKind::Stream {
                        op: *op,
                        slice,
                        parts,
                    },
                    Operands,
                )
            }
            hir::ExprKind::Cast { operand, .. } => (ExprKind::Cast(find(*operand)?), Operands),
            hir::ExprKind::Inside { expr: tested, set } => {
                let (expr, set) = (find(*tested)?, list(set)?);
                (ExprKind::Inside { expr, set }, Operands)
            }
            hir::ExprKind::Range { op, lo, hi } => {
                let (lo, hi) = (find(*lo)?, find(*hi)?);
                (ExprKind::Range { op: *op, lo, hi }, Operands)
            }
            hir::ExprKind::Assign {
                op,
                lhs: written,
                rhs,
                timing,
            } => {
                let (lhs, rhs) = (find(*written)?, find(*rhs)?);
                // Unpacked into a stream, a value is not given as to a
                // vector.
                if let hir::ExprKind::Stream { .. } = hir[*written].kind
                    && let ExprKind::Convert {
                        how: how @ How::Given,
                        ..
                    } = &mut self.exprs[rhs.index()].kind
                {
                    *how = How::Unpacked;
                    self.exprs[rhs.index()].value = None;
                }
                let timing = timing.as_ref().map(|timing| self.timing(timing));
                let op = *op;
                (
                    ExprKind::Assign {
                        op,
                        lhs,
                        rhs,
                        timing,
                    },
                    Never,
                )
            }
            _ => return None,
        })
    }

    /// When a name of `at` is folded: where it is a constant.
    fn fold_name(&self, at: Option<SymbolRef>) -> Fold {
        let design = self.elaboration.design();
        match at.map(|at| &design.symbol(at).kind) {
            Some(
                SymbolKind::Parameter(hir::Parameter { is_type: false, .. })
                | SymbolKind::EnumMember { .. }
                | SymbolKind::Genvar(_),
            ) => Fold::Always,
            _ => Fold::Never,
        }
    }

    /// The formal each argument of a call of `callee` is given to, by the
    /// argument's value, where the callee is a subroutine sema resolves.
    fn arguments(&self, callee: hir::ExprId, args: &[hir::Arg]) -> Vec<(hir::ExprId, SymbolRef)> {
        let design = self.elaboration.design();
        let Some(subroutine) = self.resolved(callee) else {
            return Vec::new();
        };
        let SymbolKind::Subroutine { ports, .. } = &design.symbol(subroutine).kind else {
            return Vec::new();
        };
        let theirs = &design[subroutine.file];
        let names = self.elaboration.names(self.file);
        (bind(theirs, ports, args, names).into_iter())
            .filter_map(|(formal, bound)| match bound {
                Bound::Expr(value) => Some((
                    value,
                    SymbolRef {
                        file: subroutine.file,
                        symbol: formal,
                    },
                )),
                Bound::Name(..) => None,
            })
            .collect()
    }

    fn resolved(&self, expr: hir::ExprId) -> Option<SymbolRef> {
        match self.elaboration.names(self.file).expr(expr) {
            Some(Resolution::Declared(at)) => Some(at),
            _ => None,
        }
    }

    /// The place `expr`, a name, resolves to.
    fn place(&self, expr: hir::ExprId) -> Option<Place> {
        self.declaration(self.resolved(expr)?)
    }

    /// The place of the declaration `at`, seen from the frame: of the
    /// innermost frame around it whose body holds it, or of the block an
    /// iteration builds for a loop's genvar; or of a package or a file's
    /// top level. `None` for what another definition declares, which only
    /// a hierarchical name reaches.
    fn declaration(&self, at: SymbolRef) -> Option<Place> {
        let elaboration = self.elaboration;
        let owner = elaboration.owner(elaboration.cx(self.body), at)?;
        let frames = self.built.frames();
        let chain = || std::iter::successors(Some(self.frame), |&frame| frames[frame].parent);
        if let Some(frame) = chain().find(|&frame| frames[frame].body == owner) {
            return Some(Place::Frame { frame, symbol: at });
        }
        if let Some(frame) =
            chain().find(|&frame| elaboration.parent(frames[frame].body) == Some(owner))
        {
            return Some(Place::Frame { frame, symbol: at });
        }
        Some(Place::Shared {
            body: owner,
            symbol: at,
        })
    }
}

impl Index<ExprId> for Builder<'_> {
    type Output = Expr;

    fn index(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
}

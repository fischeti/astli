//! The typed body of a frame: what a body or a generate block of a
//! [`Built`] holds once elaborated and sized, for every reader that would
//! otherwise type it again.
//!
//! Its members stand in source order, each generate construct replaced by
//! the blocks it builds. Each expression carries its own type and the type
//! it is evaluated at where it stands, and where a value computed at one
//! type is used at another, a [`Convert`](ExprKind::Convert) stands between
//! them. [`TypedBody::value`] folds a constant there, when asked. Each name
//! is resolved to a [`Place`], the frame and the symbol, so the variable of
//! each iteration of a generate loop is one place of its own. Statements
//! stay statements, in their order and with their timing controls.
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
use crate::elab::{BodyId, ChildKind, Context, Cx, Elaboration, Operator, Root, Step, Walked};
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
    /// level is a frame there only where it declares a subroutine.
    Shared { body: BodyId, symbol: SymbolRef },
}

impl Place {
    /// What is declared there.
    pub fn symbol(self) -> SymbolRef {
        let (Place::Frame { symbol, .. } | Place::Shared { symbol, .. }) = self;
        symbol
    }
}

/// One thing standing in a frame, or in a class it declares.
#[derive(Debug, Clone)]
pub enum Member {
    /// A net or a variable, or a port declared with an initialiser, which is
    /// one.
    Data(Data),
    Parameter(Parameter),
    /// Any other declaration: a port with none, a typedef, a genvar and an enum's
    /// member with their types, the genvar with its value too at the block
    /// an iteration builds; and what has neither, a modport, a clocking
    /// block, a covergroup, a property, whose contents are not typed. An
    /// enum's member has the value [`Elaboration::value`] gives.
    Declare {
        symbol: SymbolId,
        ty: Option<Ty>,
        value: Option<Value>,
    },
    /// An instance of a module, an interface or a program, and the body it
    /// builds.
    Instance(Instance),
    /// A gate, a switch, or an instance of a definition no file declares:
    /// its overrides and its connections in the order written, each by
    /// itself.
    Leaf {
        symbol: SymbolId,
        overrides: Vec<ExprId>,
        connections: Vec<ExprId>,
    },
    /// An instance a `bind` adds at the end of a definition's body, typed
    /// as a body of its own: its overrides and connections are written in
    /// the `bind`'s file, so the HIR ids of its expressions are that
    /// file's, [`TypedBody::file`], while what they name is looked up in the
    /// definition it binds into and evaluated in this frame's body. Its one
    /// member is the [`Instance`], or a [`Leaf`](Member::Leaf) where no file
    /// declares its definition. [`Elaboration::walk_in`] gives the walk it
    /// is read with.
    Added(TypedBody),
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
    /// A class's constraint block, a block of statements as those of a
    /// `randomize` with constraints are; `None` for one declared without.
    Constraint {
        symbol: SymbolId,
        body: Option<StmtId>,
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
    /// `default clocking cb;`: the name of the clocking block.
    DefaultClocking(ExprId),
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

/// A parameter, whose value [`Elaboration::value`] gives.
#[derive(Debug, Clone)]
pub struct Parameter {
    pub symbol: SymbolId,
    /// Its type, or the type a type parameter names.
    pub ty: Ty,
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
    /// The keyword's span.
    pub span: Span,
    /// The whole process's span, as [`hir::Process::extent`] is.
    pub extent: Span,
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
    /// A constraint by its keyword, as the HIR has it.
    Constraint {
        keyword: SyntaxKind,
        exprs: Vec<ExprId>,
    },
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
    /// What is written: `clock` and `disable` are `None` where the assertion
    /// has none, and then the `default clocking` and the `default disable
    /// iff` of the scope apply, or for a clock the event of the `always`
    /// it stands in. Its label is the `Label` symbol of the scope whose
    /// statement is this one's HIR.
    ConcurrentAssertion {
        keyword: SyntaxKind,
        clock: Option<Timing>,
        disable: Option<ExprId>,
        property: Property,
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

/// A property of a concurrent assertion, or a part of one, standing beside
/// what the frame evaluates. It has no value, but its boolean expressions
/// have, and stand as typed expressions.
#[derive(Debug, Clone)]
pub struct Property {
    /// The HIR expression it is, and so its place.
    pub hir: hir::ExprId,
    pub kind: PropertyKind,
}

/// What a property is, its parts typed where they stand. A form that is not
/// read is [`Unsupported`](PropertyKind::Unsupported), at its place.
#[derive(Debug, Clone)]
pub enum PropertyKind {
    /// A boolean expression, by itself: the sampled value functions in it
    /// are [`TypedBody::sampled`].
    Expr(ExprId),
    /// `a |-> b` where `overlapped`, `a |=> b` where not: `b` starts in the
    /// cycle each match of `a` ends in, or the one after.
    Implication {
        overlapped: bool,
        antecedent: Box<Property>,
        consequent: Box<Property>,
    },
    /// `a ##[1:3] b`, or `##1 b` with no `lhs`.
    Delay {
        lhs: Option<Box<Property>>,
        cycles: Cycles,
        rhs: Box<Property>,
    },
    And(Box<Property>, Box<Property>),
    Or(Box<Property>, Box<Property>),
    Not(Box<Property>),
    /// `@(posedge clk) p` within a property.
    Clocked {
        clock: Timing,
        property: Box<Property>,
    },
    /// A property, a sequence or a repetition that is not read: a property
    /// that another makes, `until`, `nexttime`, `if`, a match item, and a
    /// bound that is no constant. Nothing within it is typed.
    Unsupported,
}

/// How many cycles a `##` waits: `##2` is `2..=2`, `##[1:3]` is `1..=3`,
/// `##[*]` is `0..` and `##[+]`, and `##[1:$]`, are `1..`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cycles {
    pub low: u64,
    /// `None` where there is no last.
    pub high: Option<u64>,
}

/// A sampled value function, read from a call by [`TypedBody::sampled`]. Its
/// clock is the assertion's, or the one of a [`PropertyKind::Clocked`]
/// around it or, where no parentheses end its scope, to its left (16.13.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sampled {
    pub function: SampledFunction,
    /// What is sampled: the first argument, typed by itself.
    pub operand: ExprId,
    /// How many cycles back `$past` looks, a constant of at least 1; 1 for
    /// the others, which compare with the previous cycle.
    pub cycles: u64,
    /// `$past`'s gating expression: its value is sampled in the cycles
    /// where this holds.
    pub gate: Option<ExprId>,
}

/// Why a call of a sampled value function is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampledUnread {
    /// It has a clocking event, or an argument left empty where one stands,
    /// which the HIR keeps no value for.
    ClockingEvent,
    /// Its number of cycles is no constant of at least 1.
    Cycles,
    /// It has no operand, more arguments than the function takes, or one
    /// that is not written by its place.
    Arguments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampledFunction {
    Past,
    Stable,
    Changed,
    Rose,
    Fell,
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
    pub stands: Stands,
    pub kind: ExprKind,
}

/// What keeps the frame from evaluating an expression where it stands, if
/// anything does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stands {
    /// In a class, which is typed but not elaborated.
    pub in_class: bool,
    /// In a branch a constant condition rules out, as one parameter's value
    /// or another's decides.
    pub unevaluated: bool,
    /// Beside what the frame evaluates as it runs, where the checks of
    /// operands do not look: an override, a default an instance or a call
    /// replaces, a net's delay, an assertion's clock, `disable iff` and
    /// property, an `alias`, an elaboration task.
    pub beside: bool,
}

impl Stands {
    /// Whether the frame evaluates what stands so.
    pub fn evaluated(self) -> bool {
        self == Stands::default()
    }
}

/// What an expression is, its operands typed where they stand.
#[derive(Debug, Clone)]
pub enum ExprKind {
    /// A number, a string or a time.
    Literal,
    /// A name, a package's member or a hierarchical name, and what it
    /// resolves to, at [`TypedBody::place`]; `None` where sema sees no
    /// declaration.
    Name(Option<SymbolRef>),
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
        /// The subroutine it calls, where sema resolves one: for `new`, the
        /// constructor of the class it has.
        subroutine: Option<SymbolRef>,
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
    /// `x dist {…}`, its items as the set of an `inside`, and the weight of
    /// each.
    Dist {
        expr: ExprId,
        set: Vec<ExprId>,
        weights: Vec<Option<Weight>>,
    },
    /// `std::randomize(x) with {…}`: the call, and a block of what has to hold
    /// then, which stands by itself.
    Constrained {
        call: ExprId,
        constraints: StmtId,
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

/// The weight of an item of a `dist`, as the HIR has it.
#[derive(Debug, Clone, Copy)]
pub struct Weight {
    pub shared: bool,
    pub value: ExprId,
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
    /// Whether that formal is an input: declared one, or with no direction
    /// where the one before it is, or none is.
    pub input: bool,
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
    /// [`Built::frames`], typed by `walked`, a walk of the frame's body.
    pub fn new(walked: &Walked, built: &Built, frame: usize) -> TypedBody {
        let at = &built.frames()[frame];
        let mut builder = Builder::new(walked, built, frame, at.file);
        let mut members = builder.frame_members(at.scope);
        members.extend(builder.added());
        builder.finish(members)
    }

    /// `f` of each frame's typed body and the walk that typed it, which
    /// [`value`](Self::value) takes, in the order of [`Built::frames`]:
    /// built in parallel, a frame per task, each dropped once `f` is done
    /// with it unless `f` keeps it. A thread holds one at a time, so what
    /// it holds is bounded by the largest frame. The packages' are those of
    /// [`Built::packages`], a `Built` of their own, as what the tops build
    /// holds none.
    pub fn each<R: Send>(
        elaboration: &Elaboration,
        built: &Built,
        f: impl Fn(TypedBody, &Walked) -> R + Sync,
    ) -> Vec<R> {
        (0..built.frames().len())
            .into_par_iter()
            .with_max_len(1)
            .map(|frame| {
                let walked = elaboration.walk(built.frames()[frame].body);
                f(TypedBody::new(&walked, built, frame), &walked)
            })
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
    pub fn exprs(&self) -> impl DoubleEndedIterator<Item = (ExprId, &Expr)> {
        (self.exprs.iter().enumerate()).map(|(i, expr)| (ExprId(i as u32), expr))
    }

    /// Every statement, each after what it holds.
    pub fn stmts(&self) -> impl Iterator<Item = (StmtId, &Stmt)> {
        (self.stmts.iter().enumerate()).map(|(i, stmt)| (StmtId(i as u32), stmt))
    }

    /// Each event a statement or an assignment waits for.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        let stmts = self.stmts.iter().filter_map(|stmt| match &stmt.kind {
            StmtKind::Timed { timing, .. } => Some(timing),
            _ => None,
        });
        let assigned = self.exprs.iter().filter_map(|expr| match &expr.kind {
            ExprKind::Assign { timing, .. } => timing.as_ref(),
            _ => None,
        });
        stmts.chain(assigned).flat_map(|timing| match timing {
            Timing::Events(events) | Timing::Repeat(_, events) => events.as_slice(),
            Timing::Delay(..) | Timing::Star => &[],
        })
    }

    /// The value of `expr` at its type where it stands, where it is a
    /// constant: unknown, with its reason, where sema cannot evaluate one.
    /// Folded when asked, by `walked`, a walk of the frame's body.
    pub fn value(&self, walked: &Walked, expr: ExprId) -> Option<Value> {
        (self.is_constant(walked, expr)).then(|| self.folded(walked, expr))
    }

    fn folded(&self, walked: &Walked, expr: ExprId) -> Value {
        let at = &self[expr];
        let given = match &at.kind {
            ExprKind::Convert { how, .. } => *how != How::Operand,
            // Given to an unpacked array, a concatenation's parts are its
            // elements, and a bounded queue keeps those that fit.
            _ => matches!(at.ty, Ty::Array(_) | Ty::Dynamic(_)),
        };
        walked.eval_in(&Context {
            expr: at.hir,
            own: at.own.clone(),
            ty: at.ty.clone(),
            target: given.then(|| at.ty.clone()),
        })
    }

    /// Whether `expr` is a constant: its operands are, or what may ask only
    /// their types, a system function, a method or a member, as `$bits(x)`
    /// does, has a value whatever they are.
    fn is_constant(&self, walked: &Walked, expr: ExprId) -> bool {
        let mut operands = true;
        let mut all = |operand| operands &= self.is_constant(walked, operand);
        let by_type = match &self[expr].kind {
            ExprKind::Name(symbol) => {
                let Some(symbol) = symbol else {
                    return false;
                };
                return matches!(
                    walked.elaboration().design().symbol(*symbol).kind,
                    SymbolKind::Parameter(hir::Parameter { is_type: false, .. })
                        | SymbolKind::EnumMember { .. }
                        | SymbolKind::Genvar(_)
                );
            }
            // A callee, or what only running gives, as `$time`, and what
            // writes a variable or unpacks into one.
            ExprKind::System(_)
            | ExprKind::Unary {
                op: PLUS_PLUS | MINUS_MINUS | NEW_KW,
                ..
            }
            | ExprKind::Postfix { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Convert {
                how: How::Unpacked, ..
            }
            | ExprKind::Constrained { .. }
            | ExprKind::Other(_) => return false,
            // A call's callee is no operand to fold.
            ExprKind::Call { callee, args, .. } => {
                args.iter().for_each(|arg| all(arg.value));
                matches!(
                    self[*callee].kind,
                    ExprKind::System(_) | ExprKind::Member { .. }
                )
            }
            kind => {
                self.operands(expr, &mut all);
                matches!(kind, ExprKind::Member { .. })
            }
        };
        operands || by_type && self.folded(walked, expr).reason().is_none()
    }

    /// Where what `expr`, a name, resolves to is declared, in the `built` and
    /// by a walk of the frame's body this was made with: `None` where sema
    /// sees no declaration, or no frame built for it. Found when asked, as
    /// half of what a frame holds are names, and few readers ask it of them.
    pub fn place(&self, walked: &Walked, built: &Built, expr: ExprId) -> Option<Place> {
        let ExprKind::Name(Some(symbol)) = self[expr].kind else {
            return None;
        };
        let elaboration = walked.elaboration();
        let hir = &elaboration.design()[self.file];
        if let hir::ExprKind::Member { base, .. } = hir[self[expr].hir].kind
            && let Some(body) = elaboration.hierarchy(Cx::new(self.body, self.file), base)
        {
            let frame = built.frame_of(body)?;
            return Some(Place::Frame { frame, symbol });
        }
        declaration(elaboration, built, self.frame, symbol)
    }

    /// Where in its value each value the pattern `expr` gives goes, a
    /// `default:` once for each slot it fills: the first bit of the slot, as
    /// [`Elaboration::reach`] counts them, and the value. By a walk of the
    /// frame's body; `None` for any other expression, and where sema cannot
    /// tell the slots.
    pub fn slots(&self, walked: &Walked, expr: ExprId) -> Option<Vec<(u64, ExprId)>> {
        let ExprKind::Pattern(items) = &self[expr].kind else {
            return None;
        };
        let filled = walked.pattern(self[expr].hir, &self[expr].ty)?;
        (filled.into_iter())
            .map(|(at, value, ty)| {
                let given = |item: &&ExprId| self[**item].hir == value && self[**item].ty == ty;
                Some((at, *items.iter().find(given)?))
            })
            .collect()
    }

    /// Whether the call `expr` is a sampled value function, `$past`,
    /// `$stable`, `$changed`, `$rose` or `$fell`: `None` if it is not, and
    /// otherwise what it samples, or why that is not read. `$past(x, , en)`
    /// looks back one cycle, as the standard has it (16.9.3).
    pub fn sampled(&self, walked: &Walked, expr: ExprId) -> Option<Result<Sampled, SampledUnread>> {
        let ExprKind::Call { callee, args, .. } = &self[expr].kind else {
            return None;
        };
        let ExprKind::System(name) = &self[*callee].kind else {
            return None;
        };
        let (function, clock) = match &**name {
            "$past" => (SampledFunction::Past, 3),
            "$stable" => (SampledFunction::Stable, 1),
            "$changed" => (SampledFunction::Changed, 1),
            "$rose" => (SampledFunction::Rose, 1),
            "$fell" => (SampledFunction::Fell, 1),
            _ => return None,
        };
        Some(self.sampled_of(walked, expr, args, function, clock))
    }

    /// What the call `expr`, of `function`, samples, its arguments `args`
    /// typed and its clocking event the one at `clock`.
    fn sampled_of(
        &self,
        walked: &Walked,
        expr: ExprId,
        args: &[Argument],
        function: SampledFunction,
        clock: usize,
    ) -> Result<Sampled, SampledUnread> {
        let design = walked.elaboration().design();
        let hir::ExprKind::Call { args: written, .. } = &design[self.file()][self[expr].hir].kind
        else {
            return Err(SampledUnread::Arguments);
        };
        // A value, or nothing where an argument is empty or an event, which
        // the HIR keeps no value for.
        let mut places = Vec::new();
        for arg in written {
            match arg {
                hir::Arg::Positional(value) => places.push(*value),
                _ => return Err(SampledUnread::Arguments),
            }
        }
        if places.len() > clock + 1 || places.first().is_none_or(|it| it.is_none()) {
            return Err(SampledUnread::Arguments);
        }
        if places.len() > clock {
            return Err(match places[clock] {
                None => SampledUnread::ClockingEvent,
                Some(_) => SampledUnread::Arguments,
            });
        }
        let typed = |at: usize| {
            let written = places.get(at).copied().flatten()?;
            args.iter()
                .map(|it| it.value)
                .find(|&it| self[it].hir == written)
        };
        let given = |at: usize| places.get(at).copied().flatten().is_some();
        let operand = typed(0).ok_or(SampledUnread::Arguments)?;
        let cycles = match given(1) {
            false => 1,
            true => {
                let count = typed(1).and_then(|it| self.value(walked, it));
                let count = match count {
                    Some(Value::Bits(bits)) => bits.to_i64().and_then(|it| u64::try_from(it).ok()),
                    _ => None,
                };
                count.filter(|&it| it >= 1).ok_or(SampledUnread::Cycles)?
            }
        };
        let gate = match given(2) {
            false => None,
            true => Some(typed(2).ok_or(SampledUnread::Arguments)?),
        };
        Ok(Sampled {
            function,
            operand,
            cycles,
            gate,
        })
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
            ExprKind::Call { callee, args, .. } => {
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
            ExprKind::Dist { expr, set, weights } => {
                f(*expr);
                set.iter().copied().for_each(&mut f);
                weights.iter().flatten().for_each(|it| f(it.value));
            }
            ExprKind::Constrained { call, .. } => f(*call),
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
        // So does `new[n]`, an array of the type it is given to.
        _ if matches!(ty, Ty::Dynamic(_)) && hir.new_array(expr).is_some() => true,
        _ if matches!(ty, Ty::Class(_)) && hir.constructs(expr).is_some() => true,
        // Given to an unpacked array, each part fills an element.
        hir::ExprKind::Concat(_) => matches!(ty, Ty::Array(_) | Ty::Dynamic(_)),
        _ => false,
    }
}

impl<'a> Builder<'a> {
    /// A builder of the frame `frame` of `built`, for expressions written
    /// in `file`, which `walked` is a walk for.
    fn new(walked: &'a Walked<'a>, built: &'a Built, frame: usize, file: FileId) -> Builder<'a> {
        let elaboration = walked.elaboration();
        Builder {
            elaboration,
            built,
            frame,
            body: built.frames()[frame].body,
            file,
            hir: &elaboration.design()[file],
            walked,
            function: None,
            stmts: Vec::new(),
            exprs: Vec::with_capacity(64),
            around: Vec::new(),
            done: Vec::new(),
        }
    }

    fn finish(self, members: Vec<Member>) -> TypedBody {
        TypedBody {
            frame: self.frame,
            body: self.body,
            file: self.file,
            members,
            stmts: self.stmts,
            exprs: self.exprs,
        }
    }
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
    /// Empty between roots, kept for their room: [`Self::root`]'s.
    around: Vec<(Context, usize, usize)>,
    done: Vec<(hir::ExprId, ExprId)>,
}

impl Builder<'_> {
    /// Where the expressions it types are evaluated: in the frame's body,
    /// written in its file.
    fn cx(&self) -> Cx<'static> {
        Cx::new(self.body, self.file)
    }

    fn symbol_type(&self, symbol: SymbolId) -> Ty {
        let at = SymbolRef {
            file: self.file,
            symbol,
        };
        self.elaboration.symbol_type(self.body, at)
    }

    /// What `build` types, each expression of it marked by `mark`.
    fn marked<T>(&mut self, mark: fn(&mut Stands), build: impl FnOnce(&mut Self) -> T) -> T {
        let from = self.exprs.len();
        let built = build(self);
        (self.exprs[from..].iter_mut()).for_each(|expr| mark(&mut expr.stands));
        built
    }

    /// What `build` types beside what the frame evaluates.
    fn beside<T>(&mut self, build: impl FnOnce(&mut Self) -> T) -> T {
        self.marked(|stands| stands.beside = true, build)
    }

    /// Marks the operands typed after `before`, up to `last`, as a branch
    /// that is not evaluated.
    fn rule_out(&mut self, before: ExprId, last: ExprId) {
        for expr in &mut self.exprs[before.index() + 1..=last.index()] {
            expr.stands.unevaluated = true;
        }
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
                    let hir = self.hir;
                    (arms.iter().flat_map(|arm| hir.blocks(arm.body))).collect()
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
                SymbolKind::Net(data) => Some(Member::Data(self.data(
                    symbol,
                    data.init,
                    data.delay.as_ref(),
                ))),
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
                    extent: process.extent,
                }));
            }
            hir::Member::Alias(nets) => {
                let nets = self.beside(|builder| own(builder, nets));
                members.push(Member::Alias(nets))
            }
            hir::Member::DefaultDisable(expr) => {
                let expr = self.beside(|builder| builder.root(*expr, Root::Own));
                members.push(Member::DefaultDisable(expr))
            }
            hir::Member::DefaultClocking(expr) => {
                let expr = self.beside(|builder| builder.root(*expr, Root::Own));
                members.push(Member::DefaultClocking(expr))
            }
            hir::Member::ElaborationTask(expr) => {
                let expr = self.beside(|builder| builder.root(*expr, Root::Own));
                members.push(Member::ElaborationTask(expr))
            }
            hir::Member::Opaque(opaque) => members.push(Member::Opaque(*opaque)),
            // What elaboration has applied already, or names alone.
            hir::Member::Import(_) | hir::Member::Bind(_) | hir::Member::Defparam(_) => {}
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
                Member::Data(self.data(symbol, data.init, data.delay.as_ref()))
            }
            // An input's is what an instance that leaves it out gives it.
            SymbolKind::Port(port)
                if port.default.is_some() && port.direction != Some(INPUT_KW) =>
            {
                Member::Data(self.data(symbol, port.default, None))
            }
            SymbolKind::Parameter(parameter) => {
                let ty = self.symbol_type(symbol);
                let default = (parameter.value)
                    .filter(|_| !parameter.is_type)
                    .map(
                        |value| match self.built.frames()[self.frame].defaults(symbol) {
                            true => self.root(value, Root::Given(&ty)),
                            false => self.beside(|builder| builder.root(value, Root::Given(&ty))),
                        },
                    );
                Member::Parameter(Parameter {
                    symbol,
                    ty,
                    default,
                })
            }
            SymbolKind::Port(_)
            | SymbolKind::Typedef(_)
            | SymbolKind::Genvar(_)
            | SymbolKind::EnumMember { .. } => Member::Declare {
                symbol,
                ty: Some(self.symbol_type(symbol)),
                value: None,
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
                members: self.marked(
                    |stands| stands.in_class = true,
                    |builder| builder.members(class.scope),
                ),
            },
            SymbolKind::Constraint(body) => Member::Constraint {
                symbol,
                body: body.map(|body| self.beside(|builder| builder.stmt(body))),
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

    fn data(
        &mut self,
        symbol: SymbolId,
        init: Option<hir::ExprId>,
        delay: Option<&hir::Timing>,
    ) -> Data {
        let ty = self.symbol_type(symbol);
        let init = init.map(|init| self.root(init, Root::Given(&ty)));
        let delay = delay.map(|delay| self.beside(|builder| builder.timing(delay)));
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
            let default =
                (port.default).map(|default| self.beside(|builder| builder.root(default, stands)));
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
                locals.push(self.data(*symbol, data.init, data.delay.as_ref()));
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
            let own = |builder: &mut Self, args: &[hir::Arg]| {
                (args.iter())
                    .filter_map(|arg| match arg {
                        hir::Arg::Positional(value) | hir::Arg::Named { value, .. } => *value,
                        hir::Arg::Implicit { value, .. } => Some(*value),
                        hir::Arg::Wildcard(_) => None,
                    })
                    .map(|value| builder.root(value, Root::Own))
                    .collect()
            };
            let overrides = self.beside(|builder| own(builder, &instance.parameters));
            let connections = own(self, &instance.connections);
            return Member::Leaf {
                symbol,
                overrides,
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
                let value = self.beside(|builder| builder.root(value, Root::Given(&ty)));
                overrides.push((parameter, value));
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
                                    Resolution::Declared(at) => {
                                        declaration(elaboration, self.built, self.frame, *at)
                                    }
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

    /// The instances a `bind` adds to the frame's body, at its end, each
    /// typed in the file of its `bind`.
    fn added(&self) -> Vec<Member> {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let mut added = Vec::new();
        for child in elaboration.children(self.body).iter() {
            let (ChildKind::Instance { symbol, .. } | ChildKind::Missing { symbol }) = child.kind
            else {
                continue;
            };
            if !design.is_bound(symbol) {
                continue;
            }
            let hir::SymbolKind::Instance(instance) = &design.symbol(symbol).kind else {
                continue;
            };
            let walked = elaboration.walk_in(self.body, symbol.file);
            let mut builder = Builder::new(&walked, self.built, self.frame, symbol.file);
            let member = builder.instance(symbol.symbol, instance);
            added.push(Member::Added(builder.finish(vec![member])));
        }
        added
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
            } => {
                let taken = self.walked.taken(*condition);
                let way = |builder: &mut Self, stmt, way: bool| match taken == Some(!way) {
                    true => builder.marked(
                        |stands| stands.unevaluated = true,
                        |builder| branch(builder, stmt),
                    ),
                    false => branch(builder, stmt),
                };
                StmtKind::If {
                    qualifier: *qualifier,
                    locals: self.matched(*matched),
                    condition: own(self, *condition),
                    then_branch: way(self, then_branch, true),
                    else_branch: way(self, else_branch, false),
                }
            }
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
            hir::StmtKind::Constraint { keyword, exprs } => StmtKind::Constraint {
                keyword: *keyword,
                exprs: (exprs.iter()).map(|&it| self.root(it, Root::Own)).collect(),
            },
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
                clock: (spec.clock.as_ref())
                    .map(|clock| self.beside(|builder| builder.timing(clock))),
                disable: spec
                    .disable
                    .map(|it| self.beside(|builder| own(builder, it))),
                property: self.beside(|builder| builder.property(spec.property)),
                pass: branch(self, pass),
                fail: branch(self, fail),
            },
            hir::StmtKind::Opaque(opaque) => StmtKind::Opaque(*opaque),
        };
        self.stmts.push(Stmt { hir: id, kind });
        StmtId(self.stmts.len() as u32 - 1)
    }

    // ---------------------------------------------------------- properties

    /// The property `expr`: the forms that are read, each part typed, and
    /// `Unsupported` for any other.
    fn property(&mut self, expr: hir::ExprId) -> Property {
        let kind = match &self.hir[expr].kind {
            hir::ExprKind::Property(property) => self.property_form(property),
            _ if self.is_boolean(expr) => Some(PropertyKind::Expr(self.root(expr, Root::Own))),
            _ => None,
        };
        Property {
            hir: expr,
            kind: kind.unwrap_or(PropertyKind::Unsupported),
        }
    }

    /// What `property` is, or `None` where it is a form that is not read.
    /// Nothing is typed before that is known, so that nothing stands typed
    /// in what is not read.
    fn property_form(&mut self, property: &hir::Property) -> Option<PropertyKind> {
        let part = |builder: &mut Self, expr| Box::new(builder.property(expr));
        Some(match property {
            hir::Property::Binary { op, lhs, rhs } => {
                let (lhs, rhs) = (*lhs, *rhs);
                match op {
                    // Its antecedent is a sequence.
                    PIPE_MINUS_GT | PIPE_EQ_GT if !self.is_sequence(lhs) => return None,
                    PIPE_MINUS_GT | PIPE_EQ_GT => PropertyKind::Implication {
                        overlapped: *op == PIPE_MINUS_GT,
                        antecedent: part(self, lhs),
                        consequent: part(self, rhs),
                    },
                    AND_KW => PropertyKind::And(part(self, lhs), part(self, rhs)),
                    OR_KW => PropertyKind::Or(part(self, lhs), part(self, rhs)),
                    _ => return None,
                }
            }
            hir::Property::Unary {
                op: NOT_KW,
                bounds: None,
                condition: None,
                operand,
            } => PropertyKind::Not(part(self, *operand)),
            hir::Property::Delay {
                lhs,
                op,
                bounds,
                rhs,
            } => {
                let cycles = self.cycles(*op, *bounds)?;
                // Its operands are sequences.
                if !(lhs.is_none_or(|it| self.is_sequence(it)) && self.is_sequence(*rhs)) {
                    return None;
                }
                PropertyKind::Delay {
                    lhs: lhs.map(|lhs| part(self, lhs)),
                    cycles,
                    rhs: part(self, *rhs),
                }
            }
            hir::Property::Clocked { clock, property } => PropertyKind::Clocked {
                clock: self.timing(clock),
                property: part(self, *property),
            },
            _ => return None,
        })
    }

    /// Whether `expr` is a sequence and not more: what `|->` takes on its
    /// left and `##` on either side, `not` and `|->` being properties.
    fn is_sequence(&self, expr: hir::ExprId) -> bool {
        match &self.hir[expr].kind {
            hir::ExprKind::Property(property) => match property {
                hir::Property::Binary { op, lhs, rhs } => {
                    matches!(op, AND_KW | OR_KW) && self.is_sequence(*lhs) && self.is_sequence(*rhs)
                }
                hir::Property::Delay { lhs, rhs, .. } => {
                    lhs.is_none_or(|it| self.is_sequence(it)) && self.is_sequence(*rhs)
                }
                hir::Property::Clocked { property, .. } => self.is_sequence(*property),
                hir::Property::Repetition { .. } | hir::Property::Match { .. } => true,
                _ => false,
            },
            _ => true,
        }
    }

    /// Whether `expr` is a value: no property, no sequence, no call of a
    /// property or a sequence a design declares, and no `.triggered`,
    /// `.matched` or `.ended` of one.
    fn is_boolean(&self, expr: hir::ExprId) -> bool {
        let callee = match &self.hir[expr].kind {
            hir::ExprKind::Opaque(_) => return false,
            hir::ExprKind::Member { base, name }
                if matches!(&*name.text, "triggered" | "matched" | "ended") =>
            {
                return self.is_boolean(*base);
            }
            hir::ExprKind::Call { callee, .. } => *callee,
            _ => expr,
        };
        let declared = self.resolved(callee);
        let kind = declared.map(|at| &self.elaboration.design().symbol(at).kind);
        !matches!(kind, Some(SymbolKind::Property { .. }))
    }

    /// How many cycles a `##` with `op` and `bounds` waits, if that is
    /// constant.
    fn cycles(&self, op: Option<SyntaxKind>, bounds: Option<hir::Bounds>) -> Option<Cycles> {
        let constant = |expr| match self.walked.eval(expr) {
            Value::Bits(bits) => bits.to_i64().and_then(|it| u64::try_from(it).ok()),
            _ => None,
        };
        let cycles = match (op, bounds) {
            (Some(STAR), None) => Cycles { low: 0, high: None },
            (Some(PLUS), None) => Cycles { low: 1, high: None },
            (None, Some(bounds)) => {
                let low = constant(bounds.low)?;
                let high = match bounds.high {
                    None => Some(low),
                    Some(high) if matches!(self.hir[high].kind, hir::ExprKind::Keyword(DOLLAR)) => {
                        None
                    }
                    Some(high) => Some(constant(high)?),
                };
                Cycles { low, high }
            }
            _ => return None,
        };
        cycles
            .high
            .is_none_or(|high| cycles.low <= high)
            .then_some(cycles)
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
        let mut around = std::mem::take(&mut self.around);
        let mut done = std::mem::take(&mut self.done);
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
        (self.around, self.done) = (around, done);
        root
    }

    /// The expression `context` gives, from its `operands`, each with the
    /// HIR expression it stands for: converted as it stands. Its operands'
    /// nodes are those from `start` on.
    fn node(
        &mut self,
        context: Context,
        operands: &[(hir::ExprId, ExprId)],
        start: usize,
    ) -> ExprId {
        let hir = self.hir;
        let expr = context.expr;
        let kind = self.kind(expr, operands, &context.ty);
        // A hierarchical name's base names a scope, not a value of the
        // name's.
        if let ExprKind::Name(_) = kind {
            self.exprs.truncate(start);
        }
        let transparent = transparent(hir, expr, &context.ty);
        let Context {
            own, ty, target, ..
        } = context;
        let converted = (!transparent && ty != own).then(|| ty.clone());
        let mut id = self.push(Expr {
            hir: expr,
            ty: if transparent { ty } else { own.clone() },
            own,
            stands: Stands::default(),
            kind,
        });
        if let Some(ty) = converted {
            id = self.convert(id, ty, How::Operand);
        }
        if let Some(target) = target
            && target != self[id].ty
        {
            let how = match hir[expr].kind {
                hir::ExprKind::Stream { .. } => How::Stream,
                _ => How::Given,
            };
            id = self.convert(id, target, how);
        }
        id
    }

    fn convert(&mut self, operand: ExprId, to: Ty, how: How) -> ExprId {
        let from = &self[operand];
        let expr = Expr {
            hir: from.hir,
            own: from.own.clone(),
            stands: Stands::default(),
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

    /// What `expr`, evaluated at `ty`, is, from its operands. Where the walk
    /// did not give an operand, as it gives none of what has no value, the
    /// operands it did give stand by themselves.
    fn kind(&mut self, expr: hir::ExprId, operands: &[(hir::ExprId, ExprId)], ty: &Ty) -> ExprKind {
        (self.operator(expr, operands, ty))
            .unwrap_or_else(|| ExprKind::Other(operands.iter().map(|it| it.1).collect()))
    }

    /// Whether the select `expr` is a type with packed dimensions.
    fn dimensions_type(&self, expr: hir::ExprId) -> bool {
        let mut at = expr;
        while let hir::ExprKind::Select { base, .. } = self.hir[at].kind {
            at = base;
        }
        !self.elaboration.is_value(self.cx(), at)
    }

    fn operator(
        &mut self,
        expr: hir::ExprId,
        operands: &[(hir::ExprId, ExprId)],
        ty: &Ty,
    ) -> Option<ExprKind> {
        let hir = self.hir;
        let find = |hir: hir::ExprId| operands.iter().find(|(it, _)| *it == hir).map(|it| it.1);
        let list = |exprs: &[hir::ExprId]| exprs.iter().map(|&it| find(it)).collect::<Option<_>>();
        Some(match &hir[expr].kind {
            hir::ExprKind::Literal { .. } | hir::ExprKind::Time { .. } => ExprKind::Literal,
            hir::ExprKind::Name(_) | hir::ExprKind::Scoped { .. } => {
                ExprKind::Name(self.resolved(expr))
            }
            hir::ExprKind::System(name) => ExprKind::System(name.clone()),
            hir::ExprKind::Unary { op, operand } => ExprKind::Unary {
                op: *op,
                operand: find(*operand)?,
            },
            hir::ExprKind::Postfix { op, operand } => ExprKind::Postfix {
                op: *op,
                operand: find(*operand)?,
            },
            hir::ExprKind::Binary { op, lhs: left, rhs } => {
                let (op, lhs, rhs) = (*op, find(*left)?, find(*rhs)?);
                // The right of `&&`, `&&&`, `||` or `->` is not evaluated
                // where the left decides.
                if matches!(op, AMP_AMP | AMP_AMP_AMP | PIPE_PIPE | MINUS_GT)
                    && self.walked.taken(*left) == Some(op == PIPE_PIPE)
                {
                    self.rule_out(lhs, rhs);
                }
                ExprKind::Binary { op, lhs, rhs }
            }
            hir::ExprKind::Conditional {
                matched,
                condition: chosen,
                then_value,
                else_value,
            } => {
                let condition = find(*chosen)?;
                let (then_value, else_value) = (find(*then_value)?, find(*else_value)?);
                match self.walked.taken(*chosen) {
                    Some(true) => self.rule_out(then_value, else_value),
                    Some(false) => self.rule_out(condition, then_value),
                    None => {}
                }
                ExprKind::Conditional {
                    locals: self.matched(*matched),
                    condition,
                    then_value,
                    else_value,
                }
            }
            // `nib_t [3:0]` is a type, not a part of a value.
            hir::ExprKind::Select { .. } if self.dimensions_type(expr) => return None,
            hir::ExprKind::Select { base, index, range } => {
                let range = match range {
                    Some((op, end)) => Some((*op, find(*end)?)),
                    None => None,
                };
                let (base, index) = (find(*base)?, find(*index)?);
                ExprKind::Select { base, index, range }
            }
            hir::ExprKind::Member { base, name } => {
                match self.elaboration.hierarchy(self.cx(), *base) {
                    // A name through an instance, a generate block or an
                    // interface: what the body it names declares.
                    Some(body) => {
                        let (file, scope) = self.elaboration.scope(body);
                        let design = self.elaboration.design();
                        let at = (self.resolved(expr)).or_else(|| {
                            let symbol = design.declared(file, scope, &name.text)?;
                            Some(SymbolRef { file, symbol })
                        });
                        ExprKind::Name(at)
                    }
                    None => {
                        let base = find(*base)?;
                        let name = name.text.clone();
                        ExprKind::Member { base, name }
                    }
                }
            }
            hir::ExprKind::Call { callee, args } => {
                let typed = find(*callee)?;
                let subroutine = match ty {
                    Ty::Class(class) if hir.constructs(expr).is_some() => {
                        self.elaboration.design().constructor(class.class)
                    }
                    _ => self.subroutine(*callee),
                };
                let formals = subroutine.map_or_else(Vec::new, |it| self.formals_of(it, args));
                let args = (args.iter())
                    .filter_map(|arg| match arg {
                        hir::Arg::Positional(value) | hir::Arg::Named { value, .. } => *value,
                        hir::Arg::Implicit { value, .. } => Some(*value),
                        hir::Arg::Wildcard(_) => None,
                    })
                    .filter_map(|value| {
                        let formal = formals.iter().find(|it| it.0 == value);
                        Some(Argument {
                            formal: formal.map(|it| it.1),
                            input: formal.is_some_and(|it| it.2),
                            value: find(value)?,
                        })
                    })
                    .collect();
                ExprKind::Call {
                    callee: typed,
                    subroutine,
                    args,
                }
            }
            hir::ExprKind::Concat(parts) => ExprKind::Concat(list(parts)?),
            hir::ExprKind::Replication { count, concat } => ExprKind::Replication {
                count: find(*count)?,
                concat: find(*concat)?,
            },
            hir::ExprKind::Pattern { .. } => {
                ExprKind::Pattern(operands.iter().map(|it| it.1).collect())
            }
            hir::ExprKind::Stream { op, slice, concat } => {
                let hir::ExprKind::Concat(parts) = &hir[*concat].kind else {
                    return None;
                };
                ExprKind::Stream {
                    op: *op,
                    slice: slice.and_then(find),
                    parts: list(parts)?,
                }
            }
            hir::ExprKind::Cast { operand, .. } => ExprKind::Cast(find(*operand)?),
            hir::ExprKind::Constrained {
                call,
                only: None,
                constraints,
            } => self.beside(|builder| ExprKind::Constrained {
                call: builder.root(*call, Root::Own),
                constraints: builder.stmt(*constraints),
            }),
            hir::ExprKind::Dist {
                expr: tested,
                set,
                weights,
            } => ExprKind::Dist {
                expr: find(*tested)?,
                set: list(set)?,
                weights: (weights.iter())
                    .map(|it| {
                        let Some(hir::Weight { shared, value }) = *it else {
                            return Some(None);
                        };
                        find(value).map(|value| Some(Weight { shared, value }))
                    })
                    .collect::<Option<_>>()?,
            },
            hir::ExprKind::Inside { expr: tested, set } => ExprKind::Inside {
                expr: find(*tested)?,
                set: list(set)?,
            },
            hir::ExprKind::Range { op, lo, hi } => ExprKind::Range {
                op: *op,
                lo: find(*lo)?,
                hi: find(*hi)?,
            },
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
                }
                let timing = timing.as_ref().map(|timing| self.timing(timing));
                ExprKind::Assign {
                    op: *op,
                    lhs,
                    rhs,
                    timing,
                }
            }
            _ => return None,
        })
    }

    /// The subroutine `callee` names, where sema resolves one.
    fn subroutine(&self, callee: hir::ExprId) -> Option<SymbolRef> {
        let at = self.resolved(callee)?;
        let kind = &self.elaboration.design().symbol(at).kind;
        matches!(kind, SymbolKind::Subroutine { .. }).then_some(at)
    }

    /// The formal of `subroutine` each argument of a call of it is given
    /// to, by the argument's value, and whether it is an input.
    fn formals_of(
        &self,
        subroutine: SymbolRef,
        args: &[hir::Arg],
    ) -> Vec<(hir::ExprId, SymbolRef, bool)> {
        let design = self.elaboration.design();
        let SymbolKind::Subroutine { ports, .. } = &design.symbol(subroutine).kind else {
            return Vec::new();
        };
        let theirs = &design[subroutine.file];
        let names = self.elaboration.names(self.file);
        (bind(theirs, ports, args, names).into_iter())
            .filter_map(|(formal, bound)| {
                let Bound::Expr(value) = bound else {
                    return None;
                };
                let place = ports.iter().position(|&it| it == formal).unwrap_or(0);
                let direction =
                    (ports[..=place].iter().rev()).find_map(|&id| match &theirs[id].kind {
                        SymbolKind::Port(port) => port.direction,
                        _ => None,
                    });
                let formal = SymbolRef {
                    file: subroutine.file,
                    symbol: formal,
                };
                Some((value, formal, direction.is_none_or(|it| it == INPUT_KW)))
            })
            .collect()
    }

    fn resolved(&self, expr: hir::ExprId) -> Option<SymbolRef> {
        match self.elaboration.resolution_in(self.body, self.file, expr) {
            Some(Resolution::Declared(at)) => Some(at),
            _ => None,
        }
    }
}

/// The place of the declaration `at`, seen from `built`'s frame at `from`: of
/// the innermost frame around it whose body holds it, or of the block an
/// iteration builds for a loop's genvar; or of a package or a file's top
/// level. `None` for what another definition declares, which only a
/// hierarchical name reaches.
fn declaration(
    elaboration: &Elaboration,
    built: &Built,
    from: usize,
    at: SymbolRef,
) -> Option<Place> {
    let frames = built.frames();
    let owner = elaboration.owner(elaboration.cx(frames[from].body), at)?;
    let chain = || std::iter::successors(Some(from), |&frame| frames[frame].parent);
    let frame = (chain().find(|&frame| frames[frame].body == owner))
        .or_else(|| chain().find(|&it| elaboration.parent(frames[it].body) == Some(owner)));
    Some(match frame {
        Some(frame) => Place::Frame { frame, symbol: at },
        None => Place::Shared {
            body: owner,
            symbol: at,
        },
    })
}

impl Index<ExprId> for Builder<'_> {
    type Output = Expr;

    fn index(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
}

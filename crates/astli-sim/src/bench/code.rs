//! What the processes of a testbench become: lists of steps, which stop where
//! they wait, and trees for the expressions in them.

use std::rc::Rc;

use astli_ir::ModuleId;
use astli_sema::{FileId, SymbolRef, Ty, Value};
use astli_syntax::SyntaxKind;
use astli_text::Span;
use rustc_hash::FxHashMap;

/// A process, a function or a task, by its place among all.
pub type CodeId = usize;

/// Where a variable is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Var {
    /// Of an instance: one of its module's signals, by its place among them,
    /// or what is declared in a process or a function and is there once, by its
    /// place after them.
    Module(u32),
    /// Of a package.
    Global(u32),
    /// A signal of an instance further down, by its place among
    /// [`Program::far`](super::translate::Program::far).
    Far(u32),
    /// In the frame that many around the innermost.
    Local { up: u32, at: u32 },
    /// What the argument there, a `ref`, stands for.
    Ref { up: u32, at: u32 },
}

/// A variable, or a part of one.
#[derive(Debug, Clone)]
pub struct Place {
    pub var: Var,
    pub walk: Vec<Walk>,
    pub ty: Ty,
}

/// From a value to a part of it. An index `i` is that many bits or elements
/// from `base` on: `base + slope * i`.
#[derive(Debug, Clone)]
pub enum Walk {
    Bits {
        index: Expr,
        base: i64,
        slope: i64,
        width: u32,
    },
    Element {
        index: Expr,
        base: i64,
        slope: i64,
        /// Whether a write just past the end makes it longer.
        grows: bool,
    },
    /// So many elements of an array.
    Slice {
        index: Expr,
        base: i64,
        slope: i64,
        count: usize,
    },
    /// The elements of a queue between two.
    Between(Expr, Expr),
    Member(usize),
    /// Of a string.
    Character(Expr),
    /// From a handle to what it refers to: a variable of the object, or a
    /// signal of the interface, by its place among them.
    Field(u32),
    /// An element of an associative array by its key, and what one starts as.
    Key(Expr, Value),
}

/// What is called.
#[derive(Debug, Clone)]
pub enum Callee {
    Code(CodeId),
    /// A method, and the object that it is called on.
    Method(CodeId, Box<Expr>),
    /// As that, by its place among [`Program::methods`](
    /// super::translate::Program::methods): which one it is the object's class
    /// says.
    Virtual(u32, Box<Expr>),
}

/// What is written to.
#[derive(Debug, Clone)]
pub enum Target {
    Place(Place),
    /// `{a, b}`, with the width of each.
    Concat(Vec<(Target, u32)>),
}

#[derive(Debug, Clone)]
pub enum Expr {
    Const(Value),
    /// One of known values of at most 64 bits, if none of them is an `x`.
    Word(Box<Expr>),
    Read(Box<Place>),
    /// A part of what is no variable.
    Part(Box<Expr>, Box<(Walk, Ty)>),
    /// The last index of a queue, as `$` is in its select.
    Last(Box<Place>),
    Unary(SyntaxKind, Box<Expr>),
    /// `x++`, `--x`: by its operator, and whether it gives the new value.
    Count(SyntaxKind, bool, Box<Place>),
    /// An arithmetic, bitwise or comparing operator.
    Binary(SyntaxKind, Box<[Expr; 2]>),
    Logical(SyntaxKind, Box<[Expr; 2]>),
    Conditional(Box<[Expr; 3]>),
    Concat(Vec<Expr>),
    Text(Vec<Expr>),
    /// The elements of an array: of each, whether it holds some of them.
    Elements(Vec<(Expr, bool)>),
    Repeat(usize, Box<Expr>),
    /// What gives the bits of a value of this type from each of these on.
    Pattern(Ty, Vec<(u64, Expr)>),
    /// A struct's members.
    Members(Vec<Expr>),
    /// As an operand of this type.
    Operand(Box<Expr>, Ty),
    /// As what is given to a variable of this type.
    Given(Box<Expr>, Ty),
    /// A stream, given to a wider variable.
    Streamed(Box<Expr>, Ty),
    /// The parts side by side, and how many bits of them stay together as they
    /// are reversed.
    Stream(Vec<Expr>, Option<u32>),
    Inside(Box<Expr>, Vec<Among>, Ty),
    /// Whether the two match as the labels of a `case` by this keyword.
    Matches(SyntaxKind, Box<[Expr; 2]>),
    /// `a = b`, or `a += b` by its operator and the type it computes at.
    Assign(Box<(Target, Ty)>, Option<(SyntaxKind, Ty)>, Box<Expr>),
    /// A system function that only its arguments decide.
    Computed(Box<str>, Vec<Expr>),
    /// `std::randomize`, or that of an object, which is there: 1 if it found
    /// values that meet the constraints.
    Randomize(Box<Randomize>),
    /// A `randomize` of an object with constraints of the caller: where the
    /// object is kept, itself, the constraints, and the call.
    Constrained(Box<(Place, Expr)>, Rc<[Constraint]>, Box<Expr>),
    Asks(Asks, Vec<Expr>),
    /// `$value$plusargs`: its format, and what it gives the value.
    Plusarg(Box<(Expr, Target, Ty)>),
    /// `$readmemh` or `$readmemb`, by the base as a literal writes it: the
    /// file's name, the memory, and the first and the last address.
    Load(char, Box<(Expr, Place)>, Vec<Expr>),
    /// A new dynamic array: its size, what it is filled from, and what an
    /// element starts as.
    New(Box<Expr>, Option<Box<Expr>>, Value),
    /// A queue's method that changes it.
    Resize(Box<str>, Box<Place>, Vec<Expr>),
    Method(Method, Box<Expr>, Vec<Expr>),
    /// An associative array's method that goes to a key, by its name: the
    /// array, and the variable that holds the key.
    Goes(Box<str>, Box<Expr>, Box<Place>),
    /// Takes away an element of an associative array, or all of them.
    Delete(Box<Place>, Option<Box<Expr>>),
    Call(Callee, Vec<Passed>),
    /// A new object of the class there.
    Object(u32),
    /// The interface there of this module, which a handle then refers to.
    Interface(u32),
    /// Whether a handle may be given to one of the class there.
    Fits(Box<Expr>, u32),
    /// The second, after the first.
    Then(Box<[Expr; 2]>),
}

/// What is tested for in an `inside`.
#[derive(Debug, Clone)]
pub enum Among {
    One(Expr),
    /// Either end is none for a `$`.
    Range(Option<Expr>, Option<Expr>),
}

/// An enum's values and their names.
pub type Named = Rc<[(Value, Box<str>)]>;

#[derive(Debug, Clone)]
pub struct Randomize {
    pub drawn: Vec<Drawn>,
    pub constraints: Vec<Constraint>,
    pub object: Option<Place>,
}

/// A variable that `randomize` gives a value.
#[derive(Debug, Clone)]
pub struct Drawn {
    pub place: Place,
    /// The values of its enum, if its type is one.
    pub among: Named,
}

#[derive(Debug, Clone)]
pub struct Constraint {
    /// The conditions it stands under, and what each has to be.
    pub when: Vec<(Expr, bool)>,
    pub holds: Expr,
    /// What it says of the variables, by their places among the drawn.
    pub says: Vec<(usize, Says)>,
}

#[derive(Debug, Clone)]
pub enum Says {
    Compares(SyntaxKind, Than),
    Among(Vec<Choice>),
}

/// An item of an `inside` or a `dist`.
#[derive(Debug, Clone)]
pub struct Choice {
    pub of: Among,
    /// None is a weight of 1.
    pub weight: Option<Expr>,
    /// Whether the values of a range share the weight.
    pub shared: bool,
}

/// What a variable that is drawn is compared with.
#[derive(Debug, Clone)]
pub enum Than {
    Value(Expr),
    /// Another that is drawn.
    Drawn(usize),
}

/// What only a simulation knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    Time,
    ShortTime,
    RealTime,
    Random,
    Urandom,
    UrandomRange,
    Format,
    TestPlusargs,
}

#[derive(Debug, Clone)]
pub enum Method {
    Size,
    /// Whether an associative array has the key.
    Exists,
    /// An enum's: each member's value and name.
    Next(Named, bool),
    Name(Named),
    Sum(SyntaxKind),
    Upper,
    Lower,
    Substr,
    /// A number read from a string, in this base.
    Number(u32),
    Character,
}

/// What a formal is given.
#[derive(Debug, Clone)]
pub enum Passed {
    In(Expr),
    /// What the formal holds in the end goes there, and if the flag is set it
    /// holds what is there at first.
    Out(Target, Ty, bool),
    Ref(Place),
}

/// An expression whose changes are waited for.
#[derive(Debug)]
pub struct Event {
    pub edge: Option<SyntaxKind>,
    pub expr: Expr,
    pub iff: Option<Expr>,
    /// What it is made of.
    pub of: Vec<Place>,
    /// Whether it is a named event, which has no value.
    pub named: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    All,
    Any,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
    Fatal,
}

/// A system task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Writes text, and ends the line if the flag is set.
    Display(bool, u32),
    /// As that, at the end of the time step.
    Strobe(u32),
    Report(Severity),
    Finish,
    Stop,
    TimeFormat,
}

#[derive(Debug)]
pub enum Step {
    Do(Expr),
    /// `a <= b`, after a delay if there is one.
    Later(Target, Expr, Option<Expr>),
    Jump(usize),
    /// Goes there if assertions are off.
    Assert(usize),
    /// Goes on there unless it holds.
    Unless(Expr, usize),
    /// Begins a frame of its own of so many variables.
    Enter(u32),
    Leave(u32),
    /// What a local holds at first.
    Begin(u32, Value),
    Delay(Expr),
    Wait(Rc<[Event]>),
    /// Until one of these changes.
    Changes(Rc<[Place]>),
    Until(Expr, Rc<[Place]>),
    Trigger(Place),
    Call(Callee, Vec<Passed>),
    /// Ends the run: astli can't do what is written here.
    Fail(Box<str>),
    Return,
    /// Runs the code from each of these on beside this, which goes on at the
    /// last.
    Fork(Vec<usize>, Join, usize),
    /// Ends what a `fork` began.
    End,
    WaitFork,
    DisableFork,
    Task(Task, Vec<Argument>),
}

/// What a system task is given.
#[derive(Debug, Clone)]
pub struct Argument {
    pub value: Expr,
    /// Whether it is a literal, which may be a format.
    pub is_text: bool,
}

/// A power of ten of a second each.
#[derive(Debug, Clone, Copy)]
pub struct Scale {
    pub unit: i32,
    pub precision: i32,
}

#[derive(Debug)]
pub struct Code {
    pub steps: Vec<Step>,
    /// Where each step is written.
    pub at: Vec<(FileId, Span)>,
    /// The scope in the module, as `%m` writes it after the instance's path.
    pub within: Box<str>,
    pub scale: Scale,
    /// How many variables its frame has at first: a function's value, then its
    /// formals, then others.
    pub locals: u32,
    /// What of its module it reads, and what it calls.
    pub reads: Vec<Var>,
    /// Whether it reads an object, or a signal through a virtual interface.
    pub reads_objects: bool,
}

/// What the objects of a class are made of.
#[derive(Debug, Default)]
pub struct Class {
    /// What each of its variables starts as, those of the class it extends
    /// first.
    pub fields: Vec<Value>,
    /// The places of its class and of each that it extends.
    pub bases: Vec<u32>,
    /// Its virtual methods, by their places among
    /// [`Program::methods`](super::translate::Program::methods).
    pub methods: FxHashMap<u32, CodeId>,
}

/// An interface of a module that a handle may refer to: of each of its signals
/// where it is among the module's.
#[derive(Debug, PartialEq, Eq)]
pub struct Viewed {
    pub definition: SymbolRef,
    pub module: ModuleId,
    pub signals: Vec<Option<u32>>,
}

impl Expr {
    /// What it reads, if it is no more than that.
    pub fn read(&self) -> Option<&Place> {
        match self {
            Expr::Read(place) => Some(place),
            Expr::Word(of) => of.read(),
            _ => None,
        }
    }
}

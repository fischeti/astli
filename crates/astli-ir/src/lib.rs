//! The word IR: the hardware each module of an elaborated design describes,
//! as a graph.
//!
//! A [`Module`] is one body the tops build, with the generate blocks built
//! in it flattened into it: its ports and signals, the [`Node`]s that drive
//! them, and its instances with what each port is connected to. Instances
//! whose parameters are equal share a body, so they share a module, and the
//! hierarchy is kept.
//!
//! An interface is flattened too. An interface port is a port for each
//! signal its modport lists, named `bus.valid`, and an interface instance
//! is part of the module holding it: its signals are the module's, and so
//! are the processes the interface holds.
//!
//! ```
//! use std::sync::Arc;
//!
//! use astli_ir::{Modules, NodeKind, Op};
//! use astli_parse::parse_expanded;
//! use astli_preproc::Session;
//! use astli_sema::{Built, Design, Elaboration, lower};
//!
//! let mut session = Session::new();
//! let text = "module top (input a, output b);\n  assign b = a;\nendmodule\n";
//! let file = session.add("top.sv", text.into());
//! let expanded = session.expand(file);
//! let hir = lower(&parse_expanded(&session, &expanded.tokens));
//! let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(hir)])));
//! let built = Built::new(&elaboration, &[elaboration.top("top").unwrap()]);
//!
//! let top = Modules::new(&elaboration, &built).each(|module| module).remove(0);
//! let node = &top.nodes[0];
//! let NodeKind::Assign(value) = node.kind else { panic!("an assignment lowers") };
//! assert!(matches!(top[value].op, Op::Read { .. }));
//! assert_eq!(&*top[node.uses.reads[0].signal].name, "a");
//! assert_eq!(&*top[node.uses.writes[0].signal].name, "b");
//! ```
//!
//! # Values and nodes
//!
//! What a module computes are its [`Value`]s, each an [`Op`] over values
//! before it, and all of them words of two-state bits. A [`Node`] drives
//! signals from values: continuously, as a register or as a latch. A
//! process gives a node for each part it writes that differs in how it is
//! driven, so one process may be several. Only a
//! node holds state, and only through a signal does a value reach another
//! node, so a loop of logic is one through signals.
//!
//! [`Op::Undef`] is a value the source does not define, as an index outside
//! its array reads: whatever reads it may take it for any value, which need
//! not be the same twice.
//!
//! # Opaque nodes
//!
//! A process or an assignment that is not lowered is an
//! [`Opaque`](NodeKind::Opaque) node: it says which bits it reads and
//! writes, where it stands and [`Why`], not what it computes. The graph is
//! whole all the same: whatever drives a signal is a node that writes it,
//! or an instance. What a node may do to anything that is no signal of its
//! module, [`Uses::beyond`] says. [`check`] reports each such node, and each
//! such connection, below a top that is synthesized.
//!
//! # Clocks and resets
//!
//! [`Clocks`] follows the clock and the asynchronous reset of each register
//! back through the hierarchy to where they begin, and says which signals
//! carry one unchanged.
//!
//! # As Verilog
//!
//! A [`Printer`] writes a module that holds nothing opaque as plain
//! Verilog, for tools that read no more, and refuses any other.

mod build;
mod check;
mod clocks;
mod constants;
mod crossings;
mod diff;
mod drivers;
mod dump;
mod expr;
mod follow;
mod frames;
mod held;
mod lower;
mod names;
mod process;
mod scopes;
mod state;
mod uses;
mod value;
mod verilog;

use std::ops::{Index, Range};

use astli_sema::{Construct, Design, Driver, FileId, SymbolKind, SymbolRef, Ty};
use astli_syntax::SyntaxKind;
use astli_text::Span;

pub use check::{INITIAL_VALUE_ONLY, NOT_SYNTHESIZABLE, check};
pub use clocks::{Clocks, InstanceId, Made, Nets, Origin, Reach, Register};
pub use crossings::{Crossing, Hazard, Known, RegisterId};
pub use diff::{Change, Compared, Kind, Version, diff};
pub use lower::Modules;
pub use names::{Called, Names};
pub use state::State;
pub use value::{Arm, Binary, Op, Value, ValueId};
pub use verilog::{NOT_PRINTED, Printer, Verilog};

/// A module, by its place among those of a [`Modules`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(u32);

impl ModuleId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A [`Signal`] of a [`Module`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SignalId(u32);

impl SignalId {
    /// The signal at `index` of [`Module::signals`], for a module made by
    /// hand.
    pub fn new(index: usize) -> SignalId {
        SignalId(u32::try_from(index).expect("fewer than 2^32 signals"))
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One body the tops build, its generate blocks and its interface instances
/// flattened into it.
#[derive(Debug, Clone)]
pub struct Module {
    pub id: ModuleId,
    pub definition: SymbolRef,
    /// The body's place in [`Built::frames`](astli_sema::Built::frames).
    pub frame: usize,
    /// Whether it is an `extern` declaration, of which only the ports are
    /// known.
    pub prototype: bool,
    /// Its ports in the order declared, an interface's signals in place of
    /// the interface.
    pub ports: Vec<Port>,
    /// Its signals, the ports' first and in their order.
    pub signals: Vec<Signal>,
    /// What it computes, each value after those it is made of.
    pub values: Vec<Value>,
    pub nodes: Vec<Node>,
    pub instances: Vec<Instance>,
}

impl Module {
    /// Whether `value` is made of constants alone.
    pub fn is_constant(&self, value: ValueId) -> bool {
        follow::behind(self, value, 0..self[value].width).is_empty()
    }

    /// How many bits of each of its values, from the lowest up, the connections
    /// and those nodes are made of that `counts` says yes to, each asked about
    /// by its place. None of a value means that none of these needs it.
    pub fn used(&self, counts: impl Fn(usize) -> bool) -> Vec<u64> {
        let mut used = vec![0; self.values.len()];
        let mut whole = |value: ValueId| used[value.index()] = self[value].width;
        for (_, node) in (self.nodes.iter().enumerate()).filter(|(place, _)| counts(*place)) {
            let mut kind = node.kind;
            kind.values(|value| whole(*value));
        }
        for connection in self.instances.iter().flat_map(|it| &it.connections) {
            if let Link::In(value) = connection.link {
                whole(value);
            }
        }
        // Each stands after those it is made of.
        for place in (0..used.len()).rev() {
            let bits = used[place];
            if bits == 0 {
                continue;
            }
            let mut needs = |value: ValueId, bits: u64| {
                let used = &mut used[value.index()];
                *used = bits.max(*used);
            };
            match &self.values[place].op {
                &Op::Extract { of, low } => needs(of, low + bits),
                &Op::Not(of) => needs(of, bits),
                &Op::Binary { op, lhs, rhs } if op.is_bottom_up() => {
                    needs(lhs, bits);
                    needs(rhs, bits);
                }
                Op::Mux { arms, other, .. } => {
                    for arm in arms {
                        needs(arm.select, 1);
                        needs(arm.then, bits);
                    }
                    needs(*other, bits);
                }
                op => (op.clone()).operands(|value| needs(*value, self[*value].width)),
            }
        }
        used
    }
}

impl Index<SignalId> for Module {
    type Output = Signal;

    fn index(&self, id: SignalId) -> &Signal {
        &self.signals[id.index()]
    }
}

impl Index<ValueId> for Module {
    type Output = Value;

    fn index(&self, id: ValueId) -> &Value {
        &self.values[id.index()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    pub signal: SignalId,
    pub direction: Direction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
    /// Either way: an `inout`, or a signal of an interface port without a
    /// modport.
    Inout,
    /// A variable shared with whatever is connected.
    Ref,
}

/// A net or a variable.
#[derive(Debug, Clone)]
pub struct Signal {
    /// Its name in the module, through the generate blocks and interfaces
    /// it is declared in: `gen_lane[0].valid`, `bus.valid`.
    pub name: Box<str>,
    /// Whether it is a net, which may have many drivers but for a `uwire`,
    /// or a variable.
    pub net: bool,
    pub ty: Ty,
    pub declared: SymbolRef,
}

impl Signal {
    /// How many bits it holds; `None` for what has no fixed size, as a
    /// queue, or a type sema does not know.
    pub fn width(&self) -> Option<u64> {
        self.ty.bits()
    }

    /// Whether it may have many drivers, as a net may but for a `uwire`.
    fn resolves(&self, design: &Design) -> bool {
        self.net && self.net_type(design) != Some(SyntaxKind::UWIRE_KW)
    }

    /// The keyword of the net type it is declared with, if it is with one.
    fn net_type(&self, design: &Design) -> Option<SyntaxKind> {
        match &design.symbol(self.declared).kind {
            SymbolKind::Net(net) => net.keyword,
            SymbolKind::Port(port) => port.keyword,
            _ => None,
        }
    }
}

/// Where something is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The frame it stands in, by its place in
    /// [`Built::frames`](astli_sema::Built::frames).
    pub frame: usize,
    /// The file it was lowered from, whose origins resolve `span`.
    pub file: FileId,
    pub span: Span,
}

/// Something that drives signals, or runs beside them.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub what: What,
    /// That in its file, as [`accesses`](astli_sema::accesses) names what
    /// makes each: a process gives all of its nodes one.
    pub driver: Driver,
    pub source: Source,
    /// What it reads, through its values, and writes. A node that is
    /// neither opaque nor of simulation alone writes one part, all of it.
    pub uses: Uses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Drives its part with a value.
    Assign(ValueId),
    /// Gives its part `data` at an edge of `clock` while `enable`, if it
    /// has one, holds.
    Reg {
        clock: ValueId,
        edge: Edge,
        enable: Option<ValueId>,
        data: ValueId,
        /// Its asynchronous reset. A synchronous one is part of `data`:
        /// which signals are resets is not the graph's to say.
        reset: Option<Reset>,
    },
    /// Gives its part `data` while `enable` holds.
    Latch { enable: ValueId, data: ValueId },
    /// What is not lowered: it may compute anything from what it reads.
    Opaque(Stopped),
    /// What synthesis ignores: an `initial` or `final` procedure, an
    /// assertion, the initial value of bits that something writes, a
    /// `$display` in a process whose other statements are lowered, an
    /// assignment that gives a net the constant another one gives it.
    Simulation,
}

impl NodeKind {
    /// Gives `f` each value it drives its part from.
    pub(crate) fn values(&mut self, mut f: impl FnMut(&mut ValueId)) {
        match self {
            NodeKind::Assign(value) => f(value),
            NodeKind::Reg {
                clock,
                enable,
                data,
                reset,
                ..
            } => {
                f(clock);
                enable.iter_mut().for_each(&mut f);
                f(data);
                if let Some(reset) = reset {
                    f(&mut reset.signal);
                    f(&mut reset.value);
                }
            }
            NodeKind::Latch { enable, data } => {
                f(enable);
                f(data);
            }
            NodeKind::Opaque(_) | NodeKind::Simulation => {}
        }
    }
}

/// Which change of a one-bit value: to 1, or to 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Pos,
    Neg,
}

/// Gives a register `value` from the edge of `signal` on, for as long as it
/// stays at the level the edge leads to. One that is no constant is taken at
/// that edge, and at each of the clock's until `signal` changes back;
/// [`Modules::settle_resets`] finds those the design makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reset {
    pub signal: ValueId,
    pub edge: Edge,
    pub value: ValueId,
}

/// What keeps a node or a connection from being lowered, and where that
/// stands: the node itself, or something within it or in what it calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped {
    pub why: Why,
    pub source: Source,
}

/// Why something is opaque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It is no hardware, and no synthesis tool builds it: what it is, as a
    /// message names it, `a queue`.
    NotHardware(&'static str),
    /// astli does not lower it, though a synthesis tool may: what it is, as
    /// a message names it, `a gate`.
    Unlowered(&'static str),
    /// Sema does not know what it means, for a cause that `check` reports.
    Unknown,
    /// Sema cannot decide which arms of a generate construct are built.
    Undecided,
    /// It is, or stands in, a construct sema does not read.
    Unread(Construct),
}

/// What a node comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// A process, by its keyword.
    Process(SyntaxKind),
    /// A continuous assignment, a net's initialiser among them.
    Assign,
    /// A variable's initialiser.
    Initial,
    /// A gate or a switch, or a primitive that a design declares: its table,
    /// or an instance of it without a name.
    Gate,
    /// What connects a port of an interface instance, which is flattened
    /// into the module.
    Connection,
    /// `alias`.
    Alias,
    /// An undecided generate construct.
    Generate,
    /// A region sema did not read.
    Region,
}

/// What something reads and writes, each signal's parts together, in the
/// order of the signals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uses {
    pub reads: Vec<Part>,
    pub writes: Vec<Part>,
    /// Whether it may read or write what is no signal of the module: a
    /// package's variable, a hierarchical name into another module, or
    /// whatever a region sema did not read holds.
    pub beyond: bool,
    /// Whether it may write some of that.
    pub writes_beyond: bool,
}

/// Bits of a signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub signal: SignalId,
    pub bits: Bits,
    /// Whether it is known to be used so, rather than assumed to be for
    /// want of knowing.
    pub certain: bool,
}

impl Part {
    /// Whether the two may share a bit.
    fn overlaps(&self, other: &Part) -> bool {
        self.signal == other.signal
            && match (&self.bits, &other.bits) {
                (Bits::Range(a), Bits::Range(b)) => a.start < b.end && b.start < a.end,
                _ => true,
            }
    }
}

/// Which bits of a signal: counted from 0, a packed value's least
/// significant, as [`reach`](astli_sema::Elaboration::reach) counts them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Bits {
    All,
    Range(Range<u64>),
    /// Some of them, which an index that is no constant picks.
    Some,
}

impl Bits {
    /// The bits these may be; one past any signal's end where they may be
    /// all.
    fn range(&self) -> Range<u64> {
        match self {
            Bits::Range(bits) => bits.clone(),
            Bits::All | Bits::Some => 0..u64::MAX,
        }
    }
}

/// An instance, or an array of them, of a module.
#[derive(Debug, Clone)]
pub struct Instance {
    /// Its name in the module, through the generate blocks it stands in.
    pub name: Box<str>,
    pub symbol: SymbolRef,
    /// Whether a `bind` adds it.
    pub is_bound: bool,
    pub of: Of,
    /// An array's dimensions; `None` where one is not known.
    pub dims: Option<Vec<(i64, i64)>>,
    /// Where it stands, from its name to the end of its connections.
    pub source: Source,
    pub connections: Vec<Connection>,
}

impl Instance {
    /// How many elements it has, one if it is no array; `None` where that is
    /// not known.
    pub fn count(&self) -> Option<u64> {
        let dims = self.dims.as_ref()?.iter();
        Some(
            dims.map(|(left, right)| left.abs_diff(*right) + 1)
                .product(),
        )
    }
}

/// What an instance is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Of {
    Module(ModuleId),
    /// A definition no file declares, or whose body is not sure to be
    /// built, by its name.
    Unknown(Box<str>),
}

/// What one port of an instance is connected to. A port left unconnected
/// has none, but for an input left out that declares what it is then given,
/// and one that is a variable whose type starts as something defined.
#[derive(Debug, Clone)]
pub struct Connection {
    /// The port's name, as the module's own signal is named, or its place
    /// where neither the instance nor a definition names it.
    pub port: Box<str>,
    /// Its direction in the module; `None` where that is not known.
    pub direction: Option<Direction>,
    pub link: Link,
    /// What the instance reads and writes through it, of the module holding
    /// it; an array's elements together.
    pub uses: Uses,
}

/// How a port is joined to the module holding the instance. What an array
/// of instances is given or drives is that of all its elements side by
/// side, the last one's in the lowest bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Not lowered: only what it uses is known.
    Opaque(Stopped),
    /// An input, given a value of the port's width.
    In(ValueId),
    /// An output, driving these parts, the most significant first and
    /// together as wide as the port; or an `inout` or a `ref`, which is one
    /// with them.
    Out(Vec<Part>),
}

//! The concurrent assertions of a module, as data for a tool that checks
//! properties: [`Modules::assertions`], lowered when it is asked for, so that
//! [`Module`](crate::Module), its nodes and their readers stay as they are
//! and pay nothing.
//!
//! What an assertion computes is in [`Assertions::values`], an arena of its
//! own: a [`Plain`](AssertValue::Plain) value is a [`Value`] whose operands
//! are ids of this arena and whose reads are signals of the module, and a
//! [`Sampled`](AssertValue::Sampled) one is what a sampled value function
//! gives, `$past` and its kind, whose [`Sample`] says of what. No
//! [`Module::values`](crate::Module::values) holds one.
//!
//! What is not read stands in the tree as [`Unsupported`](PropertyKind::Unsupported)
//! at its place, with a reason, and is never dropped.

use std::ops::Range;

use astli_sema::typed::{
    self, Cycles, Member, Property as Typed, PropertyKind as TypedKind, SampledFunction, StmtKind,
    Timing, TypedBody,
};
use astli_sema::{
    Bits, Driver, Elaboration, ExprId as HirExpr, ExprKind as HirKind, Hir, Member as HirMember,
    Property as HirProperty, StmtId as HirStmt, SymbolKind, Value as Known,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_syntax::spelled_name;
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::build::{SAMPLED, Values};
use crate::expr::Run;
use crate::frames::{Body, Frames};
use crate::lower::Modules;
use crate::scopes::{At, Scopes};
use crate::{Edge, ModuleId, Op, SignalId, Source, Stopped, Value, ValueId, Why};

/// A [`Sample`] of [`Assertions::samples`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SampleId(u32);

impl SampleId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// The assertions of one module, those of its generate blocks and interface
/// instances among them: the module's own first, then each block's, and in
/// each the order of the source.
#[derive(Debug, Clone)]
pub struct Assertions {
    pub module: ModuleId,
    /// What they compute, each value after those it is made of.
    pub values: Vec<AssertValue>,
    /// What each sampled value function of [`values`](Self::values) samples,
    /// a nested one after the one inside it.
    pub samples: Vec<Sample>,
    pub assertions: Vec<Assertion>,
}

impl Assertions {
    /// The sample `id`.
    pub fn sample(&self, id: SampleId) -> &Sample {
        &self.samples[id.index()]
    }
}

/// A value of an assertion.
#[derive(Debug, Clone)]
pub enum AssertValue {
    /// A value like those of a module, over the values of this arena.
    Plain(Value),
    /// What a sampled value function gives, as wide as it is.
    Sampled(SampleId),
}

/// A sampled value function: what `$past(operand, cycles, gate)` and its
/// kind sample, and by which clock.
#[derive(Debug, Clone)]
pub struct Sample {
    pub function: SampledFunction,
    /// How many cycles back it looks, 1 for all but `$past`. Of `$rose` and
    /// `$fell` it is the least significant bit of the operand that counts.
    pub cycles: u64,
    pub operand: ValueId,
    /// `$past`'s gating expression: only the cycles it holds in count.
    pub gate: Option<ValueId>,
    /// The clock of the assertion, or of the clocked property around it.
    pub clock: Clocking,
    /// What the variables the operand reads are declared to be, which is what
    /// they are before the first cycle (16.5.1): the default sampled value.
    /// The others are as their type starts.
    pub declared: Vec<Declared>,
    pub source: Source,
}

/// The value a variable is declared with, which is its default sampled
/// value and nothing else: no hardware sets it, and a reader must not take
/// it for a reset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub signal: SignalId,
    /// All of the variable, or why it is not read: the declaration's value is
    /// no constant of bits, as an array's pattern is, or it reads another
    /// variable.
    pub value: Result<Bits, Unread>,
}

/// What clocks a sample or an assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clocking {
    Clock(Clock),
    /// None that is read, and why.
    Missing(NoClock),
}

/// An event that clocks: `@(posedge clk)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clock {
    /// `None` for any change of a one-bit value.
    pub edge: Option<Edge>,
    pub signal: ValueId,
    /// Whether the assertion stands in a procedure whose event it is, with
    /// none written (16.14.6).
    pub inferred: bool,
}

/// Why nothing clocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoClock {
    /// None is written, and none is inferred or defaulted.
    Nothing,
    /// A `default clocking` of the module gives it, which is not read.
    DefaultClocking,
    /// One is written, and is not read.
    Unread(Unread),
}

/// Why a form is not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// A form of property, of sequence or of assertion sema types or astli
    /// lowers no further, as `until`, a repetition or an assertion under a
    /// condition.
    Form(&'static str),
    /// A boolean expression that does not lower, or a sampled value function
    /// that is not read.
    Expression(Why),
}

/// What an assertion checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directive {
    Assert,
    Assume,
    Cover,
    Restrict,
    Expect,
}

/// The reset of an assertion. It is not sampled: it is the value of the
/// condition at each time it is looked at, where the values of the property
/// are those sampled before the clock's edge (16.12, 16.5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disable {
    /// Its `disable iff`.
    Written(ValueId),
    /// The module's `default disable iff`, which it does not write its own.
    Default(ValueId),
    /// Written or defaulted, and not read.
    Unread(Unread),
}

/// One concurrent assertion, or one of a generate block that each iteration
/// builds.
#[derive(Debug, Clone)]
pub struct Assertion {
    pub directive: Directive,
    /// Its label, where it has one that names the assertion itself.
    pub label: Option<Box<str>>,
    /// The generate blocks and interface instances it stands in, each with
    /// its index: `gen_lane[0]`; empty in the module itself.
    pub place: Box<str>,
    /// The scope of the module it stands in, as [`Names::scopes`](crate::Names::scopes)
    /// numbers them: what [`Names::typed`](crate::Names::typed) needs to
    /// find its statements.
    pub scope: usize,
    pub source: Source,
    pub clock: Clocking,
    pub disable: Option<Disable>,
    pub property: Property,
    /// What it runs where it holds, if it is not the empty statement: a
    /// statement of the typed body of its scope.
    pub pass: Option<typed::StmtId>,
    /// What it runs where it fails.
    pub fail: Option<typed::StmtId>,
}

impl Assertion {
    /// The first thing in it that is not read: its clock, its `disable iff`,
    /// or a part of its property, in that order.
    pub fn first_unread(&self) -> Option<&Unread> {
        let unread = match (&self.clock, &self.disable) {
            (Clocking::Missing(NoClock::Unread(why)), _) => Some(why),
            (_, Some(Disable::Unread(why))) => Some(why),
            _ => None,
        };
        unread.or_else(|| self.property.first_unread())
    }
}

impl Property {
    /// The first part of it that is not read, in source order.
    pub fn first_unread(&self) -> Option<&Unread> {
        match &self.kind {
            PropertyKind::Value(_) => None,
            PropertyKind::Unsupported(why) => Some(why),
            PropertyKind::Implication {
                antecedent,
                consequent,
                ..
            } => antecedent
                .first_unread()
                .or_else(|| consequent.first_unread()),
            PropertyKind::Delay { lhs, rhs, .. } => lhs
                .as_deref()
                .and_then(Property::first_unread)
                .or_else(|| rhs.first_unread()),
            PropertyKind::And(a, b) | PropertyKind::Or(a, b) => {
                a.first_unread().or_else(|| b.first_unread())
            }
            PropertyKind::Not(inner) => inner.first_unread(),
            PropertyKind::Clocked { clock, property } => match clock {
                Clocking::Missing(NoClock::Unread(why)) => Some(why),
                _ => property.first_unread(),
            },
        }
    }
}

/// A property, or a sequence, or a part of one.
#[derive(Debug, Clone)]
pub struct Property {
    pub source: Source,
    pub kind: PropertyKind,
}

#[derive(Debug, Clone)]
pub enum PropertyKind {
    /// A boolean expression: one bit, whether it is not zero.
    Value(ValueId),
    /// `a |-> b` where `overlapped`, `a |=> b` where not.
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
        clock: Clocking,
        property: Box<Property>,
    },
    /// What is not read, and why.
    Unsupported(Unread),
}

/// Where the sampled value functions of the expressions being lowered go.
#[derive(Default)]
pub(crate) struct Sampling {
    /// The clock of what is lowered now.
    pub clock: Option<Clocking>,
    pub samples: Vec<Sample>,
}

impl Sampling {
    pub(crate) fn clock(&self) -> Clocking {
        (self.clock.clone()).unwrap_or(Clocking::Missing(NoClock::Nothing))
    }
}

impl<'a> Modules<'a> {
    /// The concurrent assertions of the module `id`, lowered now: its time
    /// and memory are in proportion to them and to the size of the module's
    /// own typed bodies. What a `bind` adds is a module of its own, whose
    /// instance [`is_bound`](crate::Instance::is_bound).
    pub fn assertions(&'a self, id: ModuleId) -> Assertions {
        let scopes = self.scopes(id);
        let frames = Frames::new(self, &scopes);
        let mut listing = Listing {
            elaboration: self.elaboration,
            scopes,
            values: Values::default(),
            stopped: None,
            sampling: Sampling::default(),
            declared: FxHashMap::default(),
            disables: FxHashMap::default(),
            defaults: FxHashSet::default(),
            outer_default: false,
            reclocked: 0,
            assertions: Vec::new(),
        };
        listing.outer_default = listing.around_declares_a_default(self.frame(id));
        for at in listing.scopes.inside().collect::<Vec<_>>() {
            let typed = frames.typed(&listing.scopes, at);
            let body = Body::new(at, &typed, &frames);
            listing.scope(&body);
        }
        listing.finish(id)
    }
}

struct Listing<'a> {
    elaboration: &'a Elaboration,
    scopes: Scopes<'a>,
    values: Values,
    stopped: Option<Stopped>,
    sampling: Sampling,
    /// What each variable that is declared with a constant starts as.
    declared: FxHashMap<SignalId, Result<Bits, Unread>>,
    /// The `default disable iff` that each scope that has one holds.
    disables: FxHashMap<At, Disable>,
    /// The scopes that hold a `default clocking`.
    defaults: FxHashSet<At>,
    /// Whether a module declaration around this one has a `default disable
    /// iff`, which reaches into it (16.15) and is not applied.
    outer_default: bool,
    /// How many clocks within a property were read that are not the one
    /// around them.
    reclocked: usize,
    assertions: Vec<Assertion>,
}

/// How the procedure an assertion stands in runs it.
#[derive(Clone, Copy)]
enum Mode<'t> {
    /// As a static assertion: outside a procedure, or all of an `always`.
    Static,
    /// In an `always @(event)`, with that one event control and no timing
    /// control besides: the event, and whether the procedure uses its clock
    /// nowhere else, so that it is the clock of an assertion that has none.
    Event { timing: &'t Timing, free: bool },
    /// It is no static assertion, for this reason (16.14.6).
    Refused(&'static str),
}

/// What stands around an assertion that a procedure gives it.
#[derive(Clone, Copy)]
struct Around<'t> {
    mode: Mode<'t>,
    /// Whether a condition or a loop leads to it.
    guarded: bool,
    /// The keyword of the process it stands in.
    process: SyntaxKind,
}

impl<'a> Listing<'a> {
    fn run<'b>(&'b mut self, body: &Body<'b, 'a>) -> Run<'b, 'a> {
        let mut run = Run::new(&self.scopes, body, &mut self.values, &mut self.stopped);
        run.sampling = Some(&mut self.sampling);
        run
    }

    /// Why the expression that was just run gave up.
    fn unread(&mut self) -> Unread {
        let why = (self.stopped.take()).map_or(Why::Unlowered("this expression"), |it| it.why);
        Unread::Expression(why)
    }

    /// Whether `expr` is not zero.
    fn truth(&mut self, body: &Body<'_, 'a>, expr: typed::ExprId) -> Result<ValueId, Unread> {
        let value = self.run(body).truth(expr);
        value.ok_or_else(|| self.unread())
    }

    /// The condition of a `disable iff`, which has no clock: a sampled value
    /// function in it has none to sample by, and it is not read.
    fn condition(&mut self, body: &Body<'_, 'a>, expr: typed::ExprId) -> Result<ValueId, Unread> {
        let none = Unread::Form("a sampled value function in a `disable iff`, which has no clock");
        self.sampling.clock = Some(Clocking::Missing(NoClock::Unread(none.clone())));
        let before = self.sampling.samples.len();
        let value = self.truth(body, expr)?;
        match self.sampling.samples.len() == before {
            true => Ok(value),
            false => {
                self.sampling.samples.truncate(before);
                Err(none)
            }
        }
    }

    /// How the process `process` runs the assertions in it (16.14.6).
    fn procedure<'t>(&self, body: &Body<'t, 'a>, process: &'t typed::Process) -> Mode<'t> {
        let typed = body.typed;
        match process.kind {
            ASSERT_KW | ASSUME_KW | COVER_KW | RESTRICT_KW => Mode::Static,
            INITIAL_KW => Mode::Refused("an assertion in an `initial` procedure, which runs once"),
            FINAL_KW => Mode::Refused("an assertion in a `final` procedure"),
            ALWAYS_KW | ALWAYS_FF_KW => {
                let waits = waits(typed, process.body);
                match &typed[process.body].kind {
                    StmtKind::Timed {
                        timing: timing @ Timing::Events(events),
                        body: Some(_),
                    } if waits == 1 => match events.as_slice() {
                        [event]
                            if event.iff.is_none()
                                && matches!(event.edge, Some(POSEDGE_KW | NEGEDGE_KW)) =>
                        {
                            let free = !self.clock_used_elsewhere(body, process, event);
                            Mode::Event { timing, free }
                        }
                        _ => Mode::Refused(
                            "an assertion in a procedure whose event is not one edge without `iff`",
                        ),
                    },
                    StmtKind::Timed { .. } => Mode::Refused(
                        "an assertion in a procedure with other timing than one event control",
                    ),
                    _ if waits == 0 && only_assertions(typed, process.body) => Mode::Static,
                    _ => Mode::Refused(
                        "an assertion in an `always` with no event and more than assertions",
                    ),
                }
            }
            _ => Mode::Refused("an assertion in a procedure that is no `always` or `always_ff`"),
        }
    }

    /// Whether the procedure `process` uses a term of its event anywhere but
    /// in the event and in its assertions, so that the event is no clock that
    /// it infers (16.14.6).
    fn clock_used_elsewhere(
        &self,
        body: &Body<'_, 'a>,
        process: &typed::Process,
        event: &typed::Event,
    ) -> bool {
        let typed = body.typed;
        let hir = &self.elaboration.design()[typed.file()];
        let driver = Driver::Process(typed[process.body].hir);
        let accesses = self.scopes.modules.accesses(typed.file()).of(driver);
        let inside = |span: Span, outer: &Span| {
            span.src_id == outer.src_id && outer.start <= span.start && span.end <= outer.end
        };
        let event_at = hir[typed[event.expr].hir].span;
        let terms: FxHashSet<_> = (accesses.iter())
            .filter(|access| inside(access.at, &event_at))
            .map(|access| access.symbol)
            .collect();
        let mut asserted = Vec::new();
        assertion_spans(typed, hir, process.body, &mut asserted);
        (accesses.iter()).any(|access| {
            terms.contains(&access.symbol)
                && !inside(access.at, &event_at)
                && !asserted.iter().any(|span| inside(access.at, span))
        })
    }

    /// Whether a declaration around the body of `frame` holds a `default
    /// disable iff`.
    fn around_declares_a_default(&self, frame: usize) -> bool {
        let frame = &self.scopes.built.frames()[frame];
        let hir = &self.elaboration.design()[frame.file];
        let mut scope = hir[frame.scope].parent;
        while let Some(around) = scope {
            let holds = hir[around]
                .members
                .iter()
                .any(|member| matches!(member, HirMember::DefaultDisable(_)));
            if holds {
                return true;
            }
            scope = hir[around].parent;
        }
        false
    }

    /// Whether the clocks `a` and `b` are one: the same edge of the same bit.
    fn same(&self, a: &Clock, b: &Clock) -> bool {
        let (a_value, b_value) = (
            &self.values.0[a.signal.index()],
            &self.values.0[b.signal.index()],
        );
        a.edge == b.edge && a_value.op == b_value.op && a_value.width == b_value.width
    }

    /// The assertions of one scope, after its variables' declared values and
    /// its defaults.
    fn scope(&mut self, body: &Body<'_, 'a>) {
        let (at, typed) = (body.at, body.typed);
        let file = typed.file();
        let design = self.elaboration.design();
        let hir = &design[file];
        for member in typed.members() {
            match member {
                Member::Data(data) => {
                    let (Some(init), symbol) = (data.init, data.symbol) else {
                        continue;
                    };
                    let variable = astli_sema::SymbolRef { file, symbol };
                    let net = match &hir[symbol].kind {
                        SymbolKind::Net(_) => true,
                        SymbolKind::Port(port) => port.keyword.is_some_and(|it| it.is_net_type()),
                        _ => false,
                    };
                    if net {
                        continue;
                    }
                    let Some(signal) = self.scopes.signal_of(at, variable) else {
                        continue;
                    };
                    let value = match typed.value(body.walked, init) {
                        Some(Known::Bits(bits)) => Ok(bits),
                        Some(_) => Err(Unread::Form(
                            "a declared value that is an array or a structure",
                        )),
                        None => Err(Unread::Form("a declared value that is no constant")),
                    };
                    self.declared.insert(signal, value);
                }
                Member::DefaultClocking(_) => {
                    self.defaults.insert(at);
                }
                &Member::Declare { symbol, .. }
                    if matches!(&hir[symbol].kind, SymbolKind::Clocking(clocking)
                        if clocking.qualifier == Some(DEFAULT_KW)) =>
                {
                    self.defaults.insert(at);
                }
                Member::DefaultDisable(expr) => {
                    let disable = match self.condition(body, *expr) {
                        Ok(value) => Disable::Default(value),
                        Err(unread) => Disable::Unread(unread),
                    };
                    self.disables.insert(at, disable);
                }
                _ => {}
            }
        }
        let labels = self.labels(body);
        for member in typed.members() {
            if let Member::Process(process) = member {
                let around = Around {
                    mode: self.procedure(body, process),
                    guarded: false,
                    process: process.kind,
                };
                self.statement(body, &labels, process.body, process.extent, around);
            }
        }
    }

    /// The label of each statement the scope of `body` declares one for.
    fn labels(&self, body: &Body<'_, 'a>) -> FxHashMap<HirStmt, Box<str>> {
        let (frame, design) = (body.typed.frame(), self.elaboration.design());
        let scope = self.scopes.built.frames()[frame].scope;
        let hir = &design[body.typed.file()];
        let mut labels = FxHashMap::default();
        for member in &hir[scope].members {
            if let HirMember::Declare(symbol) = member
                && let SymbolKind::Label(stmt) = hir[*symbol].kind
            {
                labels.insert(stmt, spelled_name(&hir[*symbol].name.text).into());
            }
        }
        labels
    }

    /// The assertions in `stmt`, which `around` says how it is run.
    fn statement(
        &mut self,
        body: &Body<'_, 'a>,
        labels: &FxHashMap<HirStmt, Box<str>>,
        stmt: typed::StmtId,
        extent: Span,
        around: Around<'_>,
    ) {
        let typed = body.typed;
        match &typed[stmt].kind {
            StmtKind::ConcurrentAssertion { .. } => {
                self.assertion(body, labels, stmt, extent, around)
            }
            StmtKind::Block { stmts, .. } => {
                for &inner in stmts {
                    self.statement(body, labels, inner, extent, around);
                }
            }
            StmtKind::Timed {
                body: Some(inner), ..
            } => self.statement(body, labels, *inner, extent, around),
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let around = Around {
                    guarded: true,
                    ..around
                };
                for inner in then_branch.iter().chain(else_branch) {
                    self.statement(body, labels, *inner, extent, around);
                }
            }
            StmtKind::Case { items, .. } => {
                let around = Around {
                    guarded: true,
                    ..around
                };
                for inner in items.iter().filter_map(|item| item.body) {
                    self.statement(body, labels, inner, extent, around);
                }
            }
            StmtKind::For { body: inner, .. }
            | StmtKind::Foreach { body: inner, .. }
            | StmtKind::Loop { body: inner, .. }
            | StmtKind::Wait { body: inner, .. } => {
                let around = Around {
                    guarded: true,
                    ..around
                };
                if let Some(inner) = inner {
                    self.statement(body, labels, *inner, extent, around);
                }
            }
            // What an immediate assertion runs is under its condition.
            StmtKind::Assertion { pass, fail, .. } => {
                let around = Around {
                    guarded: true,
                    ..around
                };
                for inner in pass.iter().chain(fail) {
                    self.statement(body, labels, *inner, extent, around);
                }
            }
            _ => {}
        }
    }

    /// The concurrent assertion `stmt`.
    fn assertion(
        &mut self,
        body: &Body<'_, 'a>,
        labels: &FxHashMap<HirStmt, Box<str>>,
        stmt: typed::StmtId,
        extent: Span,
        around: Around<'_>,
    ) {
        let typed = body.typed;
        let StmtKind::ConcurrentAssertion {
            keyword,
            clock,
            disable,
            property,
            pass,
            fail,
        } = &typed[stmt].kind
        else {
            return;
        };
        let at = body.at;
        let design = self.elaboration.design();
        let hir = &design[typed.file()];
        let written = typed[stmt].hir;
        let source = Source {
            frame: typed.frame(),
            file: typed.file(),
            span: match around.process {
                ASSERT_KW | ASSUME_KW | COVER_KW | RESTRICT_KW | EXPECT_KW => extent,
                _ => hir[written].span,
            },
        };
        let directive = match keyword {
            ASSUME_KW => Directive::Assume,
            COVER_KW => Directive::Cover,
            RESTRICT_KW => Directive::Restrict,
            EXPECT_KW => Directive::Expect,
            _ => Directive::Assert,
        };
        let mut refusal = match (keyword, around.mode) {
            (EXPECT_KW, _) => Some("`expect`, which waits for its property"),
            (_, Mode::Refused(why)) => Some(why),
            _ if around.guarded => Some("an assertion under a condition or a loop"),
            _ => None,
        };
        let event = match (around.mode, refusal) {
            (Mode::Event { timing, .. }, None) => Some(self.clocking(body, timing, true)),
            _ => None,
        };
        let unclocked = |listing: &Self, because: &'static str| match () {
            _ if listing
                .scopes
                .outward(at)
                .any(|at| listing.defaults.contains(&at)) =>
            {
                Clocking::Missing(NoClock::DefaultClocking)
            }
            _ => Clocking::Missing(NoClock::Unread(Unread::Form(because))),
        };
        let clocking = match (clock, refusal) {
            (_, Some(why)) => Clocking::Missing(NoClock::Unread(Unread::Form(why))),
            (Some(timing), None) => {
                let written = self.clocking(body, timing, false);
                if let Some(event) = &event {
                    match (&written, event) {
                        (Clocking::Clock(w), Clocking::Clock(e)) if self.same(w, e) => {}
                        _ => {
                            refusal =
                                Some("an assertion clocked by another event than its `always`");
                        }
                    }
                }
                written
            }
            (None, None) => match (around.mode, event) {
                (Mode::Event { free: true, .. }, Some(event)) => event,
                (Mode::Event { .. }, _) => {
                    unclocked(self, "a clock the procedure uses besides its event")
                }
                _ => match self
                    .scopes
                    .outward(at)
                    .any(|at| self.defaults.contains(&at))
                {
                    true => Clocking::Missing(NoClock::DefaultClocking),
                    false => Clocking::Missing(NoClock::Nothing),
                },
            },
        };
        let (clocking, disable, tree) = match refusal {
            Some(why) => {
                let unread = Unread::Form(why);
                let clocking = Clocking::Missing(NoClock::Unread(unread.clone()));
                let source = self.place_of(body, property.hir);
                let kind = PropertyKind::Unsupported(unread);
                (clocking, None, Property { source, kind })
            }
            None => {
                let disable = match disable {
                    Some(expr) => Some(match self.condition(body, *expr) {
                        Ok(value) => Disable::Written(value),
                        Err(unread) => Disable::Unread(unread),
                    }),
                    None => {
                        let mut found =
                            (self.scopes.outward(at)).filter_map(|at| self.disables.get(&at));
                        match found.next() {
                            Some(disable) => Some(disable.clone()),
                            None if self.outer_default => Some(Disable::Unread(Unread::Form(
                                "a default disable iff of an enclosing module declaration",
                            ))),
                            None => None,
                        }
                    }
                };
                let tree = self.property(body, &clocking, property);
                (clocking, disable, tree)
            }
        };
        self.sampling.clock = None;
        let label = labels.get(&written).cloned();
        let prefix = &self.scopes.all[at].prefix;
        let place = prefix.strip_suffix('.').unwrap_or(prefix).into();
        self.assertions.push(Assertion {
            directive,
            label,
            place,
            scope: at,
            source,
            clock: clocking,
            disable,
            property: tree,
            pass: pass.filter(|&it| !matches!(typed[it].kind, StmtKind::Empty)),
            fail: *fail,
        });
    }

    fn place_of(&self, body: &Body<'_, 'a>, expr: HirExpr) -> Source {
        let hir = &self.elaboration.design()[body.typed.file()];
        Source {
            frame: body.typed.frame(),
            file: body.typed.file(),
            span: hir[expr].span,
        }
    }

    /// The clock `timing` is.
    fn clocking(&mut self, body: &Body<'_, 'a>, timing: &Timing, inferred: bool) -> Clocking {
        let missing = |why| Clocking::Missing(NoClock::Unread(Unread::Form(why)));
        let Timing::Events(events) = timing else {
            return missing("a clock that is no event");
        };
        let [event] = events.as_slice() else {
            return missing("a clock of several events");
        };
        if event.iff.is_some() {
            return missing("a clock with `iff`");
        }
        let edge = match event.edge {
            Some(POSEDGE_KW) => Some(Edge::Pos),
            Some(NEGEDGE_KW) => Some(Edge::Neg),
            None => None,
            Some(_) => return missing("a clock at `edge`"),
        };
        let value = self.run(body).value(event.expr);
        let Some(signal) = value else {
            return Clocking::Missing(NoClock::Unread(self.unread()));
        };
        if self.values.width(signal) != 1 {
            return missing("a clock that is wider than a bit");
        }
        Clocking::Clock(Clock {
            edge,
            signal,
            inferred,
        })
    }

    /// The property `property`, which `clocking` clocks.
    fn property(&mut self, body: &Body<'_, 'a>, clocking: &Clocking, property: &Typed) -> Property {
        let source = self.place_of(body, property.hir);
        let kind = match &property.kind {
            TypedKind::Expr(expr) => {
                self.sampling.clock = Some(clocking.clone());
                match self.truth(body, *expr) {
                    Ok(value) => PropertyKind::Value(value),
                    Err(unread) => PropertyKind::Unsupported(unread),
                }
            }
            TypedKind::Implication {
                overlapped,
                antecedent,
                consequent,
            } => {
                let (antecedent, consequent) = self.pair(body, clocking, antecedent, consequent);
                PropertyKind::Implication {
                    overlapped: *overlapped,
                    antecedent,
                    consequent,
                }
            }
            TypedKind::Delay { lhs, cycles, rhs } => {
                let (lhs, rhs) = match lhs {
                    Some(lhs) => {
                        let (lhs, rhs) = self.pair(body, clocking, lhs, rhs);
                        (Some(lhs), rhs)
                    }
                    None => (None, Box::new(self.property(body, clocking, rhs))),
                };
                PropertyKind::Delay {
                    lhs,
                    cycles: *cycles,
                    rhs,
                }
            }
            TypedKind::And(a, b) => {
                let (a, b) = self.pair(body, clocking, a, b);
                PropertyKind::And(a, b)
            }
            TypedKind::Or(a, b) => {
                let (a, b) = self.pair(body, clocking, a, b);
                PropertyKind::Or(a, b)
            }
            TypedKind::Not(a) => PropertyKind::Not(Box::new(self.property(body, clocking, a))),
            TypedKind::Clocked {
                clock,
                property: inner,
            } => {
                let written = self.clocking(body, clock, false);
                match (&written, clocking) {
                    (Clocking::Clock(a), Clocking::Clock(b)) if self.same(a, b) => {}
                    _ => self.reclocked += 1,
                }
                let property = Box::new(self.property(body, &written, inner));
                PropertyKind::Clocked {
                    clock: written,
                    property,
                }
            }
            TypedKind::Unsupported => {
                let hir = &self.elaboration.design()[body.typed.file()];
                PropertyKind::Unsupported(Unread::Form(form(hir, property.hir)))
            }
        };
        Property { source, kind }
    }

    /// The operands `lhs` and `rhs` of a property that `clocking` clocks. A
    /// clock in `lhs` also clocks `rhs`, unless parentheses end it (16.13.3),
    /// which the tree does not tell, so `rhs` is read only if it has its own.
    fn pair(
        &mut self,
        body: &Body<'_, 'a>,
        clocking: &Clocking,
        lhs: &Typed,
        rhs: &Typed,
    ) -> (Box<Property>, Box<Property>) {
        let before = self.reclocked;
        let lhs = self.property(body, clocking, lhs);
        let rhs = match self.reclocked != before && !matches!(rhs.kind, TypedKind::Clocked { .. }) {
            true => Property {
                source: self.place_of(body, rhs.hir),
                kind: PropertyKind::Unsupported(Unread::Form(
                    "an operand after one with another clock, which may clock it too",
                )),
            },
            false => self.property(body, clocking, rhs),
        };
        (Box::new(lhs), Box::new(rhs))
    }

    /// The assertions and what they use, whole.
    fn finish(mut self, module: ModuleId) -> Assertions {
        let mut samples = std::mem::take(&mut self.sampling.samples);
        for sample in &mut samples {
            let mut signals = Vec::new();
            self.values.reads(sample.operand, |signal, _: Range<u64>| {
                if signal != SAMPLED {
                    signals.push(signal);
                }
            });
            signals.sort();
            signals.dedup();
            for signal in signals {
                if let Some(value) = self.declared.get(&signal) {
                    let value = value.clone();
                    sample.declared.push(Declared { signal, value });
                }
            }
        }
        let values = (self.values.0.into_iter())
            .map(|value| match value.op {
                Op::Read { signal, low } if signal == SAMPLED => {
                    AssertValue::Sampled(SampleId(low as u32))
                }
                _ => AssertValue::Plain(value),
            })
            .collect();
        Assertions {
            module,
            values,
            samples,
            assertions: self.assertions,
        }
    }
}

/// What a property or sequence sema reads no further is.
fn form(hir: &Hir, expr: HirExpr) -> &'static str {
    match &hir[expr].kind {
        HirKind::Property(property) => match property {
            HirProperty::Binary { op, .. } => match op {
                UNTIL_KW => "`until`",
                S_UNTIL_KW => "`s_until`",
                UNTIL_WITH_KW => "`until_with`",
                S_UNTIL_WITH_KW => "`s_until_with`",
                IMPLIES_KW => "`implies`",
                IFF_KW => "`iff` in a property",
                INTERSECT_KW => "`intersect`",
                WITHIN_KW => "`within`",
                THROUGHOUT_KW => "`throughout`",
                HASH_MINUS_HASH | HASH_EQ_HASH => "`#-#` and `#=#`",
                _ => "an operator of sequences with an operand that is a property",
            },
            HirProperty::Unary { op, .. } => match op {
                NEXTTIME_KW => "`nexttime`",
                S_NEXTTIME_KW => "`s_nexttime`",
                ALWAYS_KW => "`always`",
                S_ALWAYS_KW => "`s_always`",
                EVENTUALLY_KW => "`eventually`",
                S_EVENTUALLY_KW => "`s_eventually`",
                ACCEPT_ON_KW | REJECT_ON_KW | SYNC_ACCEPT_ON_KW | SYNC_REJECT_ON_KW => {
                    "`accept_on` and `reject_on`"
                }
                STRONG_KW | WEAK_KW => "`strong` and `weak`",
                FIRST_MATCH_KW => "`first_match`",
                _ => "`not` with an operand that is not a property",
            },
            HirProperty::Delay { .. } => {
                "a `##` whose bounds are no constants in order, or whose operand is a property"
            }
            HirProperty::Repetition { .. } => "a repetition",
            HirProperty::Match { .. } => "a match item",
            HirProperty::If { .. } => "`if` in a property",
            HirProperty::Case { .. } => "`case` in a property",
            HirProperty::Clocked { .. } => "a clock",
        },
        HirKind::Opaque(_) => "a construct sema does not read",
        _ => "a property or a sequence the design declares, or a method of one",
    }
}

/// How many timing controls, of delays, events and `wait`, `stmt` holds.
fn waits(typed: &TypedBody, stmt: typed::StmtId) -> usize {
    let mut count = 0;
    let mut open = vec![stmt];
    while let Some(stmt) = open.pop() {
        if matches!(
            typed[stmt].kind,
            StmtKind::Timed { .. } | StmtKind::Wait { .. }
        ) {
            count += 1;
        }
        children(typed, stmt, |inner| open.push(inner));
    }
    count
}

/// Whether `stmt` is an assertion, or a block of nothing else.
fn only_assertions(typed: &TypedBody, stmt: typed::StmtId) -> bool {
    match &typed[stmt].kind {
        StmtKind::ConcurrentAssertion { .. } => true,
        StmtKind::Block { locals, stmts, .. } => {
            locals.is_empty() && stmts.iter().all(|&inner| only_assertions(typed, inner))
        }
        _ => false,
    }
}

/// The span of each concurrent assertion in `stmt`.
fn assertion_spans(typed: &TypedBody, hir: &Hir, stmt: typed::StmtId, into: &mut Vec<Span>) {
    let mut open = vec![stmt];
    while let Some(stmt) = open.pop() {
        if matches!(typed[stmt].kind, StmtKind::ConcurrentAssertion { .. }) {
            into.push(hir[typed[stmt].hir].span);
        }
        children(typed, stmt, |inner| open.push(inner));
    }
}

/// Gives `f` each statement directly in `stmt`.
fn children(typed: &TypedBody, stmt: typed::StmtId, mut f: impl FnMut(typed::StmtId)) {
    match &typed[stmt].kind {
        StmtKind::Block { stmts, .. } => stmts.iter().for_each(|&it| f(it)),
        StmtKind::If {
            then_branch,
            else_branch,
            ..
        } => then_branch
            .iter()
            .chain(else_branch.iter())
            .for_each(|&it| f(it)),
        StmtKind::Case { items, .. } => items.iter().filter_map(|it| it.body).for_each(f),
        StmtKind::For { body, .. }
        | StmtKind::Foreach { body, .. }
        | StmtKind::Loop { body, .. }
        | StmtKind::Timed { body, .. }
        | StmtKind::Wait { body, .. } => body.iter().for_each(|&it| f(it)),
        StmtKind::Assertion { pass, fail, .. }
        | StmtKind::ConcurrentAssertion { pass, fail, .. } => {
            pass.iter().chain(fail.iter()).for_each(|&it| f(it))
        }
        _ => {}
    }
}

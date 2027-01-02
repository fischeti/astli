//! Elaboration: what a design means once its parameters have values.
//!
//! Each answer is a query computed when first asked and kept: a parameter's
//! value, a declaration's type. A query that asks for itself, as a parameter
//! defined by its own value does, is unknown rather than a loop. No pass
//! order would do, since a parameter can call a package's function that
//! takes `$bits` of a type whose width is another parameter.
//!
//! Values are computed in a **body**: a package, a definition with its
//! parameters at their defaults, or a file's top level, its `$unit`. A name
//! declared in another package or at the top of a file is computed in that
//! one's body.
//!
//! An expression is sized as the standard sizes it: each operand has a type
//! of its own, an operator either takes the operand's or extends it to the
//! width of the expression around it, and an assignment extends to the
//! wider of its sides, then truncates. A constant function runs with
//! variables of its own, under a limit on the statements it may take.
//!
//! What sema cannot evaluate is [`Value::Unknown`] and absorbs whatever is
//! computed from it: a name it does not model, a construct left opaque, a
//! cycle, a function that runs too long.

pub(crate) mod call;
mod class;
mod context;
mod coverage;
pub(crate) mod expr;
pub(crate) mod format;
mod interface;
mod pattern;
pub(crate) mod select;
mod shared;
mod top;
mod tree;

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use astli_syntax::SyntaxKind::{self, *};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bind::{self, Bound};
use crate::design::{Design, FileId, SymbolRef};
use crate::hir::*;
use crate::resolve::{Names, Resolution};
use crate::types::{
    self, ArrayTy, AssociativeTy, DynamicTy, EnumTy, MemberTy, Packed, Shape, StructTy, Ty,
};
use crate::unknown::Reason;
use crate::value::{self, Bit, Bits, Literal, Value};
use call::system_reason;
pub(crate) use context::Step;
pub use context::{Context, Root};
pub use coverage::{CaseValue, Coverage, Matched};
pub use expr::{Operator, compound};
use expr::{convert, four_state, literal_type};
use shared::{Arena, Memo, Shards};
pub use top::{TopError, TopSetting, TopValue};
pub use tree::{Child, ChildKind};
use tree::{Deferred, Keyed};

/// Where values are computed: a package, a definition with its parameters
/// decided, a file's top level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId(u32);

impl BodyId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone)]
struct Body {
    file: FileId,
    /// The scope it gives values to: a definition's, a generate block's, a
    /// class's, or the file's.
    scope: ScopeId,
    /// The body a generate block is built in or a class is declared in;
    /// `None` for a definition's or a file's, which see nothing of where they
    /// are instantiated.
    parent: Option<BodyId>,
    /// What is decided outside the body: an instance's overrides, a loop
    /// iteration's genvar, what a `let` is used with.
    given: FxHashMap<SymbolId, Given>,
    /// The `defparam`s and chosen `bind`s a body above passes down through
    /// this one; with those written in it, they are its `deferred`.
    passed: Vec<Deferred>,
}

/// A value a body is given.
#[derive(Debug, Clone)]
enum Given {
    /// A parameter's override, written in `file` and evaluated in `body`:
    /// where its instance stands, which a bound instance's file is not.
    Override {
        body: BodyId,
        file: FileId,
        expr: ExprId,
    },
    /// A top's parameter set from outside the design, as a simulator's
    /// `-G` sets one.
    Literal(Literal),
    /// A genvar's value in one iteration of its loop.
    Genvar(Value),
    /// The body of the interface an interface port is connected to, or why
    /// sema does not know it.
    Interface(Result<BodyId, Reason>),
    /// No type: what a type parameter of an interface has where only a
    /// port names the interface.
    Open,
    /// The type of what a use of a `let` gives a formal with none.
    Type(Ty),
}

/// What is known of one file, worked out when first needed.
#[derive(Default)]
struct FileFacts {
    /// The scopes holding a `defparam` or a chosen `bind`, and those around
    /// them.
    defers: OnceLock<FxHashSet<ScopeId>>,
}

/// A design elaborated on demand: the values of its constants and the types
/// of its declarations.
///
/// Queries take `&self` and keep their answers inside, so one elaboration
/// serves a whole design, and threads share it. A query asks others as it
/// goes, and one asked again while it runs is a cycle, which only the
/// thread running it can tell from another thread's asking; threads asking
/// the same thing at once both compute it, and none waits for another's
/// query (S33 in `docs/sema.md`).
pub struct Elaboration {
    design: Arc<Design>,
    /// The instances bound into every instance of each definition.
    binds: FxHashMap<SymbolRef, Vec<tree::Added>>,
    /// The definitions elaborated, whose `bind`s apply; `None` for every
    /// one.
    elaborated: Option<FxHashSet<SymbolRef>>,
    facts: Vec<FileFacts>,
    bodies: Arena<Body>,
    /// The body of each package, each definition at its defaults, and each
    /// file's top level.
    defaults: FxHashMap<(FileId, ScopeId), BodyId>,
    values: Memo<(BodyId, SymbolId), Value>,
    types: Memo<(BodyId, SymbolId), Ty>,
    /// The bodies instances of each definition have been given, by the
    /// values of its parameters and the interfaces its ports are connected
    /// to.
    instances: Shards<SymbolRef, Vec<Keyed>>,
    /// The bodies uses of each `let` have been given, by the body declaring
    /// it: one for each list of types its formals take.
    lets: Shards<(BodyId, SymbolId), Vec<BodyId>>,
    /// The bodies of each class's specializations, by the body declaring it
    /// and the values of its parameters.
    classes: Shards<(BodyId, SymbolId), Vec<Keyed>>,
    /// The specialization of each class that is given no parameter.
    unspecialized: Memo<(BodyId, SymbolId), Option<BodyId>>,
    /// The specialization each one's class extends.
    bases: Memo<BodyId, Option<BodyId>>,
    /// The definition and body of each instance a port's connection or a
    /// hierarchical name reaches, by the body it is built in; `None` for an
    /// instance of a gate or of a definition no file declares.
    held: Memo<(BodyId, SymbolRef), Option<(SymbolRef, BodyId)>>,
    /// What each body builds. A generate condition naming a block beside
    /// it asks for the body's children while they are being built: that
    /// cycle finds none.
    children: Memo<BodyId, Arc<[Child]>>,
    /// The generate blocks each body builds, apart from its instances.
    blocks: Memo<BodyId, Arc<[BodyId]>>,
    /// The `defparam`s and chosen `bind`s on their way down through each
    /// body.
    deferred: Memo<BodyId, Arc<[Deferred]>>,
    /// The `defparam`s and chosen `bind`s whose path starts at a top, by
    /// the top's definition.
    absolute: OnceLock<FxHashMap<SymbolRef, Vec<Deferred>>>,
    /// The body of each top that such a path reaches into, or that has
    /// parameters set, by its definition and the text each is set to.
    tops: Shards<(SymbolRef, Vec<(SymbolId, String)>), BodyId>,
    /// The body [`alone`](Elaboration::alone) gives each definition.
    alone: Shards<SymbolRef, BodyId>,
}

/// Where an expression is evaluated: in a body, and in the run of a
/// constant function if one is running.
#[derive(Clone, Copy)]
pub(crate) struct Cx<'a> {
    body: BodyId,
    file: FileId,
    run: Option<&'a Run>,
    /// What a walk of this body has typed and evaluated, outside any
    /// function's run.
    kept: Option<&'a Kept>,
    /// The statements the outermost constant function running may still
    /// take, those it calls included. A query asked during a run starts
    /// outside it, with a budget of its own, so its value is the same
    /// whoever asks it first.
    steps: Option<&'a Cell<u32>>,
}

impl Cx<'_> {
    /// Where an expression written in `file` is evaluated in `body`,
    /// outside a constant function's run and a walk.
    pub(crate) fn new(body: BodyId, file: FileId) -> Cx<'static> {
        Cx {
            body,
            file,
            run: None,
            kept: None,
            steps: None,
        }
    }

    pub(crate) fn file(&self) -> FileId {
        self.file
    }
}

/// The generate blocks one walk of the tree has entered, up to
/// [`Elaboration::BLOCKS`], or fewer in a definition no top builds. A walk
/// that goes through a block once for each path to it is charged for it
/// once, so a walk of the tree and one of its bodies agree on where they
/// stop.
#[derive(Debug)]
pub struct Blocks {
    entered: FxHashSet<BodyId>,
    limit: usize,
}

impl Default for Blocks {
    fn default() -> Self {
        Blocks::up_to(Elaboration::BLOCKS)
    }
}

impl Blocks {
    pub(crate) fn up_to(limit: usize) -> Blocks {
        Blocks {
            entered: FxHashSet::default(),
            limit,
        }
    }

    /// Whether the walk may enter the generate block `body`: one it entered
    /// before, or one more while it has entered fewer than its limit.
    pub fn enter(&mut self, body: BodyId) -> bool {
        if self.entered.contains(&body) {
            return true;
        }
        self.entered.len() < self.limit && self.entered.insert(body)
    }

    /// Whether the walk entered the generate block `body`.
    pub fn entered(&self, body: BodyId) -> bool {
        self.entered.contains(&body)
    }
}

/// Each expression's own type and value in one body, as a walk of it finds
/// them. An expression's type is built from its operands', so a walk asking
/// at every level of a deep expression would otherwise type it again at
/// each.
#[derive(Default)]
pub(crate) struct Kept {
    types: RefCell<FxHashMap<ExprId, Ty>>,
    values: RefCell<FxHashMap<ExprId, Value>>,
}

/// What a walk of one body asks of an elaboration, each expression typed
/// and evaluated once however often it is asked.
pub struct Walked<'a> {
    elaboration: &'a Elaboration,
    body: BodyId,
    file: FileId,
    kept: Kept,
}

impl Walked<'_> {
    fn cx(&self) -> Cx<'_> {
        Cx {
            body: self.body,
            file: self.file,
            run: None,
            kept: Some(&self.kept),
            steps: None,
        }
    }

    pub fn elaboration(&self) -> &Elaboration {
        self.elaboration
    }

    /// [`Elaboration::expr_type`] in this body.
    pub fn expr_type(&self, expr: ExprId) -> Ty {
        self.elaboration.self_type(self.cx(), expr)
    }

    /// [`Elaboration::eval`] in this body.
    pub fn eval(&self, expr: ExprId) -> Value {
        self.elaboration.eval_self(self.cx(), expr)
    }

    /// Which way `condition` goes, where it is a constant: `None` where it
    /// is not, or holds an `x`.
    pub fn taken(&self, condition: ExprId) -> Option<bool> {
        match self.eval(condition) {
            Value::Bits(bits) => match bits.truth() {
                crate::value::Bit::One => Some(true),
                crate::value::Bit::Zero => Some(false),
                _ => None,
            },
            Value::Real(real) => Some(real != 0.0),
            _ => None,
        }
    }

    /// The lowest and highest index a select reaches, where they are
    /// constant: its `index`, or the ends of the part-select `range` makes
    /// of it with its operator, `:`, `+:` or `-:`.
    pub fn reaches(
        &self,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    ) -> Option<(i64, i64)> {
        let constant = |expr: ExprId| self.elaboration.integer(self.cx(), expr).ok();
        let first = constant(index)?;
        let (a, b) = match range {
            None => (first, first),
            Some((COLON, end)) => (first, constant(end)?),
            Some((PLUS_COLON, width)) => {
                (first, first.checked_add(constant(width)?.checked_sub(1)?)?)
            }
            Some((MINUS_COLON, width)) => {
                (first.checked_sub(constant(width)?.checked_sub(1)?)?, first)
            }
            Some(_) => return None,
        };
        Some((a.min(b), a.max(b)))
    }
}

/// A run of statements with variables of their own: a constant function's,
/// with its arguments and return value, or a generate loop's header, with
/// its genvar.
#[derive(Default)]
pub(crate) struct Run {
    /// The function run, whose name holds its return value; `None` for a
    /// loop's header, which returns nothing.
    function: Option<SymbolId>,
    locals: RefCell<FxHashMap<SymbolId, Value>>,
    /// Why what the locals hold is no longer known, once an expression may
    /// have left a write to one undone: the run then gives no value.
    lost: Cell<Option<Reason>>,
}

// Threads share an elaboration, as an editor's requests or a linter's
// files do.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<Elaboration>();
};

impl Elaboration {
    /// How deep a walk of the instance tree goes, each instance and each
    /// generate block a level: a definition that instantiates itself with
    /// a new parameter each time makes the tree endless. Every walk stops
    /// here, so what a check sees is what the tree shows.
    pub const DEPTH: usize = 128;

    /// How many generate blocks one walk of the tree enters, past which it
    /// takes each other block for undecided and goes no deeper there: a
    /// design's tree many times over, and a bound on what loops nested in
    /// loops can cost. A body's children are built for whoever asks first
    /// and kept, so the bound is the walk's, as [`Blocks`] counts it, and
    /// what a walk enters depends on the walk alone.
    pub const BLOCKS: usize = 1 << 20;

    /// How many generate blocks a definition checked [`alone`](Self::alone)
    /// builds, and each loop in it: its defaults may be values it is never
    /// built with, such as a string that marks a parameter as not set, whose
    /// number makes a loop endless in effect.
    pub(crate) const ALONE: usize = 1 << 13;

    /// An elaboration of `design` in which every `bind` applies, as though
    /// each definition were elaborated.
    pub fn new(design: Arc<Design>) -> Elaboration {
        // Every body at its defaults is made here, so that finding one takes
        // no lock: a file's top level, and each definition's and package's
        // scope.
        let bodies = Arena::default();
        let mut defaults = FxHashMap::default();
        for (file, hir) in design.files() {
            for (scope, held) in hir.scopes() {
                if matches!(held.kind, ScopeKind::File | ScopeKind::Definition) {
                    let body = bodies.push(Body {
                        file,
                        scope,
                        parent: None,
                        given: FxHashMap::default(),
                        passed: Vec::new(),
                    });
                    defaults.insert((file, scope), BodyId(body as u32));
                }
            }
        }
        Elaboration {
            facts: design.files().map(|_| FileFacts::default()).collect(),
            binds: tree::binds(&design),
            design,
            elaborated: None,
            bodies,
            defaults,
            values: Memo::default(),
            types: Memo::default(),
            instances: Shards::default(),
            lets: Shards::default(),
            classes: Shards::default(),
            unspecialized: Memo::default(),
            bases: Memo::default(),
            held: Memo::default(),
            children: Memo::default(),
            blocks: Memo::default(),
            deferred: Memo::default(),
            absolute: OnceLock::new(),
            tops: Shards::default(),
            alone: Shards::default(),
        }
    }

    /// An elaboration of `design` from `tops`, in which a `bind` a
    /// definition holds applies only if the tops reach that definition, as
    /// only what is elaborated binds.
    pub fn with_tops(design: Arc<Design>, tops: &[impl AsRef<str>]) -> Elaboration {
        let mut elaboration = Elaboration::new(design);
        elaboration.elaborated = Some(elaboration.reached_from(tops));
        elaboration
    }

    pub fn design(&self) -> &Design {
        &self.design
    }

    /// The body of a package, or of a module, interface or program with its
    /// parameters at their defaults; `None` for any other symbol.
    pub fn body(&self, definition: SymbolRef) -> Option<BodyId> {
        match self.design.symbol(definition).kind {
            SymbolKind::Definition { scope, .. } => Some(self.default_body(definition.file, scope)),
            _ => None,
        }
    }

    /// The value of a parameter or enum member of `body`'s, declared in it
    /// or in a generate block inside it; unknown for anything else.
    pub fn value(&self, body: BodyId, symbol: SymbolId) -> Value {
        let cx = self.cx(body);
        let at = SymbolRef {
            file: cx.file,
            symbol,
        };
        match self.owner(cx, at) {
            Some(owner) if owner == body => {}
            Some(_) => return Value::unknown(Reason::Invalid),
            None => return Value::unknown(self.foreign(at)),
        }
        self.values
            .get((body, symbol), Value::unknown(Reason::Cycle), || {
                self.compute_value(cx, symbol)
            })
    }

    /// The type of a declaration of `body`'s: a parameter's, a typedef's, an
    /// enum member's, a net's, a variable's, a function's return type.
    pub fn type_of(&self, body: BodyId, symbol: SymbolId) -> Ty {
        let cx = self.cx(body);
        self.types
            .get((body, symbol), Ty::unknown(Reason::Cycle), || {
                self.compute_type(cx, symbol)
            })
    }

    /// The type `expr`, written in `body`, has by itself, before the
    /// expression around it sizes it.
    pub fn expr_type(&self, body: BodyId, expr: ExprId) -> Ty {
        self.self_type(self.cx(body), expr)
    }

    /// The value of `expr`, written in `body`, at the type it has by
    /// itself.
    pub fn eval(&self, body: BodyId, expr: ExprId) -> Value {
        self.eval_self(self.cx(body), expr)
    }

    /// The value of `attribute`, written in `body`'s file, as `body` sees
    /// it: `1'b1` where none is written.
    pub fn attribute(&self, body: BodyId, attribute: &Attribute) -> Value {
        match attribute.value {
            Some(value) => self.eval(body, value),
            None => Value::Bits(Bits::bit_value(Bit::One)),
        }
    }

    /// `body`, for a walk that asks the type and value of many of its
    /// expressions and of the expressions they are built of.
    pub fn walk(&self, body: BodyId) -> Walked<'_> {
        self.walk_in(body, self.scope(body).0)
    }

    /// [`walk`](Self::walk) for expressions written in `file`, which is not
    /// `body`'s where a `bind` adds an instance: its overrides and
    /// connections are written in the `bind`'s file and evaluated in the
    /// body it binds into.
    pub fn walk_in(&self, body: BodyId, file: FileId) -> Walked<'_> {
        Walked {
            elaboration: self,
            body,
            file,
            kept: Kept {
                types: RefCell::new(FxHashMap::with_capacity_and_hasher(64, Default::default())),
                values: RefCell::default(),
            },
        }
    }

    /// What the arguments of an elaboration system task, written in `body`,
    /// say: a string, as `$sformatf` formats it with the rest. `None` where
    /// the first is no string, or sema cannot tell what they make.
    pub(crate) fn message(&self, body: BodyId, args: &[Arg]) -> Option<String> {
        let cx = self.cx(body);
        let Some(Arg::Positional(Some(first))) = args.first() else {
            return None;
        };
        let hir = &self.design[cx.file];
        if !hir[*first].kind.is_string() && self.self_type(cx, *first) != Ty::String {
            return None;
        }
        match self.formatted(cx, args) {
            Value::String(text) => Some(String::from_utf8_lossy(&text).into_owned()),
            _ => None,
        }
    }

    /// The type of `at` as `body` sees it: a declaration of the body's, of
    /// one around it, of a package or of a file's top level. Unknown for
    /// what only a hierarchical name reaches.
    pub fn symbol_type(&self, body: BodyId, at: SymbolRef) -> Ty {
        self.type_in(self.cx(body), at)
    }

    /// The bits of a variable that `expr`, written in `body`, names: the
    /// variable's name, or a select or member of it. They count from 0, a
    /// packed value's from its least significant bit, an unpacked array's
    /// from its left bound's element and an unpacked struct's from its
    /// first member, so two places in one variable overlap if their ranges
    /// do. `None` where an index is not known, or the type is not.
    pub fn reach(&self, body: BodyId, expr: ExprId) -> Option<Range<u64>> {
        let (offset, width, _) = self.reached(self.cx(body), expr)?;
        Some(offset..offset + width)
    }

    /// The parameters the top `top` is given a value for, by what sets it
    /// or a `defparam`. An instance's body may be shared by one giving what
    /// another leaves out, so [`ChildKind::Instance`] says it of each.
    pub(crate) fn given_top(&self, top: BodyId) -> Box<[SymbolId]> {
        let mut given: Box<[SymbolId]> =
            (self.bodies.get(top.index()).given.keys().copied()).collect();
        given.sort_unstable();
        given
    }

    /// What each name `file` uses refers to.
    pub fn names(&self, file: FileId) -> &Names {
        self.design.names(file)
    }

    /// What each port of its definition the instance `at` connects is
    /// connected to, as [`bind`](crate::bind) binds them: in the order
    /// written, then what `.*` connects. A port it leaves unconnected is
    /// not listed; the port is its definition's symbol, what connects it
    /// the instance's.
    pub fn connections(&self, at: SymbolRef) -> Vec<(SymbolId, Bound)> {
        bind::connections(&self.design, at)
    }

    /// Each port of its definition the instance `at` gives nothing, not by
    /// position, by name nor by `.*`, and whether it writes so, `.name()`
    /// or a position left empty, rather than leaving it out. `None` where
    /// sema does not know the definition or all of its ports, two files
    /// declare it, or a connection is one sema does not lower.
    pub fn unconnected(&self, at: SymbolRef) -> Option<Vec<(SymbolRef, bool)>> {
        bind::unconnected(&self.design, at)
    }

    /// What each parameter of its definition the instance `at` overrides is
    /// given, in the order written: by position among those that are not
    /// local, or by name.
    pub fn overrides(&self, at: SymbolRef) -> Vec<(SymbolId, ExprId)> {
        bind::overrides(&self.design, at)
    }

    /// The member of a struct or union that `expr`, an `a.b` written in
    /// `body`, names, as the type of `a` there has it; `None` where `a` is
    /// no struct or union sema knows, or has no member `b`.
    pub fn member(&self, body: BodyId, expr: ExprId) -> Option<MemberTy> {
        let hir = &self.design[self.scope(body).0];
        let ExprKind::Member { base, name } = &hir[expr].kind else {
            return None;
        };
        let ty = match self.expr_type(body, *base) {
            Ty::Struct(ty)
            | Ty::Packed(Packed {
                shape: Shape::Struct(ty),
                ..
            }) => ty,
            _ => return None,
        };
        (ty.members.iter())
            .find(|member| member.name == name.text)
            .cloned()
    }

    // -------------------------------------------------------------- bodies

    /// The body at its defaults that what `scope` of `file` holds is
    /// evaluated in: the innermost definition's or package's around it, or
    /// the file's top level.
    pub fn body_at(&self, file: FileId, scope: ScopeId) -> BodyId {
        let hir = &self.design[file];
        let around = hir.enclosing(scope, ScopeKind::Definition);
        self.default_body(file, around.unwrap_or(hir.root()))
    }

    /// The file and the scope `body` gives values to.
    pub fn scope(&self, body: BodyId) -> (FileId, ScopeId) {
        let body = self.bodies.get(body.index());
        (body.file, body.scope)
    }

    pub(crate) fn cx(&self, body: BodyId) -> Cx<'static> {
        Cx::new(body, self.scope(body).0)
    }

    /// The body a generate block's `body` is built in: the one around it,
    /// or for a loop's block the iteration holding its genvar; `None` for a
    /// definition's, a package's or a file's.
    pub fn parent(&self, body: BodyId) -> Option<BodyId> {
        self.bodies.get(body.index()).parent
    }

    /// The genvar a loop's block is an iteration of, and its value there;
    /// `None` for any other body.
    pub(crate) fn loop_genvar(&self, body: BodyId) -> Option<(SymbolId, Value)> {
        let header = self.bodies.get(self.parent(body)?.index());
        header.given.iter().find_map(|(symbol, given)| match given {
            Given::Genvar(value) => Some((*symbol, value.clone())),
            _ => None,
        })
    }

    fn given(&self, body: BodyId, symbol: SymbolId) -> Option<Given> {
        self.bodies.get(body.index()).given.get(&symbol).cloned()
    }

    fn new_body(&self, body: Body) -> BodyId {
        BodyId(self.bodies.push(body) as u32)
    }

    /// The body of a file's top level, or of a definition's or a package's
    /// scope, at its defaults.
    pub(crate) fn default_body(&self, file: FileId, scope: ScopeId) -> BodyId {
        self.defaults[&(file, scope)]
    }

    /// The body `at` takes its value in, seen from `cx`: the innermost
    /// around `cx` whose scope holds it, or the package or file top level
    /// declaring it. `None` for what another definition declares, which only
    /// a hierarchical name reaches, and for a member of a package more than
    /// one file declares, which one a compiler keeps being a guess.
    pub(crate) fn owner(&self, cx: Cx, at: SymbolRef) -> Option<BodyId> {
        let hir = &self.design[at.file];
        let home = self.design.symbol(at).scope;
        let outermost =
            |scope: ScopeId| matches!(hir[scope].kind, ScopeKind::Definition | ScopeKind::File);
        let in_class = hir.enclosing(home, ScopeKind::Class).is_some();
        let mut body = Some(cx.body);
        while let Some(id) = body {
            // Whether the body's scope is one around `at`, out to its
            // definition's or its file's.
            let holds = |id: BodyId| {
                let held = self.bodies.get(id.index());
                let mut scope = home;
                while scope != held.scope && !outermost(scope) {
                    scope = hir[scope].parent?;
                }
                (held.file == at.file && scope == held.scope).then_some(id)
            };
            // What a class inherits is its base's.
            let found = match in_class && self.is_class(id) {
                true => self.bases(id).find_map(holds),
                false => holds(id),
            };
            if found.is_some() {
                return found;
            }
            body = self.bodies.get(id.index()).parent;
        }
        let mut scope = home;
        while !outermost(scope) {
            scope = hir[scope].parent?;
        }
        let package = |owner: Option<SymbolId>| {
            owner.is_some_and(|owner| {
                matches!(
                    hir[owner].kind,
                    SymbolKind::Definition {
                        keyword: PACKAGE_KW,
                        ..
                    }
                )
            })
        };
        match (hir[scope].kind, hir[scope].owner) {
            (ScopeKind::File, _) => Some(self.default_body(at.file, scope)),
            (_, Some(owner)) if package(Some(owner)) => {
                let name = &hir[owner].name.text;
                (!self.design.is_ambiguous(name)).then(|| self.default_body(at.file, scope))
            }
            _ => None,
        }
    }

    // --------------------------------------------------------------- facts

    /// What `expr`, written in `file` and evaluated in `body`, names. Of a
    /// member, `f().m`, the type of what it is taken of may say it where the
    /// names alone do not.
    pub fn resolution_in(&self, body: BodyId, file: FileId, expr: ExprId) -> Option<Resolution> {
        self.resolution(Cx::new(body, file), expr)
    }

    fn resolution(&self, cx: Cx, expr: ExprId) -> Option<Resolution> {
        match &self.design[cx.file][expr].kind {
            ExprKind::Member { base, name } => match self.design.names(cx.file).expr(expr) {
                found @ Some(Resolution::Declared(_)) => found,
                found => match self.self_type(cx, *base) {
                    Ty::Class(class) => Some(self.design.class_member(class.class, &name.text)),
                    _ => found,
                },
            },
            _ => self.design.names(cx.file).expr(expr),
        }
    }

    /// Why `expr`, a name that resolves to no declaration, has no value or
    /// type: the region or the package that hides it, if one may.
    fn unresolved(&self, cx: Cx, expr: ExprId) -> Reason {
        self.design.names(cx.file).hidden(expr)
    }

    // ------------------------------------------------------------- queries

    fn compute_value(&self, cx: Cx, symbol: SymbolId) -> Value {
        let hir = &self.design[cx.file];
        let at = SymbolRef {
            file: cx.file,
            symbol,
        };
        match &self.design.symbol(at).kind {
            SymbolKind::Parameter(parameter) if !parameter.is_type => {
                let ty = self.type_of(cx.body, symbol);
                if let Some(Given::Literal(given)) = self.given(cx.body, symbol) {
                    return convert(given.at(&ty), &ty);
                }
                match self.source(cx, symbol, parameter.value) {
                    Some((from, value)) => self.eval_assign(from, value, &ty),
                    None => Value::unknown(Reason::Unset),
                }
            }
            SymbolKind::EnumMember { value, owner } => {
                let Enum { base, members, .. } = &hir[*owner];
                let index = (members.iter().position(|&it| it == symbol))
                    .expect("an enum member is among its enum's members");
                let ty = self.enum_base(cx, base);
                match (value, index) {
                    (Some(value), _) => self.eval_assign(cx, *value, &ty),
                    (None, 0) => convert(Value::Bits(Bits::from_u64(1, false, 0)), &ty),
                    (None, _) => match self.value(cx.body, members[index - 1]) {
                        Value::Bits(previous) => {
                            let one = Bits::from_u64(previous.width(), previous.is_signed(), 1);
                            Value::Bits(previous.add(&one))
                        }
                        previous => value::derived([&previous], Reason::Invalid),
                    },
                }
            }
            SymbolKind::Other(opaque) => Value::unknown(Reason::Opaque(cx.file, *opaque)),
            // A `let`, which is typed but not evaluated.
            SymbolKind::Let { .. } => {
                Value::unknown(Reason::Unmodelled(Construct::Syntax(LET_DECL)))
            }
            SymbolKind::Port(_) if hir.is_let_formal(symbol) => {
                Value::unknown(Reason::Unmodelled(Construct::Syntax(LET_DECL)))
            }
            // A scope of the hierarchy, whose members a hierarchical name
            // reads where it is built.
            SymbolKind::Instance(_) | SymbolKind::Block(_) => Value::unknown(Reason::Undecided),
            // A type, a definition: no value at all.
            SymbolKind::Parameter(_)
            | SymbolKind::Typedef(_)
            | SymbolKind::Forward
            | SymbolKind::Definition { .. }
            | SymbolKind::Class(_) => Value::unknown(Reason::Invalid),
            _ => Value::unknown(Reason::Runtime),
        }
    }

    fn compute_type(&self, cx: Cx, symbol: SymbolId) -> Ty {
        let hir = &self.design[cx.file];
        let at = SymbolRef {
            file: cx.file,
            symbol,
        };
        match &self.design.symbol(at).kind {
            // A type parameter's type is the one it names.
            SymbolKind::Parameter(Parameter {
                is_type: true,
                value,
                ..
            }) => match self.source(cx, symbol, *value) {
                Some((from, value)) => self.type_or_expr(from, value),
                None => Ty::unknown(Reason::Unset),
            },
            SymbolKind::Parameter(parameter) => {
                // Neither type nor range: the type of its value.
                let Type {
                    kind: TypeKind::Implicit { signing },
                    packed: 0,
                    ..
                } = &parameter.ty
                else {
                    return self.resolve_type(cx, &parameter.ty);
                };
                let own = match self.given(cx.body, symbol) {
                    Some(Given::Literal(given)) => literal_type(&given),
                    _ => match self.source(cx, symbol, parameter.value) {
                        // `'1` fills a context, and has none here; tools give
                        // it 32 bits.
                        Some((from, value)) if self.fills(from, value) => {
                            Ty::Packed(Packed::vector(32, false, true))
                        }
                        Some((from, value)) => self.self_type(from, value),
                        None => return self.resolve_type(cx, &parameter.ty),
                    },
                };
                let signed = |own: bool| signing.map_or(own, |it| it == SIGNED_KW);
                // Four-state whatever its value, as tools have it, but for an
                // enum or a struct, whose type an assignment to one needs.
                match own {
                    Ty::Packed(
                        own @ Packed {
                            shape: Shape::Vector { .. },
                            ..
                        },
                    ) => Ty::Packed(Packed::vector(own.width, signed(own.signed), true)),
                    Ty::Packed(
                        own @ Packed {
                            shape: Shape::Enum(_) | Shape::Struct(_),
                            ..
                        },
                    ) => Ty::Packed(Packed {
                        signed: signed(own.signed),
                        ..own
                    }),
                    Ty::Packed(own) => four_state(Ty::Packed(Packed {
                        signed: signed(own.signed),
                        ..own
                    })),
                    own => own,
                }
            }
            SymbolKind::Typedef(ty) => named(self.resolve_type(cx, ty), &hir[symbol].name.text, at),
            SymbolKind::EnumMember { owner, .. } => match hir[*owner].typedef {
                Some(typedef) => self.type_of(cx.body, typedef),
                None => self.enum_type(cx, *owner),
            },
            SymbolKind::Port(port) if port.ty.is_untyped() && hir.is_let_formal(symbol) => {
                match self.given(cx.body, symbol) {
                    Some(Given::Type(ty)) => ty,
                    _ => Ty::unknown(Reason::Invalid),
                }
            }
            SymbolKind::Let { expr, .. } => self.self_type(cx, *expr),
            SymbolKind::Port(Port { ty, .. }) => match self.port_interface(cx, at, ty) {
                Some(interface) => self.dimensioned(cx, interface, ty),
                None => self.resolve_type(cx, ty),
            },
            SymbolKind::Net(Data { ty, .. }) | SymbolKind::Variable(Data { ty, .. }) => {
                self.resolve_type(cx, ty)
            }
            SymbolKind::Genvar(_) => Ty::INTEGER,
            SymbolKind::Iterator(Some(array)) => match self.self_type(cx, *array) {
                Ty::Array(array) => array.element.clone(),
                Ty::Dynamic(array) => array.element.clone(),
                Ty::Associative(array) => array.element.clone(),
                ty => types::derived([&ty], Reason::Invalid),
            },
            SymbolKind::Subroutine {
                returns: Some(ty), ..
            } => self.resolve_type(cx, ty),
            SymbolKind::Other(opaque) => Ty::unknown(Reason::Opaque(cx.file, *opaque)),
            SymbolKind::Instance(instance) => self.instance_type(cx, at, instance),
            SymbolKind::Block(_) => Ty::unknown(Reason::Undecided),
            _ => Ty::unknown(Reason::Invalid),
        }
    }

    /// Where a parameter of `cx`'s body takes its value from: the override
    /// its instance gives, evaluated where the instance stands, or its
    /// default. A class's parameter has none outside a specialization, as
    /// where a walk of what declares the class comes to it.
    fn source(
        &self,
        cx: Cx,
        symbol: SymbolId,
        default: Option<ExprId>,
    ) -> Option<(Cx<'static>, ExprId)> {
        let hir = &self.design[cx.file];
        let home = hir[symbol].scope;
        if let Some(SymbolKind::Class(class)) = hir[home].owner.map(|owner| &hir[owner].kind)
            && class.parameters.contains(&symbol)
            && self.scope(cx.body).1 != home
        {
            return None;
        }
        match self.given(cx.body, symbol) {
            Some(Given::Override { body, file, expr }) => Some((Cx::new(body, file), expr)),
            Some(Given::Open) => None,
            _ => default.map(|default| (self.cx(cx.body), default)),
        }
    }

    /// Where the value of `at`, a parameter as `body` sees it, is written:
    /// the override its instance gives, or its default, with the body that
    /// evaluates it. `None` where no expression gives it one.
    pub(crate) fn value_source(&self, body: BodyId, at: SymbolRef) -> Option<(BodyId, ExprId)> {
        let SymbolKind::Parameter(parameter) = &self.design.symbol(at).kind else {
            return None;
        };
        let owner = self.owner(self.cx(body), at)?;
        let (from, expr) = self.source(self.cx(owner), at.symbol, parameter.value)?;
        Some((from.body, expr))
    }

    /// The type `at` has, seen from `cx`.
    fn type_in(&self, cx: Cx, at: SymbolRef) -> Ty {
        match self.owner(cx, at) {
            // Each iteration of a loop is a body of its own, which would
            // keep its genvar's type once more, though it is always this.
            Some(_) if matches!(self.design.symbol(at).kind, SymbolKind::Genvar(_)) => Ty::INTEGER,
            Some(body) => self.type_of(body, at.symbol),
            None => Ty::unknown(self.foreign(at)),
        }
    }

    /// Why `at` has no body seen from where it is read, as
    /// [`owner`](Elaboration::owner) finds none: a member of a package two
    /// files declare, or what another definition declares, which depends
    /// on where that one is built.
    pub(super) fn foreign(&self, at: SymbolRef) -> Reason {
        let hir = &self.design[at.file];
        let definition = hir.enclosing(self.design.symbol(at).scope, ScopeKind::Definition);
        match definition.and_then(|scope| hir[scope].owner) {
            Some(owner) if self.design.is_ambiguous(&hir[owner].name.text) => {
                let name = &hir[owner].name.text;
                let package = SymbolRef {
                    file: at.file,
                    symbol: owner,
                };
                Reason::Twice(self.design.package(name).unwrap_or(package))
            }
            _ => Reason::Undecided,
        }
    }

    /// The value `at` has, seen from `cx`: a variable of the running
    /// function's, or a constant.
    fn symbol_value(&self, cx: Cx, at: SymbolRef) -> Value {
        if let Some(run) = cx.run
            && at.file == cx.file
            && let Some(value) = run.locals.borrow().get(&at.symbol)
        {
            return value.clone();
        }
        // A genvar has a value only in an iteration of its loop.
        if let SymbolKind::Genvar(_) = self.design.symbol(at).kind {
            let mut body = Some(cx.body);
            while let Some(id) = body {
                let held = self.bodies.get(id.index());
                if held.file == at.file
                    && let Some(Given::Genvar(value)) = held.given.get(&at.symbol)
                {
                    return value.clone();
                }
                body = held.parent;
            }
            return Value::unknown(Reason::Undecided);
        }
        match self.owner(cx, at) {
            Some(body) => self.value(body, at.symbol),
            None => Value::unknown(self.foreign(at)),
        }
    }

    // --------------------------------------------------------------- types

    /// The type `ty` spells, its dimensions evaluated in `cx`.
    fn resolve_type(&self, cx: Cx, ty: &Type) -> Ty {
        let base = match &ty.kind {
            TypeKind::Implicit { signing } => {
                Ty::Packed(Packed::scalar(*signing == Some(SIGNED_KW), true))
            }
            TypeKind::Builtin { keyword, signing } => builtin(*keyword, *signing),
            TypeKind::Named(name) => self.named_type(cx, *name),
            TypeKind::Enum(id) => self.enum_type(cx, *id),
            TypeKind::Struct {
                keyword,
                packed,
                signing,
                fields,
            } => self.struct_type(cx, *keyword == UNION_KW, *packed, *signing, fields),
            TypeKind::Opaque(opaque) => Ty::unknown(Reason::Opaque(cx.file, *opaque)),
            TypeKind::TypeOf(expr) => self.type_or_expr(cx, *expr),
            TypeKind::Matched { value, path } => {
                let whole = self.self_type(cx, *value);
                path.iter().fold(whole, |ty, step| matched(&ty, step))
            }
            TypeKind::Index { array, dim } => self.self_type(cx, *array).index(*dim),
        };
        self.dimensioned(cx, base, ty)
    }

    /// `base` with the dimensions `ty` writes, evaluated in `cx`.
    fn dimensioned(&self, cx: Cx, base: Ty, ty: &Type) -> Ty {
        let (packed, unpacked) = ty.dims.split_at(ty.packed);
        let whole = match packed.is_empty() {
            true => base,
            false => match base {
                Ty::Packed(base) => match self.packed_array(cx, base, packed) {
                    Ok(array) => Ty::Packed(array),
                    Err(reason) => return Ty::unknown(reason),
                },
                base => return types::derived([&base], Reason::Invalid),
            },
        };
        self.unpacked(cx, whole, unpacked)
    }

    /// `whole` with the unpacked dimensions `dims`, the first the outermost.
    fn unpacked(&self, cx: Cx, mut whole: Ty, dims: &[Dim]) -> Ty {
        for dim in dims.iter().rev() {
            let hir = &self.design[cx.file];
            let dollar = |expr: ExprId| matches!(hir[expr].kind, ExprKind::Keyword(DOLLAR));
            let queue = match *dim {
                Dim::Empty => Some((false, None)),
                Dim::Single(size) if dollar(size) => Some((true, None)),
                Dim::Range(left, last) if dollar(left) => match self.bound(cx, last) {
                    Ok(last @ 0..) => Some((true, Some(last as usize + 1))),
                    Ok(_) => return Ty::unknown(Reason::Invalid),
                    Err(reason) => return Ty::unknown(reason),
                },
                _ => None,
            };
            if let Some((queue, limit)) = queue {
                whole = Ty::Dynamic(Arc::new(DynamicTy {
                    queue,
                    limit,
                    element: whole,
                }));
                continue;
            }
            let index = match *dim {
                Dim::Wildcard => Some(None),
                Dim::Single(size) => self.index_type(cx, size).map(Some),
                _ => None,
            };
            if let Some(index) = index {
                whole = Ty::Associative(Arc::new(AssociativeTy {
                    index,
                    element: whole,
                }));
                continue;
            }
            let (left, right) = match self.unpacked_bounds(cx, dim) {
                Ok(bounds) => bounds,
                Err(reason) => return Ty::unknown(reason),
            };
            whole = Ty::Array(Arc::new(ArrayTy {
                left,
                right,
                element: whole,
            }));
        }
        whole
    }

    /// `base` with the packed dimensions `dims`, the first the outermost. A
    /// scalar's signing is the whole array's, and its first dimension makes
    /// it a vector.
    fn packed_array(&self, cx: Cx, base: Packed, dims: &[Dim]) -> Result<Packed, Reason> {
        let signed = matches!(base.shape, Shape::Scalar) && base.signed;
        let mut element = match base.shape {
            Shape::Scalar => None,
            _ => Some(base.clone()),
        };
        let mut width = u64::from(base.width);
        let mut shape = Shape::Scalar;
        for dim in dims.iter().rev() {
            let Dim::Range(left, right) = *dim else {
                return Err(Reason::Invalid);
            };
            let (left, right) = (self.bound(cx, left)?, self.bound(cx, right)?);
            width *= left.abs_diff(right) + 1;
            if width > u64::from(Bits::MAX_WIDTH) {
                return Err(Reason::Budget);
            }
            shape = match element.take() {
                None => Shape::Vector { left, right },
                Some(element) => Shape::Array {
                    left,
                    right,
                    element: Arc::new(element),
                },
            };
            element = Some(Packed {
                width: width as u32,
                signed: false,
                four_state: base.four_state,
                shape: shape.clone(),
            });
        }
        Ok(Packed {
            width: width as u32,
            signed,
            four_state: base.four_state,
            shape,
        })
    }

    /// An unpacked dimension's bounds: `[left:right]`, or `[n]` as `[0:n-1]`.
    /// Why not for a dynamic array, a queue or an associative array, which
    /// have none, or a bound sema cannot evaluate.
    pub(crate) fn unpacked_bounds(&self, cx: Cx, dim: &Dim) -> Result<(i64, i64), Reason> {
        match *dim {
            Dim::Range(left, right) => Ok((self.bound(cx, left)?, self.bound(cx, right)?)),
            Dim::Single(size) => match self.integer(cx, size)? {
                size @ 1.. => Ok((0, size - 1)),
                _ => Err(Reason::Invalid),
            },
            Dim::Empty | Dim::Wildcard => Err(Reason::Invalid),
        }
    }

    /// The type of an associative array's keys, `[size]` its dimension;
    /// `None` where that holds a size rather than a type.
    fn index_type(&self, cx: Cx, size: ExprId) -> Option<Ty> {
        // A class may be one specialization of it, `C#(8)`.
        let name = match self.design[cx.file][size].kind {
            ExprKind::Keyword(_) | ExprKind::Type(_) => return Some(self.type_or_expr(cx, size)),
            ExprKind::Call { callee, .. } => callee,
            _ => size,
        };
        let Some(Resolution::Declared(at)) = self.resolution(cx, name) else {
            return None;
        };
        let names_type = matches!(
            self.design.symbol(at).kind,
            SymbolKind::Typedef(_)
                | SymbolKind::Parameter(Parameter { is_type: true, .. })
                | SymbolKind::Class(_)
        );
        names_type.then(|| self.named_type(cx, size))
    }

    /// A struct or union of `fields`: packed, of packed members, or not.
    fn struct_type(
        &self,
        cx: Cx,
        union: bool,
        packed: bool,
        signing: Option<SyntaxKind>,
        fields: &[Field],
    ) -> Ty {
        let members: Vec<MemberTy> = (fields.iter())
            .map(|field| {
                let ty = self.resolve_type(cx, &field.ty);
                let initial = field.default.filter(|_| !packed && !union);
                MemberTy {
                    name: field.name.text.clone(),
                    file: cx.file,
                    span: field.name.span,
                    initial: initial.map(|initial| self.eval_assign(cx, initial, &ty)),
                    ty,
                }
            })
            .collect();
        if !packed {
            return Ty::Struct(Arc::new(StructTy {
                name: None,
                typedef: None,
                union,
                members,
            }));
        }
        let mut widths = Vec::new();
        let mut four_state = false;
        for member in &members {
            let Ty::Packed(member) = &member.ty else {
                return types::derived([&member.ty], Reason::Invalid);
            };
            widths.push(member.width);
            four_state |= member.four_state;
        }
        let width = match union {
            true => widths.iter().copied().max(),
            false => widths.iter().copied().try_fold(0u32, u32::checked_add),
        };
        match width {
            Some(width) if width > 0 && width <= Bits::MAX_WIDTH => Ty::Packed(Packed {
                width,
                signed: signing == Some(SIGNED_KW),
                four_state,
                shape: Shape::Struct(Arc::new(StructTy {
                    name: None,
                    typedef: None,
                    union,
                    members,
                })),
            }),
            Some(0) => Ty::unknown(Reason::Invalid),
            _ => Ty::unknown(Reason::Budget),
        }
    }

    /// An enum's base type: `int` when none is written.
    /// The enum `id`, unnamed: a typedef's type names it.
    fn enum_type(&self, cx: Cx, id: EnumId) -> Ty {
        let Enum { base, members, .. } = &self.design[cx.file][id];
        match self.enum_base(cx, base) {
            Ty::Packed(base) => Ty::Packed(Packed {
                shape: Shape::Enum(Arc::new(EnumTy {
                    name: None,
                    typedef: None,
                    base: base.clone(),
                    members: (members.iter())
                        .map(|&symbol| SymbolRef {
                            file: cx.file,
                            symbol,
                        })
                        .collect(),
                })),
                ..base
            }),
            base => types::derived([&base], Reason::Invalid),
        }
    }

    fn enum_base(&self, cx: Cx, base: &Type) -> Ty {
        match base {
            Type {
                kind: TypeKind::Implicit { signing: None },
                dims,
                ..
            } if dims.is_empty() => Ty::INT,
            base => self.resolve_type(cx, base),
        }
    }

    /// The type a name stands for: a typedef's, a type parameter's, a
    /// class's, or a virtual interface's.
    fn named_type(&self, cx: Cx, path: ExprId) -> Ty {
        if let Some(interface) = self.virtual_type(cx, path) {
            return interface;
        }
        let (name, args) = match &self.design[cx.file][path].kind {
            // A specialization, `C#(8)`.
            ExprKind::Call { callee, args } => (*callee, Some(&**args)),
            // `bus.id_t`, a type the interface of a port declares.
            ExprKind::Member { base, name } => {
                if let Ty::Interface(interface) = self.self_type(cx, *base) {
                    return self.interface_member(&interface, &name.text);
                }
                return Ty::unknown(self.unresolved(cx, path));
            }
            _ => (path, None),
        };
        let Some(Resolution::Declared(at)) = self.resolution(cx, name) else {
            return Ty::unknown(self.unresolved(cx, name));
        };
        let symbol = self.design.symbol(at);
        match symbol.kind {
            SymbolKind::Typedef(_) | SymbolKind::Parameter(Parameter { is_type: true, .. }) => {
                self.type_in(self.through_class(cx, name, at), at)
            }
            SymbolKind::Class(_) => self.class_type(cx, at, name, args),
            SymbolKind::Other(opaque) => Ty::unknown(Reason::Opaque(at.file, opaque)),
            _ => Ty::unknown(Reason::Invalid),
        }
    }

    /// The type `expr` names, if it is a type, or else its own: the operand
    /// of `$bits` or `type()`.
    fn type_or_expr(&self, cx: Cx, expr: ExprId) -> Ty {
        let hir = &self.design[cx.file];
        match &hir[expr].kind {
            ExprKind::Type(ty) => self.resolve_type(cx, ty),
            ExprKind::Keyword(keyword) => builtin(*keyword, None),
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match self.resolution(cx, expr) {
                Some(Resolution::Declared(at)) => match &self.design.symbol(at).kind {
                    SymbolKind::Typedef(_)
                    | SymbolKind::Parameter(Parameter { is_type: true, .. })
                    | SymbolKind::Class(_) => self.named_type(cx, expr),
                    _ => self.self_type(cx, expr),
                },
                _ => Ty::unknown(self.unresolved(cx, expr)),
            },
            ExprKind::Select { .. } => match self.dimensioned_type(cx, expr) {
                Some(ty) => ty,
                None => self.self_type(cx, expr),
            },
            ExprKind::Call { callee, .. }
                if let Some(Resolution::Declared(at)) = self.resolution(cx, *callee)
                    && let SymbolKind::Class(_) = self.design.symbol(at).kind =>
            {
                self.named_type(cx, expr)
            }
            _ => self.self_type(cx, expr),
        }
    }

    /// The type `expr` names if it is a type with packed dimensions,
    /// `nib_t [3:0]`: where a type or a value may stand, it reads as a
    /// part-select of the name, as only the name's declaration tells them
    /// apart. `None` if the name is not a type.
    fn dimensioned_type(&self, cx: Cx, expr: ExprId) -> Option<Ty> {
        let hir = &self.design[cx.file];
        let mut dims = Vec::new();
        let mut at = expr;
        while let ExprKind::Select { base, index, range } = &hir[at].kind {
            // A packed dimension is a range; `[i]` and `[i+:w]` select.
            let Some((COLON, right)) = range else {
                return None;
            };
            dims.push(Dim::Range(*index, *right));
            at = *base;
        }
        if !matches!(hir[at].kind, ExprKind::Name(_) | ExprKind::Scoped { .. })
            || self.is_value(cx, at)
        {
            return None;
        }
        // The innermost select is the first dimension written.
        dims.reverse();
        Some(match self.type_or_expr(cx, at) {
            Ty::Packed(element) => match self.packed_array(cx, element, &dims) {
                Ok(array) => Ty::Packed(array),
                Err(reason) => Ty::unknown(reason),
            },
            element => types::derived([&element], Reason::Invalid),
        })
    }

    /// Whether `expr` is an unbased unsized literal, `'0` or `'1`.
    fn fills(&self, cx: Cx, expr: ExprId) -> bool {
        self.design[cx.file][expr].kind.is_fill()
    }

    /// Why an expression of `kind`, which sema does not evaluate, has no
    /// value or type.
    fn unevaluated(&self, cx: Cx, kind: &ExprKind) -> Reason {
        match kind {
            ExprKind::Opaque(opaque) => Reason::Opaque(cx.file, *opaque),
            ExprKind::Loose(_) => Reason::Unresolved,
            ExprKind::Tagged { .. } => Reason::Unmodelled(Construct::Tagged),
            ExprKind::With { .. } => Reason::Unmodelled(Construct::Method),
            // A handle, or what solving constraints gives.
            ExprKind::Keyword(NULL_KW | THIS_KW | SUPER_KW | NEW_KW)
            | ExprKind::Constrained { .. } => Reason::Runtime,
            ExprKind::System(name) => system_reason(name),
            ExprKind::Keyword(keyword) => Reason::Unmodelled(Construct::Syntax(*keyword)),
            // A type, a range, a property, a pattern with nothing to
            // take its type from: nothing with a value of its own.
            _ => Reason::Invalid,
        }
    }

    /// `expr` as a constant integer, or why it is none.
    fn integer(&self, cx: Cx, expr: ExprId) -> Result<i64, Reason> {
        // Most are a literal, `[7:0]`, read as it is written.
        if let ExprKind::Literal { value, .. } = &self.design[cx.file][expr].kind
            && let Literal::Bits(bits) = &**value
        {
            return bits.to_i64().ok_or(Reason::Invalid);
        }
        whole(&self.eval_self(cx, expr))
    }

    /// `expr` as a dimension's bound, an `int`: an unsigned value that fits
    /// 32 bits is read as one, so `N-1` of an `int unsigned N = 0` is -1,
    /// and `[N-1:0]` two bits rather than four billion, as `slang` has it.
    fn bound(&self, cx: Cx, expr: ExprId) -> Result<i64, Reason> {
        let bits = match self.eval_self(cx, expr) {
            Value::Bits(bits) => bits,
            value => return Err(value::cause([&value], Reason::Invalid)),
        };
        let bound = match bits.is_signed() {
            true => bits.to_i64().filter(|&bound| i32::try_from(bound).is_ok()),
            false => bits
                .to_u64()
                .and_then(|bound| u32::try_from(bound).ok())
                .map(|bound| i64::from(bound as i32)),
        };
        bound.ok_or(Reason::Invalid)
    }
}

/// `value` as an integer: one with an unknown bit, or too wide, is none.
fn whole(value: &Value) -> Result<i64, Reason> {
    match value {
        Value::Bits(bits) => bits.to_i64().ok_or(Reason::Invalid),
        value => Err(value::cause([value], Reason::Invalid)),
    }
}

/// The type a keyword names, with `signed` or `unsigned` if written.
pub(crate) fn builtin(keyword: SyntaxKind, signing: Option<SyntaxKind>) -> Ty {
    let scalar = |four_state| Ty::Packed(Packed::scalar(signing == Some(SIGNED_KW), four_state));
    let (width, signed, four_state) = match keyword {
        LOGIC_KW | REG_KW => return scalar(true),
        BIT_KW => return scalar(false),
        BYTE_KW => (8, true, false),
        SHORTINT_KW => (16, true, false),
        INT_KW => (32, true, false),
        LONGINT_KW => (64, true, false),
        INTEGER_KW => (32, true, true),
        TIME_KW => (64, false, true),
        REAL_KW | REALTIME_KW => return Ty::REAL,
        SHORTREAL_KW => return Ty::SHORTREAL,
        STRING_KW => return Ty::String,
        _ => return Ty::unknown(Reason::Unmodelled(Construct::Syntax(keyword))),
    };
    let signed = match signing {
        Some(SIGNED_KW) => true,
        Some(UNSIGNED_KW) => false,
        _ => signed,
    };
    Ty::Packed(Packed::vector(width, signed, four_state))
}

/// The part of a value of type `ty` a pattern's `step` takes apart.
fn matched(ty: &Ty, step: &PatternStep) -> Ty {
    match step {
        PatternStep::Tagged(name) | PatternStep::Member(name) => match expr::member(ty, name) {
            Some(member) => member.ty,
            None => types::derived([ty], Reason::Invalid),
        },
        PatternStep::Position(at) => match ty {
            Ty::Packed(Packed {
                shape: Shape::Struct(ty),
                ..
            })
            | Ty::Struct(ty) => match ty.members.get(*at) {
                Some(member) => member.ty.clone(),
                None => Ty::unknown(Reason::Invalid),
            },
            ty => types::derived([ty], Reason::Invalid),
        },
    }
}

/// `ty` as the typedef `name`, at `at`, declares it: a struct or enum the
/// typedef writes takes its name. One a typedef only renames keeps the
/// first, as both name the same type.
fn named(ty: Ty, name: &str, at: SymbolRef) -> Ty {
    let name = Some(name.into());
    let typedef = Some(at);
    match ty {
        Ty::Packed(Packed {
            width,
            signed,
            four_state,
            shape: Shape::Struct(ty),
        }) if ty.typedef.is_none() => Ty::Packed(Packed {
            width,
            signed,
            four_state,
            shape: Shape::Struct(Arc::new(StructTy {
                name,
                typedef,
                ..(*ty).clone()
            })),
        }),
        Ty::Packed(Packed {
            width,
            signed,
            four_state,
            shape: Shape::Enum(ty),
        }) if ty.typedef.is_none() => Ty::Packed(Packed {
            width,
            signed,
            four_state,
            shape: Shape::Enum(Arc::new(EnumTy {
                name,
                typedef,
                ..(*ty).clone()
            })),
        }),
        Ty::Struct(ty) if ty.typedef.is_none() => Ty::Struct(Arc::new(StructTy {
            name,
            typedef,
            ..(*ty).clone()
        })),
        ty => ty,
    }
}

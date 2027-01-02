//! The HIR: one file's declarations, statements and expressions, in arenas.

use std::collections::BTreeMap;
use std::ops::Index;

use astli_syntax::SyntaxKind;
use astli_text::Span;

use crate::value::Literal;

mod children;

pub use children::Node;

/// One file, lowered: its scopes, the symbols declared in them, and the
/// statements and expressions they hold, each addressed by an id.
///
/// It holds no syntax node, so it can be sent across threads and outlive its
/// tree. Its spans are those of the tree it was lowered from, which the
/// session that parsed it resolves.
#[derive(Debug, Clone, Default)]
pub struct Hir {
    pub(crate) scopes: Vec<Scope>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) stmts: Vec<Stmt>,
    pub(crate) exprs: Vec<Expr>,
    pub(crate) binds: Vec<Bind>,
    pub(crate) enums: Vec<Enum>,
    pub(crate) opaques: Vec<Opaque>,
    pub(crate) attributes: BTreeMap<Attributed, Vec<Attribute>>,
    /// How many of `exprs` and of `opaques`, the last of each, stand in an
    /// attribute's value.
    pub(crate) attribute_exprs: usize,
    pub(crate) attribute_opaques: usize,
}

macro_rules! ids {
    ($($(#[$doc:meta])* $id:ident => $field:ident: $ty:ty;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $id(pub(crate) u32);

        impl $id {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }

        impl Index<$id> for Hir {
            type Output = $ty;

            fn index(&self, id: $id) -> &$ty {
                &self.$field[id.index()]
            }
        }
    )*};
}

ids! {
    /// A [`Scope`] of a [`Hir`].
    ScopeId => scopes: Scope;
    /// A [`Symbol`] of a [`Hir`].
    SymbolId => symbols: Symbol;
    /// A [`Stmt`] of a [`Hir`].
    StmtId => stmts: Stmt;
    /// An [`Expr`] of a [`Hir`].
    ExprId => exprs: Expr;
    /// A [`Bind`] of a [`Hir`].
    BindId => binds: Bind;
    /// An [`Enum`] of a [`Hir`].
    EnumId => enums: Enum;
    /// An [`Opaque`] region of a [`Hir`].
    OpaqueId => opaques: Opaque;
}

impl Hir {
    /// The file's top level, which is part of its compilation unit's `$unit`.
    pub fn root(&self) -> ScopeId {
        ScopeId(0)
    }

    pub fn scopes(&self) -> impl Iterator<Item = (ScopeId, &Scope)> {
        (self.scopes.iter().enumerate()).map(|(i, scope)| (ScopeId(i as u32), scope))
    }

    pub fn symbols(&self) -> impl Iterator<Item = (SymbolId, &Symbol)> {
        (self.symbols.iter().enumerate()).map(|(i, symbol)| (SymbolId(i as u32), symbol))
    }

    pub fn stmts(&self) -> impl Iterator<Item = (StmtId, &Stmt)> {
        (self.stmts.iter().enumerate()).map(|(i, stmt)| (StmtId(i as u32), stmt))
    }

    /// Every expression of the file but those an attribute's value holds,
    /// which are no code: only who asks for the value reads them.
    pub fn exprs(&self) -> impl Iterator<Item = (ExprId, &Expr)> {
        let code = self.exprs.len() - self.attribute_exprs;
        (self.exprs[..code].iter().enumerate()).map(|(i, expr)| (ExprId(i as u32), expr))
    }

    /// Every region the file leaves opaque, in the order lowered, but those
    /// in an attribute's value.
    pub fn opaques(&self) -> impl Iterator<Item = (OpaqueId, &Opaque)> {
        let code = self.opaques.len() - self.attribute_opaques;
        (self.opaques[..code].iter().enumerate()).map(|(i, opaque)| (OpaqueId(i as u32), opaque))
    }

    /// The attributes written on `on`, in order. Of two of one name the
    /// last counts.
    pub fn attributes(&self, on: Attributed) -> &[Attribute] {
        self.attributes.get(&on).map_or(&[], Vec::as_slice)
    }

    /// Every type the file writes: each declaration's, each where an
    /// expression may stand, each enum's base, and the members' of each
    /// struct among them.
    pub fn types(&self) -> Vec<&Type> {
        let mut types = Vec::new();
        for (_, symbol) in self.symbols() {
            match &symbol.kind {
                SymbolKind::Typedef(ty)
                | SymbolKind::Port(Port { ty, .. })
                | SymbolKind::Parameter(Parameter { ty, .. })
                | SymbolKind::Net(Data { ty, .. })
                | SymbolKind::Variable(Data { ty, .. })
                | SymbolKind::Subroutine {
                    returns: Some(ty), ..
                }
                | SymbolKind::Coverpoint(Coverpoint { ty: Some(ty), .. }) => types.push(ty),
                SymbolKind::Class(class) => {
                    types.extend(class.extends.iter().map(|(ty, _)| ty));
                    types.extend(&class.implements);
                }
                _ => {}
            }
        }
        for (_, expr) in self.exprs() {
            if let ExprKind::Type(ty) = &expr.kind {
                types.push(ty);
            }
        }
        types.extend(self.enums.iter().map(|it| &it.base));
        let mut at = 0;
        while at < types.len() {
            if let TypeKind::Struct { fields, .. } = &types[at].kind {
                types.extend(fields.iter().map(|field| &field.ty));
            }
            at += 1;
        }
        types
    }

    /// Whether `symbol` is a formal of a `let`.
    pub(crate) fn is_let_formal(&self, symbol: SymbolId) -> bool {
        let owner = self[self[symbol].scope].owner;
        owner.is_some_and(|owner| matches!(self[owner].kind, SymbolKind::Let { .. }))
    }

    /// The array and the method `expr`, what a `with` follows, names:
    /// `a.sum()`, or `a.sum` without parentheses.
    pub(crate) fn method(&self, expr: ExprId) -> Option<(ExprId, &str)> {
        let method = match self[expr].kind {
            ExprKind::Call { callee, .. } => callee,
            _ => expr,
        };
        match &self[method].kind {
            ExprKind::Member { base, name } => Some((*base, &name.text)),
            _ => None,
        }
    }

    /// The size `expr` makes a dynamic array with, `new[n]`, and what it
    /// fills the array from, `new[n](source)`, if it is given one.
    pub fn new_array(&self, expr: ExprId) -> Option<(ExprId, Option<ExprId>)> {
        let (sized, source) = match &self[expr].kind {
            ExprKind::Call { callee, args } => match args.as_slice() {
                [Arg::Positional(Some(source))] => (*callee, Some(*source)),
                _ => return None,
            },
            _ => (expr, None),
        };
        match self[sized].kind {
            ExprKind::Select {
                base,
                index,
                range: None,
            } if matches!(self[base].kind, ExprKind::Keyword(SyntaxKind::NEW_KW)) => {
                Some((index, source))
            }
            _ => None,
        }
    }

    /// What `expr` gives the constructor of the class of what it is given to,
    /// if it is `new` or `new(…)`.
    pub fn constructs(&self, expr: ExprId) -> Option<&[Arg]> {
        let (new, args) = match &self[expr].kind {
            ExprKind::Call { callee, args } => (*callee, &args[..]),
            _ => (expr, &[][..]),
        };
        matches!(self[new].kind, ExprKind::Keyword(SyntaxKind::NEW_KW)).then_some(args)
    }

    /// How each name `opaque` spells is spelled.
    pub fn spelled(&self, opaque: OpaqueId) -> impl Iterator<Item = &str> {
        (self[opaque].names.iter()).map(|&name| match &self[name].kind {
            ExprKind::Loose(text) => &**text,
            _ => unreachable!("an opaque region's names are loose"),
        })
    }

    /// The first region `scope` holds as a member, which may declare
    /// anything there: an `` `include `` not followed comes first, then
    /// the rest in the order written. `None` where none does, though an
    /// opaque statement of the scope's own may.
    pub(crate) fn first_opaque(&self, scope: ScopeId) -> Option<OpaqueId> {
        self[scope].members.iter().find_map(|member| match member {
            Member::Opaque(opaque) => Some(*opaque),
            _ => None,
        })
    }

    /// The nearest scope of `kind` that `scope` is or is inside: the
    /// definition, the class or the generate block around it.
    pub fn enclosing(&self, scope: ScopeId, kind: ScopeKind) -> Option<ScopeId> {
        let mut at = Some(scope);
        while let Some(id) = at {
            if self[id].kind == kind {
                return Some(id);
            }
            at = self[id].parent;
        }
        None
    }

    /// The `if` or `case` that `arm`, an arm's scope, is without a block of
    /// its own.
    pub(crate) fn nested(&self, arm: ScopeId) -> Option<&Member> {
        let arm = &self[arm];
        (arm.kind == ScopeKind::Nested).then(|| &arm.members[0])
    }

    /// The blocks of which `arm`, an arm's scope, builds at most one: itself,
    /// or those of the construct nested in it.
    pub(crate) fn blocks(&self, arm: ScopeId) -> Vec<ScopeId> {
        match self.nested(arm) {
            Some(Member::GenerateIf(arms) | Member::GenerateCase { arms, .. }) => {
                (arms.iter().flat_map(|arm| self.blocks(arm.body))).collect()
            }
            _ => vec![arm],
        }
    }

    /// The name of the interface in `expr`, a type's name: `bus_if` of
    /// `bus_if #(8).mp`, without its modport and its parameters.
    pub(crate) fn interface_name(&self, expr: ExprId) -> ExprId {
        let expr = match self[expr].kind {
            ExprKind::Member { base, .. } => base,
            _ => expr,
        };
        match self[expr].kind {
            ExprKind::Call { callee, .. } => callee,
            _ => expr,
        }
    }
}

/// What an attribute stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attributed {
    /// What a declaration declares, each of them where it declares several,
    /// but not the members of an enum it writes.
    Symbol(SymbolId),
    Stmt(StmtId),
    /// A [`Process`], by its body: `always_ff`'s own attributes, where
    /// [`Attributed::Stmt`] gives those of the statement after it. An
    /// assertion standing among items is both, so has its under both.
    Process(StmtId),
}

/// One attribute of a `(* name = value, … *)`. What it means is its
/// reader's to say.
#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: Name,
    /// `None` where none is written, which stands for `1'b1`.
    /// [`Elaboration::attribute`](crate::Elaboration::attribute) gives its
    /// value.
    pub value: Option<ExprId>,
    /// The scope the names of `value` are looked up in: for a definition,
    /// the one around it.
    pub scope: ScopeId,
}

/// A region names are declared in: a file, a design element, a subroutine, a
/// block.
#[derive(Debug, Clone)]
pub struct Scope {
    pub kind: ScopeKind,
    /// The scope around this one; `None` for the file's.
    pub parent: Option<ScopeId>,
    /// The symbol this scope is the body of: a definition, a subroutine, a
    /// named block.
    pub owner: Option<SymbolId>,
    /// What stands in the scope, in the order written.
    pub members: Vec<Member>,
    /// Whether the scope holds what is not lowered, which may declare
    /// anything: an opaque member, an opaque statement of a block's or a
    /// subroutine's own, or an `` `include `` not followed.
    pub opaque: bool,
    /// Whether a variable of a block or a subroutine in it is `automatic`
    /// where its declaration does not say.
    pub automatic: bool,
    /// What a delay and `$time` count in there.
    pub timescale: Timescale,
}

/// A time unit and a precision, each a power of ten of a second: `1ns` is
/// -9, `100ps` -10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timescale {
    pub unit: i32,
    pub precision: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    File,
    Definition,
    Subroutine,
    /// A generate block, or the arm of a generate `if` or `case` written
    /// without one.
    Generate,
    /// The arm of a generate `if` or `case` that is only another `if` or
    /// `case`, written without a block. It is no scope of the hierarchy: the
    /// blocks of the one inside it are named as the outer one's are.
    Nested,
    /// A procedural `begin` or `fork` block.
    Block,
    /// A loop's header, which may declare its variables: a `for`'s, a
    /// `foreach`'s, a generate loop's `genvar`; or a `with`'s iterator.
    Loop,
    /// A property's or a sequence's formals and local variables; a `let`'s
    /// formals.
    Property,
    /// What a clocking block declares besides its signals: a property, a
    /// sequence.
    Clocking,
    /// A covergroup's formals and `sample`'s arguments; or, within it, its
    /// cover points and crosses.
    Covergroup,
    /// A class's parameters and members, and the methods and constraints
    /// defined outside it.
    Class,
    /// The variables the patterns of a condition declare, `.name` after
    /// `matches`: in scope in the whole condition and what it guards, the
    /// `if`'s first branch, the conditional's first value, the `case`
    /// item's statement.
    Match,
}

/// One thing standing in a scope.
#[derive(Debug, Clone)]
pub enum Member {
    /// A declaration, whose initialiser, type and connections are in the
    /// symbol.
    Declare(SymbolId),
    Import(Import),
    /// A continuous assignment, each of its [`ExprKind::Assign`]s.
    Assign(Vec<ExprId>),
    Process(Process),
    /// A generate `if`, flattened with the `else if`s that follow it: at most
    /// one arm exists once elaborated.
    GenerateIf(Vec<GenerateArm>),
    GenerateCase {
        selector: ExprId,
        /// A `default` arm has no labels.
        arms: Vec<GenerateArm>,
    },
    GenerateFor {
        header: For,
        body: ScopeId,
    },
    /// A generate block standing alone, its label in its owner.
    Generate(ScopeId),
    Bind(BindId),
    /// `defparam`, each of its [`ExprKind::Assign`]s, the hierarchical name
    /// of a parameter on the left.
    Defparam(Vec<ExprId>),
    /// `alias`, the nets it joins into one.
    Alias(Vec<ExprId>),
    /// `default disable iff`, the reset of the assertions that name none.
    DefaultDisable(ExprId),
    /// `default clocking cb;`, naming a clocking block declared apart as the
    /// clock of the assertions that name none.
    DefaultClocking(ExprId),
    /// An elaboration system task, `$fatal`, `$error`, `$warning` or
    /// `$info`, standing among items: its [`Call`](ExprKind::Call), or the
    /// task's name alone where it has no parentheses. It runs wherever the
    /// scope is built.
    ElaborationTask(ExprId),
    Opaque(OpaqueId),
}

/// `bind`: instances it adds at the end of a definition's scope, whose
/// overrides and connections are names there. It is as written: a name
/// alone may be a definition or an instance, which only the design can
/// tell, so what it binds into is the design's to decide.
#[derive(Debug, Clone)]
pub struct Bind {
    /// The name alone, or before `:`; `None` for a path.
    pub target: Option<Name>,
    /// Whether it binds into the instances it chooses, by a path or a list
    /// after `:`, rather than into every instance of `target`.
    pub chosen: bool,
    /// The hierarchical names of the instances it chooses; or the target, a
    /// name alone, which names an instance where no definition is so named.
    pub paths: Vec<ExprId>,
    /// The instances it adds, declared in no scope, though the one holding
    /// the `bind` is their home.
    pub instances: Vec<SymbolId>,
}

/// `import pkg::name;` or `import pkg::*;`, one per name the declaration
/// imports; also `export`.
#[derive(Debug, Clone)]
pub struct Import {
    pub package: Name,
    /// `None` for a wildcard.
    pub item: Option<Name>,
    pub export: bool,
}

/// An `always`, `initial` or `final` block; or an assertion standing among
/// items, concurrent or deferred, which runs as one does, its body the
/// assertion.
#[derive(Debug, Clone)]
pub struct Process {
    /// Its keyword: `ALWAYS_FF_KW`, `ASSERT_KW` and so on.
    pub kind: SyntaxKind,
    pub body: StmtId,
    /// The keyword's span.
    pub span: Span,
    /// From the keyword to the end of the body; the keyword alone when a
    /// macro placed the two apart.
    pub extent: Span,
}

/// One arm of a generate `if` or `case`.
#[derive(Debug, Clone)]
pub struct GenerateArm {
    /// An `if` arm's condition, none for its `else`; a `case` arm's labels,
    /// empty for its `default`.
    pub conditions: Vec<ExprId>,
    pub body: ScopeId,
}

/// A `for` header, procedural or generate.
#[derive(Debug, Clone)]
pub struct For {
    /// Holds the variables the header declares, and is the body's parent.
    pub scope: ScopeId,
    /// The initialisations that assign rather than declare.
    pub init: Vec<ExprId>,
    pub condition: Option<ExprId>,
    pub step: Vec<ExprId>,
}

/// A name, spelled without the `\` and space of an escaped identifier, which
/// are the same name as the plain one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name {
    pub text: Box<str>,
    pub span: Span,
}

/// A declared name.
#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: Name,
    pub kind: SymbolKind,
    /// The scope declaring it; for an instance a `bind` adds, which no
    /// scope declares, the one holding the `bind`.
    pub scope: ScopeId,
}

#[derive(Debug, Clone)]
pub enum SymbolKind {
    /// A module, interface, program, package, checker or UDP, by its
    /// keyword.
    Definition {
        keyword: SyntaxKind,
        scope: ScopeId,
        /// Its ports, in the order of the port list.
        ports: Vec<SymbolId>,
        /// Whether `ports` is all of them, which it is not when the port list
        /// holds something opaque.
        ports_known: bool,
        /// Its parameters, in the order of the parameter port list, its
        /// local ones among them; or the `parameter`s of its body when it
        /// has none.
        parameters: Vec<SymbolId>,
        /// Those of `parameters` an instance or a top may override, in the
        /// order an instance's positional overrides give them values.
        overridable: Vec<SymbolId>,
        /// Whether `parameters` is all of them.
        parameters_known: bool,
        /// Whether it is an `extern` declaration: its ports and parameters
        /// alone, for a body compiled apart, which stands in for it where a
        /// file declares one.
        prototype: bool,
        /// Whether an undeclared name may declare a net, as it may where it is
        /// connected to a port or assigned continuously: false under
        /// `` `default_nettype none ``.
        implicit_nets: bool,
        /// Whether its body holds an encrypted envelope, or one closes it,
        /// whose plaintext may declare, read and drive anything in it.
        encrypted: bool,
    },
    Class(Class),
    Port(Port),
    Parameter(Parameter),
    /// A net: declared with a net type such as `wire`, or a user's nettype.
    Net(Data),
    Variable(Data),
    /// A `genvar`, with its initialiser when a generate loop declares it.
    Genvar(Option<ExprId>),
    Typedef(Type),
    /// A forward typedef, `typedef class c;`, which the declaration it
    /// announces stands in for where its scope has one.
    Forward,
    /// A name an enum declares in the scope around it.
    EnumMember {
        value: Option<ExprId>,
        /// The enum declaring it.
        owner: EnumId,
    },
    Subroutine {
        keyword: SyntaxKind,
        scope: ScopeId,
        /// Its arguments, in order; ports of its scope.
        ports: Vec<SymbolId>,
        /// A function's return type.
        returns: Option<Type>,
        body: Vec<StmtId>,
        /// Whether it is declared without a body: a DPI import or export,
        /// an `extern` or `pure virtual` prototype.
        prototype: bool,
    },
    Instance(Instance),
    /// A named block, generate or procedural. It is declared so that a name
    /// finds it; the member or statement holding the block is what reaches
    /// its scope in a walk.
    Block(ScopeId),
    /// A labelled statement that is not a block, such as an assertion.
    Label(StmtId),
    /// A `property` or a `sequence`, by its keyword: a property over its
    /// formals, which an instance of it substitutes, as a call does
    /// arguments.
    Property {
        keyword: SyntaxKind,
        scope: ScopeId,
        /// Its formals, in order; ports of its scope.
        ports: Vec<SymbolId>,
        spec: PropertySpec,
    },
    /// A constraint of a class: a block of them, each an expression it
    /// reads. `None` for a prototype, or one whose body is not lowered.
    Constraint(Option<StmtId>),
    /// A `let`: an expression over its formals, which a call of it
    /// substitutes.
    Let {
        scope: ScopeId,
        /// Its formals, in order; ports of its scope.
        ports: Vec<SymbolId>,
        expr: ExprId,
    },
    /// A view of the interface declaring it, which a port of the
    /// interface's type may name: what it lists, in order.
    Modport(Vec<ModportItem>),
    Clocking(Clocking),
    Covergroup(Covergroup),
    /// A cover point or a cross, named by its label. Unlabelled, a cover
    /// point of a variable alone is named by it, and any other has no name.
    Coverpoint(Coverpoint),
    /// What a `with` names each element it runs over: `item`, unless the
    /// call names it. It holds the array an array method runs over; `None`
    /// for a cover point's values, and for the name a call gives the
    /// iterator's index method.
    Iterator(Option<ExprId>),
    /// Anything else with a name and a body not lowered: a nettype, a
    /// configuration.
    Other(OpaqueId),
}

/// A class: a type whose objects hold its properties and run its methods,
/// and those of the class it extends.
#[derive(Debug, Clone)]
pub struct Class {
    /// `VIRTUAL_KW` of an abstract class, `INTERFACE_KW` of an interface
    /// class: no object is of either.
    pub qualifier: Option<SyntaxKind>,
    /// Holds its parameters, its members, and those defined outside it.
    pub scope: ScopeId,
    /// Its parameter port list's parameters, in order.
    pub parameters: Vec<SymbolId>,
    /// The class it extends, a name with its parameters, `B #(T)`; and
    /// the arguments `extends B(…)` gives its constructor.
    pub extends: Option<(Type, Vec<Arg>)>,
    /// The interface classes it implements, or, of an interface class, those
    /// it extends past the first.
    pub implements: Vec<Type>,
    /// The keywords written before its members, `rand`, `static`, `virtual`
    /// and so on, each with the member.
    pub qualifiers: Vec<(SymbolId, SyntaxKind)>,
}

impl Class {
    /// Whether `member` is declared with the keyword `kind` before it.
    pub fn is_written(&self, member: SymbolId, kind: SyntaxKind) -> bool {
        self.qualifiers.contains(&(member, kind))
    }
}

/// A covergroup, a type whose instances sample its cover points and crosses
/// on its event, or each time `sample` is called.
#[derive(Debug, Clone)]
pub struct Covergroup {
    /// Holds its formals and `sample`'s arguments.
    pub scope: ScopeId,
    /// Its formals, then `sample`'s arguments; ports of `scope`.
    pub ports: Vec<SymbolId>,
    /// `@(…)`, if written.
    pub event: Option<Timing>,
    /// Holds its cover points and crosses, within `scope`. A cover point's
    /// expression is a name in `scope`, so that its label does not hide the
    /// variable it samples; a cross's, and the bins of either, in `points`,
    /// where a cover point is found by its label.
    pub points: ScopeId,
    pub options: Vec<CoverOption>,
}

#[derive(Debug, Clone)]
pub struct Coverpoint {
    /// `COVERPOINT_KW` or `CROSS_KW`.
    pub keyword: SyntaxKind,
    /// A typed cover point's type.
    pub ty: Option<Type>,
    /// What a cover point samples; the cover points a cross crosses.
    pub exprs: Vec<ExprId>,
    /// `iff (…)`.
    pub iff: Option<ExprId>,
    pub bins: Vec<Bins>,
    pub options: Vec<CoverOption>,
}

/// `bins`, `illegal_bins` or `ignore_bins`, by keyword.
#[derive(Debug, Clone)]
pub struct Bins {
    pub keyword: SyntaxKind,
    pub name: Name,
    /// The number of bins in `[n]`; the values and transitions they count,
    /// or the cover point or the selection of a cross's bins they take; and
    /// how many of those `matches` asks for.
    pub values: Vec<ExprId>,
    /// `with (…)` after the values, keeping each value it holds for.
    pub with: Option<With>,
    /// `iff (…)`.
    pub iff: Option<ExprId>,
}

/// `option.name = value`, or `type_option.name = value`.
#[derive(Debug, Clone)]
pub struct CoverOption {
    /// Whether it is a `type_option`, which all instances share.
    pub shared: bool,
    pub name: Name,
    pub value: ExprId,
}

/// `with (…)`: an expression over each element, which `scope` declares as
/// an [`SymbolKind::Iterator`].
#[derive(Debug, Clone)]
pub struct With {
    pub scope: ScopeId,
    pub expr: ExprId,
}

/// One entry of a modport: a signal its users read or drive, by direction;
/// a clocking block, by `CLOCKING_KW`; or a subroutine they call, by
/// `IMPORT_KW`, or define, by `EXPORT_KW`.
#[derive(Debug, Clone)]
pub struct ModportItem {
    pub direction: SyntaxKind,
    /// The name a user of the modport accesses it by.
    pub name: Name,
    /// What the name stands for: the signal of that name, or the expression
    /// of `.name(expr)`.
    pub value: ExprId,
}

/// The weight of an item of a `dist`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weight {
    /// `:/ w`, which the values of a range share, where `:= w` is the
    /// weight of each.
    pub shared: bool,
    pub value: ExprId,
}

/// A clocking block, which samples its inputs and drives its outputs on its
/// event. A procedure reaches a signal through it as `cb.name`.
#[derive(Debug, Clone)]
pub struct Clocking {
    /// `DEFAULT_KW` or `GLOBAL_KW`, if written.
    pub qualifier: Option<SyntaxKind>,
    pub event: Timing,
    /// Holds what it declares besides its signals.
    pub scope: ScopeId,
    pub signals: Vec<ClockingSignal>,
    /// The skews its items write, `#2`, each for its signals or by default.
    pub skews: Vec<Timing>,
}

/// One signal of a clocking block: `input a`, `output b`, or `inout c`, which
/// is also what `input output` makes it.
#[derive(Debug, Clone)]
pub struct ClockingSignal {
    pub direction: SyntaxKind,
    /// The name a procedure reaches it by, `cb.name`.
    pub name: Name,
    /// What it samples or drives, in the scope around the clocking block:
    /// the signal of that name, or the expression of `name = expr`.
    pub signal: ExprId,
}

/// A port of a definition or an argument of a subroutine.
#[derive(Debug, Clone)]
pub struct Port {
    /// `None` in a non-ANSI port list until the body declares it.
    pub direction: Option<SyntaxKind>,
    /// A net type or `var` written before its type, `var` too for a
    /// non-ANSI port its body declares a variable, or the `const` of a
    /// `const ref`.
    pub keyword: Option<SyntaxKind>,
    pub ty: Type,
    /// A default value, or an ANSI output's initialiser.
    pub default: Option<ExprId>,
}

#[derive(Debug, Clone)]
pub struct Parameter {
    pub kind: ParameterKind,
    /// A `type` parameter, whose value is a type.
    pub is_type: bool,
    pub ty: Type,
    pub value: Option<ExprId>,
}

impl Parameter {
    /// Whether nothing outside may override it.
    pub fn is_local(&self) -> bool {
        self.kind != ParameterKind::Overridable
    }
}

/// How a parameter was declared, which says whether an instance may
/// override it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterKind {
    /// `parameter`, which an instance or a top may override.
    Overridable,
    /// `localparam`, or one a parameter port list continues from a
    /// `localparam`.
    Local,
    /// Written `parameter` but local: in a generate block, a package, or
    /// the body of a design element whose parameter port list, even an
    /// empty one, makes its body's parameters local.
    Demoted,
    /// A `specparam`, local too, which only a specify block and another
    /// `specparam` may use.
    Specparam,
}

/// A net's or a variable's type and initialiser.
#[derive(Debug, Clone)]
pub struct Data {
    /// A net's net type, `wire` or `supply0`; `const` for a variable
    /// written with it, else `var` for one written with that.
    pub keyword: Option<SyntaxKind>,
    /// `automatic` or `static`, for a variable written with one.
    pub lifetime: Option<SyntaxKind>,
    pub ty: Type,
    /// A net's delay, `wire #2 w`.
    pub delay: Option<Timing>,
    /// For a net, a continuous assignment.
    pub init: Option<ExprId>,
}

/// One instance of a module, interface, program, checker or UDP, or of a
/// gate or a switch. An instance of a gate, a switch or a UDP may be left
/// unnamed, and is declared with an empty name, which no name finds.
#[derive(Debug, Clone)]
pub struct Instance {
    /// What is instantiated: a definition's name, or a gate's keyword.
    pub definition: Name,
    /// A gate's or a switch's keyword, `AND_KW` and so on, which names no
    /// definition.
    pub gate: Option<SyntaxKind>,
    /// Parameter overrides, shared by the instances of one instantiation;
    /// a UDP's delay in parentheses, which reads as them.
    pub parameters: Vec<Arg>,
    /// A gate's or a UDP's delay, `#2`.
    pub delay: Option<Timing>,
    /// An instance array's dimensions.
    pub dims: Vec<Dim>,
    pub connections: Vec<Arg>,
    /// From the definition's name to the `)` closing the connections, over
    /// the instances before it in the same instantiation; the name alone
    /// when a macro placed the two apart.
    pub extent: Span,
}

/// An argument of a call, a parameter override or a port connection.
#[derive(Debug, Clone)]
pub enum Arg {
    /// Left empty when nothing is written between two commas.
    Positional(Option<ExprId>),
    /// `.name(value)`, `.name()` leaving it unconnected.
    Named { name: Name, value: Option<ExprId> },
    /// `.name`, connecting the name in scope: `value`, a
    /// [`Name`](ExprKind::Name) spelled as `name`.
    Implicit { name: Name, value: ExprId },
    /// `.*`.
    Wildcard(Span),
}

/// A data type as written. Nothing here is evaluated.
#[derive(Debug, Clone)]
pub struct Type {
    pub kind: TypeKind,
    /// Packed dimensions, and a declarator's unpacked ones after them.
    pub dims: Vec<Dim>,
    /// How many of `dims` are packed: those written with the type.
    pub packed: usize,
}

#[derive(Debug, Clone)]
pub enum TypeKind {
    /// No type written: `input a`, `wire signed [3:0] a`.
    Implicit {
        signing: Option<SyntaxKind>,
    },
    /// A keyword type, `logic` or `int`, with `signed` or `unsigned` if
    /// written.
    Builtin {
        keyword: SyntaxKind,
        signing: Option<SyntaxKind>,
    },
    /// A typedef, class or interface, by a name expression: `t`, `pkg::t`,
    /// `intf.mp`, `C#(8)`.
    Named(ExprId),
    /// An enum, one however many declarators it is written for.
    Enum(EnumId),
    /// A struct or union, by its keyword.
    Struct {
        keyword: SyntaxKind,
        packed: bool,
        /// `signed` or `unsigned`, if written; only a packed one may be.
        signing: Option<SyntaxKind>,
        fields: Vec<Field>,
    },
    /// `type(expr)`.
    TypeOf(ExprId),
    /// A pattern variable's: the type of what `value` holds at `path`.
    Matched {
        value: ExprId,
        path: Vec<PatternStep>,
    },
    /// A `foreach`'s variable: the index type of the dimension `dim` of
    /// `array` it walks, counting from 0, unpacked dimensions before packed
    /// ones.
    Index {
        array: ExprId,
        dim: usize,
    },
    Opaque(OpaqueId),
}

/// An enum as written.
#[derive(Debug, Clone)]
pub struct Enum {
    pub base: Type,
    /// Declared in the scope the enum is written in.
    pub members: Vec<SymbolId>,
    /// The typedef that names it: one whose type it is, with no dimensions
    /// added.
    pub typedef: Option<SymbolId>,
}

/// A step into a value a pattern takes apart.
#[derive(Debug, Clone)]
pub enum PatternStep {
    /// `tagged Member p`: a tagged union's member.
    Tagged(Box<str>),
    /// `'{name: p}`: a struct's member, by name.
    Member(Box<str>),
    /// `'{p, …}`: a struct's member, by position.
    Position(usize),
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: Name,
    pub ty: Type,
    /// The value an unpacked struct's member starts with.
    pub default: Option<ExprId>,
}

/// One dimension, packed or unpacked.
#[derive(Debug, Clone)]
pub enum Dim {
    /// `[hi:lo]`.
    Range(ExprId, ExprId),
    /// `[n]`, `[$]`, or an associative array's `[T]`.
    Single(ExprId),
    /// `[]`.
    Empty,
    /// `[*]`, an associative array indexed by any integral value.
    Wildcard,
}

/// A statement.
#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// A lone `;`.
    Empty,
    /// An assignment, a call, an increment; or a constraint.
    Expr(ExprId),
    /// A constraint by its keyword: `soft x < 4`, `disable soft x`,
    /// `unique {a, b}` or `solve a before b`.
    Constraint {
        keyword: SyntaxKind,
        exprs: Vec<ExprId>,
    },
    /// A `begin` or `fork` block, a `fork`'s with its closing keyword; or
    /// a block of constraints.
    Block {
        scope: ScopeId,
        join: Option<SyntaxKind>,
        stmts: Vec<StmtId>,
    },
    /// Also a constraint's implication, `a -> b`, with no `else`.
    If {
        /// `UNIQUE_KW`, `UNIQUE0_KW` or `PRIORITY_KW`, of the first `if` of
        /// a chain of `else if`s, which speaks for the whole chain.
        qualifier: Option<SyntaxKind>,
        /// The [`ScopeKind::Match`] the condition and `then_branch` stand
        /// in, if the condition's patterns declare a variable.
        matched: Option<ScopeId>,
        condition: ExprId,
        then_branch: Option<StmtId>,
        else_branch: Option<StmtId>,
    },
    Case {
        /// `UNIQUE_KW`, `UNIQUE0_KW` or `PRIORITY_KW`.
        qualifier: Option<SyntaxKind>,
        /// `CASE_KW`, `CASEZ_KW`, `CASEX_KW` or `RANDCASE_KW`.
        keyword: SyntaxKind,
        /// `case … inside`, whose labels are a set as `inside`'s.
        inside: bool,
        /// `case … matches`, whose labels are patterns.
        matches: bool,
        selector: Option<ExprId>,
        items: Vec<CaseItem>,
    },
    For {
        header: For,
        body: Option<StmtId>,
    },
    Foreach {
        /// Holds the loop variables, in the order written, each typed
        /// [`TypeKind::Index`] by the dimension it walks.
        scope: ScopeId,
        array: ExprId,
        body: Option<StmtId>,
    },
    /// `while`, `do … while`, `repeat` or `forever`, by keyword; `forever`
    /// has no condition.
    Loop {
        keyword: SyntaxKind,
        condition: Option<ExprId>,
        body: Option<StmtId>,
    },
    Timed {
        timing: Timing,
        body: Option<StmtId>,
    },
    /// `wait (cond) stmt`, or `wait fork` with neither.
    Wait {
        condition: Option<ExprId>,
        body: Option<StmtId>,
    },
    /// `disable name`, or `disable fork` with none.
    Disable(Option<ExprId>),
    Return(Option<ExprId>),
    Break,
    Continue,
    /// `-> ev` or `->> ev`.
    Trigger(ExprId),
    /// `assign`, `deassign`, `force` or `release`, by keyword.
    ProceduralAssign {
        keyword: SyntaxKind,
        expr: ExprId,
    },
    /// An immediate `assert`, `assume` or `cover`, by keyword.
    Assertion {
        keyword: SyntaxKind,
        condition: ExprId,
        pass: Option<StmtId>,
        fail: Option<StmtId>,
    },
    /// A concurrent `assert`, `assume`, `cover`, `restrict` or `expect`, by
    /// keyword.
    ConcurrentAssertion {
        keyword: SyntaxKind,
        spec: PropertySpec,
        pass: Option<StmtId>,
        fail: Option<StmtId>,
    },
    Opaque(OpaqueId),
}

/// What a concurrent assertion checks, or a property or sequence declares:
/// a property, the clock it is sampled on and the condition that resets it.
#[derive(Debug, Clone)]
pub struct PropertySpec {
    pub clock: Option<Timing>,
    /// `disable iff (…)`.
    pub disable: Option<ExprId>,
    pub property: ExprId,
}

#[derive(Debug, Clone)]
pub struct CaseItem {
    /// The [`ScopeKind::Match`] the labels and `body` stand in, if the
    /// item's pattern declares a variable.
    pub matched: Option<ScopeId>,
    /// Empty for `default`.
    pub labels: Vec<ExprId>,
    pub body: Option<StmtId>,
}

/// An event or delay control.
#[derive(Debug, Clone)]
pub enum Timing {
    /// `#d` or `##n`, by its operator; `#(rise, fall, off)` gives each.
    Delay(SyntaxKind, Vec<ExprId>),
    /// `@(a or posedge b)`, `@ev`.
    Events(Vec<Event>),
    /// `@*` or `@(*)`.
    Star,
    /// `repeat (n) @(…)`.
    Repeat(ExprId, Vec<Event>),
}

#[derive(Debug, Clone)]
pub struct Event {
    /// `POSEDGE_KW`, `NEGEDGE_KW` or `EDGE_KW`.
    pub edge: Option<SyntaxKind>,
    pub expr: ExprId,
    pub iff: Option<ExprId>,
}

/// An expression.
#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Name(Box<str>),
    /// `$bits`, `$display`: a call when it is a [`Call`](ExprKind::Call)'s
    /// callee.
    System(Box<str>),
    /// `this`, `super`, `null`, `$`, `default`, `new`, and a keyword type
    /// written where an expression is, as in `int'(x)`.
    Keyword(SyntaxKind),
    /// A number or a string: as spelled, which is how it is shown, and
    /// what that means.
    Literal {
        text: Box<str>,
        /// Boxed: few expressions are literals, and [`Bits`](crate::Bits) is wide.
        value: Box<Literal>,
        /// The width written before its `'`, as `8` in `8'hFF`, whether or
        /// not the digits after it are well formed; `None` if none is.
        size: Option<u32>,
    },
    /// A time, as spelled, and its value in the time unit where it is
    /// written, rounded to the precision there; `None` if malformed.
    Time {
        text: Box<str>,
        value: Option<f64>,
    },
    /// By its operator's kind; `++` and `--` write their operand, and
    /// `new` copies the object it holds.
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
        /// The [`ScopeKind::Match`] the condition and `then_value` stand in,
        /// if the condition's patterns declare a variable.
        matched: Option<ScopeId>,
        condition: ExprId,
        then_value: ExprId,
        else_value: ExprId,
    },
    /// `a[i]`, or `a[hi:lo]`, `a[i+:w]`, `a[i-:w]` by the operator.
    Select {
        base: ExprId,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    },
    /// `a.b`: a member, or the next step of a hierarchical name.
    Member {
        base: ExprId,
        name: Name,
    },
    /// `a::b`.
    Scoped {
        base: ExprId,
        name: Name,
    },
    Call {
        callee: ExprId,
        args: Vec<Arg>,
    },
    Concat(Vec<ExprId>),
    Replication {
        count: ExprId,
        concat: ExprId,
    },
    Stream {
        op: SyntaxKind,
        slice: Option<ExprId>,
        concat: ExprId,
    },
    /// `'{…}`, or `T'{…}` with its type.
    Pattern {
        ty: Option<ExprId>,
        items: Vec<PatternItem>,
    },
    /// `T'(x)`, where `T` is a type, a width or a signing.
    Cast {
        ty: ExprId,
        operand: ExprId,
    },
    /// `x inside {…}`: each value, or a [`Range`](ExprKind::Range).
    Inside {
        expr: ExprId,
        set: Vec<ExprId>,
    },
    /// `[lo:hi]` in the set of `inside` or `case … inside`, or by its
    /// operator `[a +/- d]` and `[a +%- d]`; a bound `$` is
    /// `Keyword(DOLLAR)`.
    Range {
        op: SyntaxKind,
        lo: ExprId,
        hi: ExprId,
    },
    /// An assignment: in a statement, a continuous assignment, or used as a
    /// value. `<=` is a nonblocking one.
    Assign {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
        timing: Option<Timing>,
    },
    /// `a.sum() with (item * 2)`, an array method's expression for each
    /// element; or `cp with (item > 2)`, a cover point's values a bin
    /// keeps.
    With {
        /// The call or the cover point.
        base: ExprId,
        with: With,
    },
    /// `std::randomize(x) with {…}`: a call, and the constraints it solves
    /// under, a block of them. `obj.randomize() with (x) {…}` names the
    /// only members of `obj` its constraints may use: `only` is `x`.
    Constrained {
        call: ExprId,
        only: Option<Vec<Name>>,
        constraints: StmtId,
    },
    /// `x dist {…}`: each value and range, and the weight of each.
    Dist {
        expr: ExprId,
        set: Vec<ExprId>,
        weights: Vec<Option<Weight>>,
    },
    /// `binsof(cp.b) intersect {…}`: in a cross, the bins of a cover point,
    /// or one bin of it, whose values meet each value and each `[lo:hi]`'s
    /// two bounds.
    Binsof {
        bins: ExprId,
        intersect: Vec<ExprId>,
    },
    /// `tagged Member value`.
    Tagged {
        member: Name,
        value: Option<ExprId>,
    },
    /// `.name` in a pattern, which declares the variable and assigns it
    /// what it matches; `None` for `.*`, which matches anything.
    Bind(Option<SymbolId>),
    /// A data type where an expression may stand: an argument, a parameter
    /// value.
    Type(Box<Type>),
    /// A sequence or a property an operator builds. An expression is a
    /// sequence too, so one stands alone where a property may.
    Property(Property),
    Opaque(OpaqueId),
    /// A name an [`Opaque`] region spells, which may be a use of anything
    /// by that name: what it refers to is known, how it is used not.
    Loose(Box<str>),
}

impl ExprKind {
    /// Whether it is an unbased unsized literal, `'0`, `'1`, `'x` or `'z`,
    /// which is as wide as its context.
    pub fn is_fill(&self) -> bool {
        matches!(self, ExprKind::Literal { value, .. } if matches!(**value, Literal::Fill(_)))
    }

    /// Whether it is a string literal.
    pub fn is_string(&self) -> bool {
        matches!(self, ExprKind::Literal { value, .. } if matches!(**value, Literal::String(_)))
    }
}

/// A sequence or a property an operator builds, which has no value: what it
/// matches is not evaluated.
#[derive(Debug, Clone)]
pub enum Property {
    /// `a |-> b`, `a and b`, `a throughout b`, by its operator.
    Binary {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    },
    /// `not p`, `always [2:$] p`, `accept_on (c) p`, by its operator, with
    /// the range or the condition it takes.
    Unary {
        op: SyntaxKind,
        bounds: Option<Bounds>,
        condition: Option<ExprId>,
        operand: ExprId,
    },
    /// `a ##[1:3] b`, or `##1 b`, which starts with the delay. `##[*]` and
    /// `##[+]` have no bounds, and `STAR` or `PLUS` for `op`.
    Delay {
        lhs: Option<ExprId>,
        op: Option<SyntaxKind>,
        bounds: Option<Bounds>,
        rhs: ExprId,
    },
    /// `s [*2]`, `s [->1:3]`, by the operator after `[`.
    Repetition {
        op: SyntaxKind,
        operand: ExprId,
        bounds: Option<Bounds>,
    },
    /// `(s, x = a, n++)`: a sequence, and what each of its matches assigns.
    Match {
        sequence: ExprId,
        items: Vec<ExprId>,
    },
    If {
        condition: ExprId,
        then_branch: ExprId,
        else_branch: Option<ExprId>,
    },
    /// `case (v) 0, 1: p; default: q; endcase`.
    Case {
        selector: ExprId,
        arms: Vec<PropertyArm>,
    },
    /// `@(posedge clk) p`.
    Clocked { clock: Timing, property: ExprId },
}

/// One arm of a property `case`.
#[derive(Debug, Clone)]
pub struct PropertyArm {
    /// Empty for `default`.
    pub labels: Vec<ExprId>,
    pub property: ExprId,
}

/// How many cycles a delay waits, or how often a repetition repeats: `[2]`,
/// `[1:3]`, or `[1:$]`, its `$` a [`ExprKind::Keyword`]. Where `[*]` or
/// `[+]` stands for a range, there are none.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub low: ExprId,
    pub high: Option<ExprId>,
}

#[derive(Debug, Clone)]
pub struct PatternItem {
    /// A member name, index, type or `default`; `None` for a positional
    /// item. A member name resolves to nothing in scope.
    pub key: Option<ExprId>,
    pub value: ExprId,
}

/// A region not lowered: a `VERBATIM`, a construct not modelled yet, or,
/// with no names, an `` `include `` not followed. What it means is unknown,
/// so each name it spells may be a use of anything by that name, and an
/// analysis must not conclude from its absence.
#[derive(Debug, Clone)]
pub struct Opaque {
    /// Each a [`Loose`](ExprKind::Loose) name.
    pub names: Vec<ExprId>,
    /// What it stands for, from its first token to its last; for an
    /// `` `include ``, the directive.
    pub span: Span,
    pub construct: Construct,
    /// The scope it stands in.
    pub scope: ScopeId,
    pub holds: Holds,
}

/// What an [`Opaque`] region holds, which says whether it is code sema
/// leaves unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// Code sema does not lower, which may mean anything.
    Code,
    /// Text the parser kept as written, or a macro call the expansion could
    /// not expand, which the parser's or the expansion's own diagnostic
    /// explains.
    Unparsed,
    /// Nothing: a type the tree does not spell, as a cross's
    /// `CrossValType`, what is missing in `()`, or what an `` `include ``
    /// not followed would hold.
    Nothing,
}

/// What an opaque region stands for, or what sema does not model where it
/// reads it: syntax of a kind it does not lower there, or a construct it
/// names because the kind alone would not say. [`Display`](std::fmt::Display)
/// gives each a short name, which stays as long as the construct does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Construct {
    /// Syntax of this kind, as the parser has it: named by the kind, its
    /// words in lower case and a `_DECL` dropped, `nettype` or `config`.
    Syntax(SyntaxKind),
    /// An `` `include `` the expansion did not find, which may declare
    /// anything in its scope.
    Include,
    /// A port of a list of port names that is an expression rather than a
    /// name: `.p({y, z})`, `.q()`, `{a, b}`.
    PortExpression,
    /// A subroutine of an interface defined in the module that uses it,
    /// `task bus.put()`.
    InterfaceMethod,
    /// `CrossValType` and `CrossQueueType`, the types a cross declares for
    /// the functions in its body.
    CrossType,
    /// A covergroup that `extends` one a base class declares.
    CovergroupExtends,
    /// `@@(begin f)`: a covergroup sampled as a method starts or ends.
    MethodEvent,
    /// A list of values a macro writes where a `bins` or a modport
    /// expects `{…}`.
    MacroList,
    /// An associative array's value: a pattern for one, and a constant
    /// function that declares one, which sema does not evaluate.
    AssociativeArray,
    /// A generic interface port, `interface bus`, that nothing is connected
    /// to, as only its connection says which interface it is.
    Interface,
    /// A union: a pattern for one, which sema does not evaluate, and an
    /// unpacked one, which holds no constant value.
    Union,
    /// A system function sema does not evaluate.
    SystemFunction,
    /// A method of an object, a string or an array that sema does not
    /// evaluate.
    Method,
    /// A `$sformatf` specifier sema does not write: `%m`, `%t`, `%g`, and
    /// those of raw bits, strengths and patterns.
    FormatSpecifier,
    /// A streaming concatenation, `{<< 8 {a}}`, given to an unpacked array,
    /// a struct or a string, which sema does not fill from its bits.
    Stream,
    /// A tagged union's member, `tagged Valid 5`.
    Tagged,
    /// A tolerance range of an `inside` set, `[8 +/- 2]`.
    ToleranceRange,
    /// A statement a constant function runs that sema does not: a
    /// `randcase`, a `case … matches`, a `fork`, a wait, an assignment it
    /// cannot place.
    Statement,
}

impl std::fmt::Display for Construct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Construct::Syntax(kind) => {
                let kind = format!("{kind:?}").to_lowercase();
                let kind = kind.strip_suffix("_decl").unwrap_or(&kind);
                return f.write_str(&kind.replace('_', " "));
            }
            Construct::Include => "include",
            Construct::PortExpression => "port expression",
            Construct::InterfaceMethod => "interface method",
            Construct::CrossType => "cross type",
            Construct::CovergroupExtends => "covergroup extends",
            Construct::MethodEvent => "method event",
            Construct::MacroList => "macro list",
            Construct::AssociativeArray => "associative array",
            Construct::Interface => "interface type",
            Construct::Union => "union",
            Construct::SystemFunction => "system function",
            Construct::Method => "method",
            Construct::FormatSpecifier => "format specifier",
            Construct::Stream => "streaming concatenation",
            Construct::Tagged => "tagged union",
            Construct::ToleranceRange => "tolerance range",
            Construct::Statement => "statement",
        };
        f.write_str(name)
    }
}

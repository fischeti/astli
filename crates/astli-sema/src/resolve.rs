//! Name resolution: what each name a file uses refers to.
//!
//! A name is looked for in its scope and then each around it, up to the
//! file's: first what the scope declares, then the nets it declares
//! implicitly, then what it imports by name, then what it imports by
//! wildcard. In a class, what it inherits comes after what it declares;
//! where a class it extends is not known, the name may be one, so a name
//! nothing declares is unknown, but one declared around the class is found
//! there. Where a design's files are one compilation unit, what the files
//! before it declare and import at their top level is seen as the file's own
//! is. Past the file, a name may be a module, interface or program of the
//! design. `pkg::name` is looked for in the package alone, and what the
//! package exports; `C::name`, `this.name` and `super.name` in the class and
//! what it inherits, the randomized object's class in a `randomize() with`.
//!
//! A name a port's connection or a continuous assignment's target uses,
//! where nothing in or around its scope declares it above, declares a net
//! of its scope there. Which names do depends on what other files declare,
//! so the net is a symbol of the file's [`Names`] rather than of its HIR,
//! numbered after the HIR's own.
//!
//! A name declared in a scope is declared from where its declaration
//! stands, or a forward typedef of it, to the end of the scope; a name
//! used above its declaration is looked for around the scope, and refers
//! to the declaration below only if nothing else does. A subroutine, a
//! property or a sequence, a block's name, a cover point and an instance
//! are declared in the whole of their scope, and so is everything for a
//! name called, or the head of `a.b`, and for what a class's methods,
//! constraints and covergroups use.
//!
//! Only the head of `a.b.c` is resolved: what `b` is depends on `a`'s type,
//! or on the instance tree, which elaboration builds.

use astli_syntax::SyntaxKind::{
    COVERPOINT_KW, EXPORT_KW, INTERFACE_KW, LOCAL_KW, PACKAGE_KW, SUPER_KW, THIS_KW,
};
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bind;
use crate::design::{BindTarget, Design, FileId, Filter, SymbolRef};
use crate::hir::*;
use crate::unknown::{Reason, Unknown};

/// What a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// A declaration, in this file or another, or a net a name declares by
    /// its use.
    Declared(SymbolRef),
    /// Maybe declared where sema cannot see: in a region not lowered, in a
    /// package no file declares or two do, up the instance tree. The reason
    /// says which, where sema can tell.
    Unknown(Unknown),
    /// Declared nowhere it could be: where it was looked for says what is
    /// missing.
    Undeclared(Searched),
}

impl Resolution {
    /// Unknown, for no closer reason than that.
    pub(crate) const UNRESOLVED: Resolution = Resolution::Unknown(Unknown::new(Reason::Unresolved));

    pub(crate) fn unknown(reason: Reason) -> Resolution {
        Resolution::Unknown(reason.into())
    }
}

/// Where a name declared nowhere was looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Searched {
    /// The scopes around it, what they import, and the definitions.
    Scopes,
    /// A package's members: of the package before `::`, `std` among them,
    /// or of `$unit`.
    Package,
    /// A class's members, declared or inherited: of the class before `::`,
    /// of the one a handle holds, or of the one `this` or `super` is in.
    Class(SymbolRef),
    /// An interface's members, the interface named: through an instance
    /// of it, an interface port or a virtual interface.
    Interface(SymbolRef),
}

/// What the names one file uses refer to.
#[derive(Debug, Clone)]
pub struct Names {
    exprs: Vec<Option<Resolution>>,
    /// Each `a.b` that resolves through a generate block sharing its name
    /// with the other arms of its construct, and what it names in those.
    arms: FxHashMap<ExprId, Box<[SymbolRef]>>,
    loose: Vec<ExprId>,
    /// What each port of a `.*` connects, by where the `.*` is written:
    /// each port the instance does not connect otherwise, and what its
    /// name means where the instance stands.
    wildcards: FxHashMap<Span, Vec<(SymbolRef, Resolution)>>,
    /// Where each name used above its declaration is written, and the
    /// declaration.
    early: Vec<(Span, SymbolId)>,
    /// Each `a.b` left unresolved, a struct's member or a method of a value,
    /// and the scope it stands in, whose body its type is found in.
    members: Vec<(ExprId, ScopeId)>,
    /// Each `a.b` whose `a` a modport may restrict, and the scope it stands
    /// in.
    ported: Vec<(ExprId, ScopeId)>,
    /// Each declaration of a name its scope has declared implicitly above
    /// it, and that first use.
    redeclared: Vec<(SymbolId, ExprId)>,
    /// Each name two wildcard imports of one scope provide different
    /// declarations of, and the packages of the first two, as the imports
    /// spell them.
    ambiguous: Vec<(ExprId, [Name; 2])>,
    /// Each name a `bind` writes that its target declares nowhere, left
    /// unknown because the target may declare it implicitly, and the file
    /// of the target.
    bound: Vec<(ExprId, FileId)>,
    /// The nets names declare by their use, each named by its first; the
    /// first is numbered `first_implicit`, after the HIR's symbols.
    implicit: Vec<Symbol>,
    first_implicit: u32,
    /// Each name of a class with parameters that stands in the class.
    own_classes: FxHashSet<ExprId>,
}

impl Names {
    /// What `expr` refers to, if it is a name, loose or not, a `pkg::name`,
    /// or a member `a.b` of an instance, a generate block or an interface
    /// port; `None` for any other expression, and for a struct's member.
    pub fn expr(&self, expr: ExprId) -> Option<Resolution> {
        self.exprs.get(expr.index()).copied().flatten()
    }

    /// Why `expr`, a name whose resolution is unknown, is: the region left
    /// opaque that may declare it, or the package two files declare that
    /// may. `Unresolved` where nothing closer is known.
    pub(crate) fn hidden(&self, expr: ExprId) -> Reason {
        match self.expr(expr) {
            Some(Resolution::Unknown(why)) => why.reason(),
            _ => Reason::Unresolved,
        }
    }

    /// What `expr`, a member `a.b`, names in each other arm of a generate
    /// construct whose arms share the name of a block on its path, besides
    /// what [`Names::expr`] gives, the member of the first arm. Whichever
    /// arm is built is the one it reaches.
    pub fn arms(&self, expr: ExprId) -> &[SymbolRef] {
        self.arms.get(&expr).map_or(&[], |it| &**it)
    }

    /// The names opaque regions spell, each [`Loose`](ExprKind::Loose):
    /// `expr` says what each refers to, never [`Resolution::Undeclared`]
    /// since what it is is not known.
    pub fn loose(&self) -> &[ExprId] {
        &self.loose
    }

    /// The names used above their declaration where nothing declares them
    /// before: where each is written, and the declaration below it.
    pub(crate) fn early(&self) -> &[(Span, SymbolId)] {
        &self.early
    }

    /// What the `.*` written at `at` connects to each port left to it.
    pub fn wildcard(&self, at: Span) -> &[(SymbolRef, Resolution)] {
        self.wildcards.get(&at).map_or(&[], Vec::as_slice)
    }

    /// Each `a.b` that names no symbol, and the scope it stands in.
    pub(crate) fn members(&self) -> &[(ExprId, ScopeId)] {
        &self.members
    }

    /// Each `a.b` whose `a` a modport may restrict, and the scope it stands
    /// in: a port, or a variable whose type names a modport, or an element
    /// of an array of either.
    pub(crate) fn ported(&self) -> &[(ExprId, ScopeId)] {
        &self.ported
    }

    /// Each declaration of a name its scope has declared implicitly, as a
    /// net, by a use above it; and that use.
    pub(crate) fn redeclared(&self) -> &[(SymbolId, ExprId)] {
        &self.redeclared
    }

    /// Each name two wildcard imports provide different declarations of,
    /// and the packages of the two imports.
    pub(crate) fn ambiguous(&self) -> &[(ExprId, [Name; 2])] {
        &self.ambiguous
    }

    /// Each name of a `bind` that its target declares nowhere, and the file
    /// of the target, whose implicit nets it may be.
    pub(crate) fn bound(&self) -> &[(ExprId, FileId)] {
        &self.bound
    }

    /// Whether `expr` names a class with parameters from inside it.
    pub(crate) fn is_own_class(&self, expr: ExprId) -> bool {
        self.own_classes.contains(&expr)
    }

    /// The nets names of the file declare by their use, each a symbol of
    /// its scope named by the first.
    pub fn implicit(&self) -> impl Iterator<Item = (SymbolId, &Symbol)> {
        (self.implicit.iter().enumerate())
            .map(|(i, symbol)| (SymbolId(self.first_implicit + i as u32), symbol))
    }

    /// The net `symbol` is, if a name of the file declares it by its use.
    pub(crate) fn implicit_net(&self, symbol: SymbolId) -> Option<&Symbol> {
        let at = symbol.0.checked_sub(self.first_implicit)?;
        self.implicit.get(at as usize)
    }
}

/// Names from the `std` package, which every scope imports.
pub(crate) const STD: &[&str] = &[
    "process",
    "semaphore",
    "mailbox",
    "randomize",
    "weak_reference",
];

/// The methods every class has without declaring them.
pub(crate) const CLASS_METHODS: &[&str] = &[
    "new",
    "randomize",
    "srandom",
    "get_randstate",
    "set_randstate",
    "rand_mode",
    "constraint_mode",
    "pre_randomize",
    "post_randomize",
];

/// The object an object's `randomize` randomizes, whose members its
/// arguments and constraints name.
#[derive(Clone, Copy)]
pub(crate) struct Object<'d> {
    /// The scope the call stands in, whose names come after the object's
    /// members.
    pub call: ScopeId,
    /// The object's class, `None` where it is not known.
    pub class: Option<SymbolRef>,
    /// `with (x)`, the only names that may be the object's members; `None`
    /// where any may be.
    pub only: Option<&'d [Name]>,
}

/// Where the names the walk meets are looked up.
#[derive(Clone, Copy)]
enum Within {
    /// Where they are written.
    Written,
    /// The scope of the definition an instance is bound into, whose names
    /// the instance's overrides and connections are.
    Target(FileId, ScopeId),
    /// Nowhere, for an instance bound into a definition no file declares:
    /// each name is unknown.
    Unknown,
}

/// Where an expression stands, which decides what its name may be when it
/// is declared nowhere in sight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Value,
    /// The head of `a.b`, which may be a name up the instance tree.
    Head,
    /// A task or function called, which may be one up the instance tree.
    Callee,
    /// An assignment pattern's key, which may be a struct member.
    Key,
}

pub(crate) struct Resolver<'d> {
    design: &'d Design,
    file: FileId,
    hir: &'d Hir,
    /// The nets each scope declares implicitly, by their name, and the
    /// first use of each.
    implicit: FxHashMap<ScopeId, FxHashMap<Box<str>, (SymbolId, ExprId)>>,
    /// Whether the expressions walked are written as the value of a port
    /// connection, and not the shorthand `.name`.
    connected: bool,
    /// Where the names the walk meets are looked up: a bound instance's in
    /// its target.
    within: Within,
    /// While resolving an object's `randomize() with {…}` or the arguments
    /// of its `randomize(…)`, where the object's members are looked up.
    object: Option<Object<'d>>,
    /// For each symbol, the member of its scope from which its name is
    /// declared: its own, or a forward typedef's above it.
    since: Vec<u32>,
    /// For each scope among its members, the member the walk is at, below
    /// which nothing is declared yet; `None` for one the walk is not among
    /// the members of, where everything is.
    reached: Vec<Option<u32>>,
    names: Names,
}

/// Whether the definition around `scope` lets a net be declared implicitly.
fn allows_implicit(hir: &Hir, scope: ScopeId) -> bool {
    let definition = hir.enclosing(scope, ScopeKind::Definition);
    match definition
        .and_then(|it| hir[it].owner)
        .map(|it| &hir[it].kind)
    {
        Some(SymbolKind::Definition { implicit_nets, .. }) => *implicit_nets,
        _ => true,
    }
}

impl<'d> Resolver<'d> {
    pub(crate) fn new(design: &'d Design, file: FileId) -> Resolver<'d> {
        let hir = &design[file];
        let mut since = vec![0; hir.symbols.len()];
        for (_, scope) in hir.scopes() {
            let mut first = FxHashMap::default();
            for (at, member) in scope.members.iter().enumerate() {
                if let Member::Declare(symbol) = member {
                    let name = &*hir[*symbol].name.text;
                    since[symbol.index()] = *first.entry(name).or_insert(at as u32);
                }
            }
        }
        Resolver {
            design,
            file,
            hir,
            implicit: FxHashMap::default(),
            connected: false,
            within: Within::Written,
            object: None,
            since,
            reached: vec![None; hir.scopes.len()],
            names: Names {
                exprs: vec![None; hir.exprs.len()],
                arms: FxHashMap::default(),
                loose: Vec::new(),
                wildcards: FxHashMap::default(),
                early: Vec::new(),
                members: Vec::new(),
                ported: Vec::new(),
                redeclared: Vec::new(),
                ambiguous: Vec::new(),
                bound: Vec::new(),
                implicit: Vec::new(),
                first_implicit: hir.symbols.len() as u32,
                own_classes: FxHashSet::default(),
            },
        }
    }

    pub(crate) fn run(mut self) -> Names {
        self.implicit_nets(self.hir.root());
        self.scope(self.hir.root());
        self.attributes();
        self.names
    }

    /// Resolves the names of attributes' values, with none of what `check`
    /// and the lints are told of the names of code.
    fn attributes(&mut self) {
        let hir = self.hir;
        let (loose, members) = (self.names.loose.len(), self.names.members.len());
        let (ported, ambiguous) = (self.names.ported.len(), self.names.ambiguous.len());
        for attribute in hir.attributes.values().flatten() {
            self.value(attribute.scope, attribute.value);
        }
        self.names.loose.truncate(loose);
        self.names.members.truncate(members);
        self.names.ported.truncate(ported);
        self.names.ambiguous.truncate(ambiguous);
    }

    // ---------------------------------------------------------------- lookup

    fn here(&self, symbol: SymbolId) -> Resolution {
        Resolution::Declared(SymbolRef {
            file: self.file,
            symbol,
        })
    }

    /// What `name`, used anywhere in `scope`, refers to.
    fn lookup(&self, scope: ScopeId, name: &str) -> Resolution {
        self.find(scope, name, false).0
    }

    /// What `name` refers to in `scope`: used where the walk is if
    /// `ordered`, so that what a scope declares below the use comes after
    /// what is declared around the scope. Where that is what it refers to,
    /// as nothing else declares it, nor may, it is also given back.
    fn find(&self, scope: ScopeId, name: &str, ordered: bool) -> (Resolution, Option<SymbolId>) {
        match self.within {
            Within::Written => {}
            // What the target does not declare may be a net it declares
            // implicitly, so it is unknown rather than undeclared.
            Within::Target(file, scope) => {
                let found = match self.in_target(file, scope, name) {
                    Resolution::Undeclared(_) => Resolution::UNRESOLVED,
                    found => found,
                };
                return (found, None);
            }
            Within::Unknown => return (Resolution::UNRESOLVED, None),
        }
        let declared = |scope, symbol| self.declared_yet(scope, symbol);
        let filter = Filter {
            declared: ordered.then_some(&declared as &dyn Fn(ScopeId, SymbolId) -> bool),
            object: self.object,
            ..Filter::default()
        };
        let found = self.design.lookup(self.file, scope, name, filter);
        if let Resolution::Declared(_) = found {
            return (found, None);
        }
        // A net is declared implicitly only where nothing in or around its
        // scope declares the name, nor may, so a use in that scope or one
        // inside it that finds no declaration refers to it.
        let mut at = Some(scope);
        while let Some(scope) = at {
            if let Some(&(net, _)) = self.implicit.get(&scope).and_then(|nets| nets.get(name)) {
                return (self.here(net), None);
            }
            at = self.hir[scope].parent;
        }
        match (found, ordered.then(|| self.below(scope, name)).flatten()) {
            (Resolution::Undeclared(_), Some(symbol)) => (self.here(symbol), Some(symbol)),
            // What sema cannot see may declare it above, but whether it
            // does is not known, and the declaration below is what the
            // name most likely means.
            (Resolution::Unknown(_), Some(symbol)) => (self.here(symbol), None),
            (found, _) => (found, None),
        }
    }

    /// What `name`, written in a `bind`, refers to in its target, the
    /// definition of `file` whose scope is `scope`.
    fn in_target(&self, file: FileId, scope: ScopeId, name: &str) -> Resolution {
        let filter = Filter {
            bound: true,
            ..Filter::default()
        };
        self.design.lookup(file, scope, name, filter)
    }

    /// The innermost declaration of `name` in `scope` or around it that
    /// stands below where the walk is.
    fn below(&self, scope: ScopeId, name: &str) -> Option<SymbolId> {
        let mut at = Some(scope);
        while let Some(scope) = at {
            if let Some(symbol) = self.design.declared(self.file, scope, name)
                && !self.declared_yet(scope, symbol)
            {
                return Some(symbol);
            }
            at = self.hir[scope].parent;
        }
        None
    }

    /// Whether `symbol`, which `scope` declares, is declared where the walk
    /// is in `scope`.
    fn declared_yet(&self, scope: ScopeId, symbol: SymbolId) -> bool {
        let Some(at) = self.reached[scope.index()] else {
            return true;
        };
        let anywhere = matches!(
            self.hir[symbol].kind,
            SymbolKind::Subroutine { .. }
                | SymbolKind::Property { .. }
                | SymbolKind::Block(_)
                | SymbolKind::Label(_)
                | SymbolKind::Coverpoint(_)
                | SymbolKind::Instance(_)
        );
        anywhere || self.since[symbol.index()] <= at
    }

    /// Whether `member` of `scope` is a method, a constraint or a
    /// covergroup its class declares, and defines inside it.
    fn class_body(&self, scope: ScopeId, member: &Member) -> bool {
        let &Member::Declare(symbol) = member else {
            return false;
        };
        self.hir[scope].kind == ScopeKind::Class
            && matches!(
                self.hir[symbol].kind,
                SymbolKind::Subroutine { .. }
                    | SymbolKind::Constraint(_)
                    | SymbolKind::Covergroup(_)
            )
            && !self.defined_outside(scope, member)
    }

    /// Whether `member` of `scope` is a method or a constraint defined
    /// outside its class, `C::f`, which the class declares first by its
    /// prototype.
    fn defined_outside(&self, scope: ScopeId, member: &Member) -> bool {
        let &Member::Declare(symbol) = member else {
            return false;
        };
        self.hir[scope].kind == ScopeKind::Class
            && matches!(
                self.hir[symbol].kind,
                SymbolKind::Subroutine { .. } | SymbolKind::Constraint(_)
            )
            && self
                .design
                .declared(self.file, scope, &self.hir[symbol].name.text)
                != Some(symbol)
    }

    /// The class whose scope `scope` is, if it is one.
    fn class(&self, scope: ScopeId) -> Option<SymbolRef> {
        let owner = self.hir[scope].owner?;
        (self.hir[scope].kind == ScopeKind::Class).then_some(SymbolRef {
            file: self.file,
            symbol: owner,
        })
    }

    /// `this.name` or `super.name`, `base` the keyword, used in `scope`:
    /// a member of the class around it, or one it inherits. In an object's
    /// `randomize() with {…}`, the class is the object's.
    fn this(&self, scope: ScopeId, base: ExprId, name: &str) -> Resolution {
        let class = match self.object {
            Some(object) => object.class,
            None => (self.hir.enclosing(scope, ScopeKind::Class)).and_then(|it| self.class(it)),
        };
        let Some(class) = class else {
            return Resolution::UNRESOLVED;
        };
        let found = match self.hir[base].kind {
            ExprKind::Keyword(SUPER_KW) => self.design.inherited(class, name),
            _ => self.design.class_member(class, name),
        };
        match found {
            Resolution::Undeclared(_) if CLASS_METHODS.contains(&name) => Resolution::UNRESOLVED,
            found => found,
        }
    }

    /// Records `expr`, the name `name` used in `scope`, if it found `found`
    /// through a wildcard import, and another wildcard import of the same
    /// scope standing above the use provides another declaration of it. A
    /// package no file declares, or two do, may provide anything, so an
    /// import of one keeps the use silent.
    fn ambiguous(&mut self, scope: ScopeId, expr: ExprId, name: &str, found: Resolution) {
        let Resolution::Declared(found) = found else {
            return;
        };
        let design = self.design;
        // Only a package's member is imported, and an implicit net of this
        // file is not the design's to look up until its names are resolved.
        if design.is_implicit(found) {
            return;
        }
        let home = design.symbol(found).scope;
        let package = design[found.file][home]
            .owner
            .map(|it| &design[found.file][it].kind);
        if !matches!(
            package,
            Some(SymbolKind::Definition {
                keyword: PACKAGE_KW,
                ..
            })
        ) || !matches!(self.within, Within::Written)
            || self.object.is_some()
        {
            return;
        }
        let hir = self.hir;
        let mut at = Some(scope);
        while let Some(scope) = at {
            if let Some(symbol) = design.declared(self.file, scope, name)
                && self.declared_yet(scope, symbol)
            {
                return;
            }
            let members = &hir[scope].members;
            let above = self.reached[scope.index()].map_or(members.len(), |it| it as usize);
            let imports = members[..above].iter().filter_map(|member| match member {
                Member::Import(import) if !import.export => Some(import),
                _ => None,
            });
            let mut providing: Vec<(&Import, SymbolRef)> = Vec::new();
            for import in imports {
                match &import.item {
                    Some(item) if &*item.text == name => return,
                    Some(_) => continue,
                    None => {}
                }
                if design.is_ambiguous(&import.package.text) {
                    return;
                }
                match design.member_of(&import.package.text, name, 0) {
                    Resolution::Declared(at) => providing.push((import, at)),
                    Resolution::Unknown(_) => return,
                    _ => {}
                }
            }
            if let Some(&(first, declared)) = providing.first() {
                if let Some(&(second, _)) = providing.iter().find(|(_, it)| *it != declared) {
                    let packages = [first.package.clone(), second.package.clone()];
                    self.names.ambiguous.push((expr, packages));
                }
                return;
            }
            // A class's inherited members come before the scopes around it.
            if hir[scope].kind == ScopeKind::Class {
                return;
            }
            at = hir[scope].parent;
        }
    }

    /// Declares the nets names declare by their first use in `scope` and
    /// the scopes of items inside it: an undeclared name read in a port's
    /// connection, or assigned continuously, where the definition allows
    /// it. Undeclared is as the use stands, so a declaration below does
    /// not keep it from being implicit, and is a second of its name where
    /// it is in the same scope.
    fn implicit_nets(&mut self, scope: ScopeId) {
        let hir = self.hir;
        let allows = self.allows_implicit(scope);
        for (at, member) in hir[scope].members.iter().enumerate() {
            self.reached[scope.index()] = Some(at as u32);
            let mut names = Vec::new();
            match member {
                Member::Assign(assignments) if allows => {
                    for &assignment in assignments {
                        if let ExprKind::Assign { lhs, .. } = hir[assignment].kind {
                            assigned(hir, lhs, &mut names);
                        }
                    }
                }
                Member::Declare(symbol) => match &hir[*symbol].kind {
                    SymbolKind::Instance(instance) if allows => {
                        read(hir, &instance.connections, &mut names);
                    }
                    SymbolKind::Definition { scope: body, .. } => self.implicit_nets(*body),
                    _ => {}
                },
                Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
                    for arm in arms {
                        self.implicit_nets(arm.body);
                    }
                }
                Member::GenerateFor { body, .. } | Member::Generate(body) => {
                    self.implicit_nets(*body);
                }
                _ => {}
            }
            for first in names {
                let ExprKind::Name(name) = &hir[first].kind else {
                    continue;
                };
                if self.undeclared(scope, name) {
                    let net = self.declare_net(scope, name, hir[first].span);
                    let nets = self.implicit.entry(scope).or_default();
                    nets.insert(name.clone(), (net, first));
                }
            }
        }
        self.reached[scope.index()] = None;
        for (name, &(_, first)) in self.implicit.get(&scope).into_iter().flatten() {
            if let Some(symbol) = self.design.declared(self.file, scope, name) {
                self.names.redeclared.push((symbol, first));
            }
        }
    }

    /// Declares a net of `scope` named `name` by its first use, at `at`: a
    /// scalar of no net type written, which is the default one.
    fn declare_net(&mut self, scope: ScopeId, name: &str, at: Span) -> SymbolId {
        let names = &mut self.names;
        names.implicit.push(Symbol {
            name: Name {
                text: name.into(),
                span: at,
            },
            kind: SymbolKind::Net(Data {
                keyword: None,
                lifetime: None,
                ty: Type {
                    kind: TypeKind::Implicit { signing: None },
                    dims: Vec::new(),
                    packed: 0,
                },
                delay: None,
                init: None,
            }),
            scope,
        });
        SymbolId(names.first_implicit + names.implicit.len() as u32 - 1)
    }

    /// The symbol `at` names. The design holds a net a name of this file
    /// declares by its use only once the file is resolved, so the walk
    /// serves it.
    fn symbol_at(&self, at: SymbolRef) -> &Symbol {
        match self.names.implicit_net(at.symbol) {
            Some(net) if at.file == self.file => net,
            _ => self.design.symbol(at),
        }
    }

    /// Whether `at` is a net a name of this file declares by its use: a
    /// scalar, with no members, of no class.
    fn is_implicit(&self, at: SymbolRef) -> bool {
        at.file == self.file && self.names.implicit_net(at.symbol).is_some()
    }

    /// The class `at` is, or a typedef of names.
    fn class_at(&self, at: SymbolRef) -> Option<SymbolRef> {
        match self.is_implicit(at) {
            true => None,
            false => self.design.class_at(at),
        }
    }

    /// Whether nothing declares `name` where the walk is in `scope`, nor
    /// around it, explicitly or implicitly, nor may.
    fn undeclared(&self, scope: ScopeId, name: &str) -> bool {
        let declared = |scope, symbol| self.declared_yet(scope, symbol);
        let filter = Filter {
            declared: Some(&declared),
            ..Filter::default()
        };
        let found = self.design.lookup(self.file, scope, name, filter);
        let mut at = Some(scope);
        while let Some(scope) = at {
            if self
                .implicit
                .get(&scope)
                .is_some_and(|nets| nets.contains_key(name))
            {
                return false;
            }
            at = self.hir[scope].parent;
        }
        matches!(found, Resolution::Undeclared(_))
    }

    /// Whether the definition around `scope` lets a net be declared
    /// implicitly.
    fn allows_implicit(&self, scope: ScopeId) -> bool {
        allows_implicit(self.hir, scope)
    }

    // ------------------------------------------------------------------ walk

    fn scope(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for (at, member) in hir[scope].members.iter().enumerate() {
            self.reached[scope.index()] = Some(at as u32);
            if self.class_body(scope, member) {
                // A class's methods are bound once all its members are
                // known, so they see every one, as one defined outside does.
                self.reached[scope.index()] = None;
                self.member(scope, member);
            } else if self.defined_outside(scope, member) {
                // It stands below the class, but where is not known, so
                // around the class everything is declared.
                let outer = std::mem::replace(&mut self.reached, vec![None; hir.scopes.len()]);
                self.reached[scope.index()] = Some(at as u32);
                self.member(scope, member);
                self.reached = outer;
            } else {
                self.member(scope, member);
            }
        }
        self.reached[scope.index()] = None;
    }

    fn member(&mut self, scope: ScopeId, member: &Member) {
        match member {
            Member::Declare(symbol) => self.symbol(scope, *symbol),
            // Whether the package exists is `check`'s to say.
            Member::Import(_) => {}
            Member::Assign(exprs) | Member::Defparam(exprs) | Member::Alias(exprs) => {
                for &expr in exprs {
                    self.expr(scope, expr);
                }
            }
            Member::Process(process) => self.stmt(scope, process.body),
            Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
                if let Member::GenerateCase { selector, .. } = member {
                    self.expr(scope, *selector);
                }
                for arm in arms {
                    for &condition in &arm.conditions {
                        self.expr(scope, condition);
                    }
                    self.scope(arm.body);
                }
            }
            Member::GenerateFor { header, body } => {
                self.header(header);
                self.scope(*body);
            }
            Member::Generate(body) => self.scope(*body),
            Member::Bind(id) => {
                let bind = &self.hir[*id];
                for &path in &bind.paths {
                    self.expr_at(scope, path, Place::Head);
                }
                let design = self.design;
                let definition = match design.target(self.file, *id) {
                    BindTarget::Definition(it)
                    | BindTarget::Instances {
                        definition: Some(it),
                    } => Some(it),
                    // An instance a path names is bound into its definition.
                    BindTarget::Instances { definition: None } => match bind.paths.as_slice() {
                        &[path] => match self.names.expr(path) {
                            Some(Resolution::Declared(at)) => match &self.symbol_at(at).kind {
                                SymbolKind::Instance(instance) => {
                                    design.definition(&instance.definition.text)
                                }
                                _ => None,
                            },
                            _ => None,
                        },
                        _ => None,
                    },
                    BindTarget::Undeclared => None,
                };
                self.within = match definition.map(|at| (at, &design.symbol(at).kind)) {
                    Some((at, SymbolKind::Definition { scope, .. })) => {
                        Within::Target(at.file, *scope)
                    }
                    _ => Within::Unknown,
                };
                for &instance in &bind.instances {
                    self.symbol(scope, instance);
                }
                self.within = Within::Written;
            }
            Member::DefaultDisable(expr)
            | Member::DefaultClocking(expr)
            | Member::ElaborationTask(expr) => self.expr(scope, *expr),
            Member::Opaque(opaque) => self.opaque(scope, opaque),
        }
    }

    fn symbol(&mut self, scope: ScopeId, symbol: SymbolId) {
        let hir = self.hir;
        match &hir[symbol].kind {
            SymbolKind::Definition { scope: body, .. } => self.scope(*body),
            SymbolKind::Class(class) => {
                if let Some((base, args)) = &class.extends {
                    self.ty(class.scope, base);
                    self.args(class.scope, args, false);
                }
                for ty in &class.implements {
                    self.ty(class.scope, ty);
                }
                self.scope(class.scope);
            }
            SymbolKind::Constraint(body) => self.stmts(scope, [*body]),
            SymbolKind::Other(body) => self.opaque(scope, body),
            // A port of a non-ANSI list is completed by a declaration in the
            // body, below what the body declares before it.
            SymbolKind::Port(port) => {
                let at = self.reached[scope.index()].take();
                self.ty(scope, &port.ty);
                self.value(scope, port.default);
                self.reached[scope.index()] = at;
            }
            SymbolKind::Parameter(parameter) => {
                self.ty(scope, &parameter.ty);
                self.value(scope, parameter.value);
            }
            SymbolKind::Net(data) | SymbolKind::Variable(data) => {
                self.ty(scope, &data.ty);
                if let Some(delay) = &data.delay {
                    self.timing(scope, delay);
                }
                self.value(scope, data.init);
            }
            SymbolKind::Genvar(init) => self.value(scope, *init),
            SymbolKind::Typedef(ty) => self.ty(scope, ty),
            SymbolKind::Forward => {}
            SymbolKind::EnumMember { value, .. } => self.value(scope, *value),
            SymbolKind::Subroutine {
                scope: body,
                returns,
                body: stmts,
                ..
            } => {
                if let Some(returns) = returns {
                    self.ty(scope, returns);
                }
                self.scope(*body);
                for &stmt in stmts {
                    self.stmt(*body, stmt);
                }
            }
            SymbolKind::Property {
                scope: body, spec, ..
            } => {
                self.scope(*body);
                self.spec(*body, spec);
            }
            SymbolKind::Let {
                scope: body, expr, ..
            } => {
                self.scope(*body);
                self.expr(*body, *expr);
            }
            SymbolKind::Modport(items) => {
                for item in items {
                    // What a modport exports, a module using it defines,
                    // and the interface need not declare.
                    let place = match item.direction {
                        EXPORT_KW => Place::Head,
                        _ => Place::Value,
                    };
                    self.expr_at(scope, item.value, place);
                }
            }
            SymbolKind::Clocking(clocking) => {
                self.timing(scope, &clocking.event);
                for skew in &clocking.skews {
                    self.timing(scope, skew);
                }
                for signal in &clocking.signals {
                    self.expr(scope, signal.signal);
                }
                self.scope(clocking.scope);
            }
            SymbolKind::Covergroup(covergroup) => {
                self.scope(covergroup.scope);
                if let Some(event) = &covergroup.event {
                    self.timing(covergroup.scope, event);
                }
                for option in &covergroup.options {
                    self.expr(covergroup.scope, option.value);
                }
                self.scope(covergroup.points);
            }
            // `scope` declares cover points; what one samples is in the
            // covergroup's, around it.
            SymbolKind::Coverpoint(point) => {
                let sampled = match point.keyword {
                    COVERPOINT_KW => hir[scope].parent.unwrap_or(scope),
                    _ => scope,
                };
                if let Some(ty) = &point.ty {
                    self.ty(sampled, ty);
                }
                for &expr in &point.exprs {
                    self.expr(sampled, expr);
                }
                self.value(sampled, point.iff);
                for bins in &point.bins {
                    for &value in &bins.values {
                        self.expr(scope, value);
                    }
                    if let Some(with) = &bins.with {
                        self.with(with);
                    }
                    self.value(scope, bins.iff);
                }
                for option in &point.options {
                    self.expr(scope, option.value);
                }
            }
            SymbolKind::Instance(instance) => {
                self.args(scope, &instance.parameters, false);
                if let Some(delay) = &instance.delay {
                    self.timing(scope, delay);
                }
                self.dims(scope, &instance.dims);
                self.args(scope, &instance.connections, true);
                self.wildcard(scope, symbol, instance);
            }
            // Walked where the block or statement stands.
            SymbolKind::Block(_) | SymbolKind::Label(_) | SymbolKind::Iterator(_) => {}
        }
    }

    fn header(&mut self, header: &For) {
        self.scope(header.scope);
        let exprs = header
            .init
            .iter()
            .chain(&header.condition)
            .chain(&header.step);
        for &expr in exprs {
            self.expr(header.scope, expr);
        }
    }

    fn stmt(&mut self, scope: ScopeId, stmt: StmtId) {
        let hir = self.hir;
        match &hir[stmt].kind {
            StmtKind::Block {
                scope: inner,
                stmts,
                ..
            } => {
                self.scope(*inner);
                for &stmt in stmts {
                    self.stmt(*inner, stmt);
                }
            }
            StmtKind::If {
                matched,
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let guarded = matched.unwrap_or(scope);
                self.expr(guarded, *condition);
                self.stmts(guarded, [*then_branch]);
                self.stmts(scope, [*else_branch]);
            }
            StmtKind::Case {
                selector, items, ..
            } => {
                self.value(scope, *selector);
                for item in items {
                    let guarded = item.matched.unwrap_or(scope);
                    for &label in &item.labels {
                        self.expr(guarded, label);
                    }
                    self.stmts(guarded, [item.body]);
                }
            }
            StmtKind::For { header, body } => {
                self.header(header);
                self.stmts(header.scope, [*body]);
            }
            StmtKind::Foreach {
                scope: inner,
                array,
                body,
            } => {
                self.expr(scope, *array);
                self.stmts(*inner, [*body]);
            }
            _ => hir.stmt_children(stmt, |child| self.child(scope, child)),
        }
    }

    fn stmts<const N: usize>(&mut self, scope: ScopeId, stmts: [Option<StmtId>; N]) {
        for stmt in stmts.into_iter().flatten() {
            self.stmt(scope, stmt);
        }
    }

    fn spec(&mut self, scope: ScopeId, spec: &PropertySpec) {
        if let Some(clock) = &spec.clock {
            self.timing(scope, clock);
        }
        self.value(scope, spec.disable);
        self.expr(scope, spec.property);
    }

    fn timing(&mut self, scope: ScopeId, timing: &Timing) {
        let events = match timing {
            Timing::Delay(_, values) => {
                for &value in values {
                    self.expr(scope, value);
                }
                return;
            }
            Timing::Star => return,
            Timing::Events(events) => events,
            Timing::Repeat(count, events) => {
                self.expr(scope, *count);
                events
            }
        };
        for event in events {
            self.expr(scope, event.expr);
            self.value(scope, event.iff);
        }
    }

    fn ty(&mut self, scope: ScopeId, ty: &Type) {
        match &ty.kind {
            TypeKind::Implicit { .. } | TypeKind::Builtin { .. } => {}
            // In a type, `a.b` is only ever an interface's modport, so its
            // head is not a name up the instance tree.
            TypeKind::Named(name) => match self.hir[*name].kind {
                ExprKind::Member { base, .. } => self.expr(scope, base),
                _ => self.expr(scope, *name),
            },
            TypeKind::TypeOf(name) => self.expr(scope, *name),
            // The value is walked where it is matched.
            TypeKind::Matched { .. } => {}
            // The array is walked where the loop stands.
            TypeKind::Index { .. } => {}
            // Its members are walked where they are declared.
            TypeKind::Enum(id) => self.ty(scope, &self.hir[*id].base),
            TypeKind::Struct { fields, .. } => {
                for field in fields {
                    self.ty(scope, &field.ty);
                    self.value(scope, field.default);
                }
            }
            TypeKind::Opaque(opaque) => self.opaque(scope, opaque),
        }
        self.dims(scope, &ty.dims);
    }

    fn dims(&mut self, scope: ScopeId, dims: &[Dim]) {
        for dim in dims {
            match dim {
                Dim::Range(hi, lo) => {
                    self.expr(scope, *hi);
                    self.expr(scope, *lo);
                }
                Dim::Single(size) => self.expr(scope, *size),
                Dim::Empty | Dim::Wildcard => {}
            }
        }
    }

    /// Resolves `args`, a port's connections or in one if `connect`: what a
    /// name there that a `bind`'s target does not declare stands for is not
    /// known, as a port connection may declare a net (6.10).
    fn args(&mut self, scope: ScopeId, args: &[Arg], connect: bool) {
        for arg in args {
            match arg {
                Arg::Positional(value) | Arg::Named { value, .. } => {
                    let before = std::mem::replace(&mut self.connected, connect);
                    self.value(scope, *value);
                    self.connected = before;
                }
                Arg::Implicit { value, .. } => self.expr(scope, *value),
                Arg::Wildcard(_) => {}
            }
        }
    }

    /// Resolves what a `.*` connects: the name of each port the instance
    /// leaves to it, where the instance stands.
    fn wildcard(&mut self, scope: ScopeId, symbol: SymbolId, instance: &Instance) {
        let Some(written) = (instance.connections.iter()).find_map(|arg| match arg {
            Arg::Wildcard(at) => Some(*at),
            _ => None,
        }) else {
            return;
        };
        let Some(at) = self.design.instantiated(SymbolRef {
            file: self.file,
            symbol,
        }) else {
            return;
        };
        let SymbolKind::Definition { ports, .. } = &self.design.symbol(at).kind else {
            return;
        };
        let hir = &self.design[at.file];
        // A port another connection takes, by its name, is not left to it.
        let taken: FxHashSet<&str> = (bind::formals(hir, ports, &instance.connections).iter())
            .flatten()
            .map(|&port| &*hir[port].name.text)
            .collect();
        let mut connected = Vec::new();
        for &port in ports {
            let name = &hir[port].name.text;
            if !taken.contains(&**name) {
                let port = SymbolRef {
                    file: at.file,
                    symbol: port,
                };
                connected.push((port, self.lookup(scope, name)));
            }
        }
        self.names.wildcards.insert(written, connected);
    }

    fn opaque(&mut self, scope: ScopeId, opaque: &OpaqueId) {
        let hir = self.hir;
        for &name in &hir[*opaque].names {
            self.expr(scope, name);
        }
    }

    fn with(&mut self, with: &With) {
        self.scope(with.scope);
        self.expr(with.scope, with.expr);
    }

    fn value(&mut self, scope: ScopeId, expr: Option<ExprId>) {
        if let Some(expr) = expr {
            self.expr(scope, expr);
        }
    }

    fn expr(&mut self, scope: ScopeId, expr: ExprId) {
        self.expr_at(scope, expr, Place::Value);
    }

    fn expr_at(&mut self, scope: ScopeId, expr: ExprId, place: Place) {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Name(name) if place == Place::Value => {
                let (found, below) = self.find(scope, name, true);
                if let Within::Target(file, target) = self.within
                    && let Resolution::Undeclared(_) = self.in_target(file, target, name)
                    && !(self.connected && allows_implicit(&self.design[file], target))
                {
                    self.names.bound.push((expr, file));
                }
                if let Some(symbol) = below {
                    self.names.early.push((hir[expr].span, symbol));
                }
                self.ambiguous(scope, expr, name, found);
                self.names.exprs[expr.index()] = Some(found);
            }
            ExprKind::Name(name) => {
                let found = match self.lookup(scope, name) {
                    Resolution::Undeclared(_) => Resolution::UNRESOLVED,
                    found => found,
                };
                // It may be a name up the instance tree, or a struct's
                // member, but not where the target's file declares it: that is
                // what was meant, and a `bind` does not see it.
                if let Within::Target(file, target) = self.within
                    && place != Place::Key
                    && let Resolution::Undeclared(_) = self.in_target(file, target, name)
                    && let Resolution::Declared(_) =
                        (self.design).lookup(file, target, name, Filter::default())
                {
                    self.names.bound.push((expr, file));
                }
                self.ambiguous(scope, expr, name, found);
                self.names.exprs[expr.index()] = Some(found);
            }
            ExprKind::Conditional {
                matched,
                condition,
                then_value,
                else_value,
            } => {
                let guarded = matched.unwrap_or(scope);
                self.expr(guarded, *condition);
                self.expr(guarded, *then_value);
                self.expr(scope, *else_value);
            }
            // `a[i].b` is `a`'s member as much as `a.b` is.
            ExprKind::Select { base, index, range } => {
                self.expr_at(scope, *base, place);
                self.expr(scope, *index);
                self.value(scope, range.map(|(_, end)| end));
            }
            ExprKind::Member { base, name }
                if matches!(hir[*base].kind, ExprKind::Keyword(THIS_KW | SUPER_KW)) =>
            {
                let found = self.this(scope, *base, &name.text);
                let found = match found {
                    Resolution::Undeclared(_) if place != Place::Value => Resolution::UNRESOLVED,
                    found => found,
                };
                self.names.exprs[expr.index()] = Some(found);
            }
            ExprKind::Member { base, name } => {
                self.expr_at(scope, *base, Place::Head);
                match self.hierarchical(*base, &name.text) {
                    Some(found) => {
                        self.names.exprs[expr.index()] = Some(found);
                        if let Resolution::Declared(found) = found {
                            let arms = self.arms(*base, &name.text, found);
                            if !arms.is_empty() {
                                self.names.arms.insert(expr, arms);
                            }
                        }
                    }
                    None => self.names.members.push((expr, scope)),
                }
                // Through a port, which a connection may give a modport, or
                // a virtual interface declared with one, `bus_if.mp`.
                if let Some(Resolution::Declared(at)) = self.names.expr(selected(hir, *base).0) {
                    let restricted = match &self.symbol_at(at).kind {
                        SymbolKind::Port(_) => true,
                        SymbolKind::Variable(Data { ty, .. }) => matches!(ty.kind,
                        TypeKind::Named(named) if matches!(
                            self.design[at.file][named].kind,
                            ExprKind::Member { .. }
                        )),
                        _ => false,
                    };
                    if restricted {
                        self.names.ported.push((expr, scope));
                    }
                }
            }
            ExprKind::Scoped { base, name } => self.scoped(scope, expr, *base, name),
            ExprKind::Call { callee, args } => {
                self.expr_at(scope, *callee, Place::Callee);
                // `obj.randomize(x)` names a member of `obj`.
                let object = self.randomized(scope, expr, None);
                let outer = self.object;
                self.object = object.or(outer);
                self.args(scope, args, self.connected);
                self.object = outer;
            }
            ExprKind::Pattern { ty, items } => {
                self.value(scope, *ty);
                for item in items {
                    if let Some(key) = item.key {
                        self.expr_at(scope, key, Place::Key);
                    }
                    self.expr(scope, item.value);
                }
            }
            ExprKind::With { base, with } => {
                self.expr(scope, *base);
                self.with(with);
            }
            ExprKind::Constrained {
                call,
                only,
                constraints,
            } => {
                self.expr(scope, *call);
                let object = self.randomized(scope, *call, only.as_deref());
                let outer = std::mem::replace(&mut self.object, object);
                self.stmt(scope, *constraints);
                self.object = outer;
            }
            ExprKind::Type(ty) => self.ty(scope, ty),
            ExprKind::Loose(name) => {
                let found = match self.lookup(scope, name) {
                    Resolution::Undeclared(_) => Resolution::UNRESOLVED,
                    found => found,
                };
                self.names.exprs[expr.index()] = Some(found);
                self.names.loose.push(expr);
            }
            _ => hir.expr_children(expr, |child| self.child(scope, child)),
        }
        if let ExprKind::Name(_) | ExprKind::Scoped { .. } = hir[expr].kind {
            self.own_class(scope, expr);
        }
    }

    /// Notes `expr`, a name resolved in `scope`, if it is that of a class
    /// with parameters around it.
    fn own_class(&mut self, scope: ScopeId, expr: ExprId) {
        let Some(Resolution::Declared(at)) = self.names.expr(expr) else {
            return;
        };
        if at.file == self.file
            && !self.is_implicit(at)
            && let SymbolKind::Class(class) = &self.hir[at.symbol].kind
            && !class.parameters.is_empty()
            && std::iter::successors(Some(scope), |&it| self.hir[it].parent)
                .any(|it| it == class.scope)
        {
            self.names.own_classes.insert(expr);
        }
    }

    fn child(&mut self, scope: ScopeId, child: Node) {
        match child {
            Node::Expr(expr) => self.expr(scope, expr),
            Node::Stmt(stmt) => self.stmt(scope, stmt),
        }
    }

    /// The object `call`, standing in `scope`, randomizes, `obj.randomize()`,
    /// or `randomize()` in a class's method, with `only` the names that may
    /// be its members: `None` for a call of anything else.
    fn randomized(
        &self,
        scope: ScopeId,
        call: ExprId,
        only: Option<&'d [Name]>,
    ) -> Option<Object<'d>> {
        let hir = self.hir;
        let method = match hir[call].kind {
            ExprKind::Call { callee, .. } => callee,
            _ => call,
        };
        let this = || (hir.enclosing(scope, ScopeKind::Class)).and_then(|it| self.class(it));
        let object = |class| {
            Some(Object {
                call: scope,
                class,
                only,
            })
        };
        let base = match &hir[method].kind {
            ExprKind::Member { base, name } if &*name.text == "randomize" => *base,
            // A class's own `randomize`, ahead of `std`'s.
            ExprKind::Name(name) if &**name == "randomize" => {
                return this().and_then(|class| object(Some(class)));
            }
            _ => return None,
        };
        let (head, selects) = selected(hir, base);
        if let ExprKind::Keyword(THIS_KW) = hir[head].kind
            && let Some(class) = this()
        {
            return object(Some(class));
        }
        object(match self.names.expr(head) {
            Some(Resolution::Declared(at)) if !self.is_implicit(at) => {
                self.design.class_of(at, selects)
            }
            _ => None,
        })
    }

    /// `base.name` where `base` is a scope of the hierarchy: an instance,
    /// a generate block, a definition named from the top, an interface
    /// port or a virtual interface. Its member resolves there, or is
    /// unknown where it is not found, since generate blocks the HIR does
    /// not name may hold it; but an interface's is undeclared where nothing
    /// in it may declare the name. A class handle's member is one its class
    /// declares or inherits. `None` for anything else, such as a struct's
    /// member.
    fn hierarchical(&self, base: ExprId, name: &str) -> Option<Resolution> {
        let hir = self.hir;
        // `u[2].name` is a member of an element of `u`.
        let (head, selects) = selected(hir, base);
        let Some(Resolution::Declared(at)) = self.names.expr(head) else {
            return match self.names.expr(head) {
                Some(found @ Resolution::Unknown(_)) => Some(found),
                _ => None,
            };
        };
        // A scalar net has no members.
        if self.is_implicit(at) {
            return None;
        }
        let design = self.design;
        let scope = |found: SymbolRef| {
            if design.is_declared_twice(&design.symbol(found).name.text) {
                return None;
            }
            match &design.symbol(found).kind {
                SymbolKind::Definition { keyword, scope, .. } if *keyword != PACKAGE_KW => {
                    Some((found.file, *scope))
                }
                _ => None,
            }
        };
        // A handle's class declares or inherits its members.
        if let Some(class) = design.class_of(at, selects) {
            return Some(self.class_member(class, name));
        }
        let is_interface = |at: SymbolRef| {
            matches!(
                design.symbol(at).kind,
                SymbolKind::Definition {
                    keyword: INTERFACE_KW,
                    ..
                }
            )
        };
        // The interface whose scope the member is looked for in, if it is
        // one's.
        let mut interface = None;
        let within = match &design.symbol(at).kind {
            SymbolKind::Instance(_) => {
                let definition = design.instantiated(at);
                interface = definition.filter(|&it| is_interface(it));
                definition.and_then(scope)
            }
            SymbolKind::Block(block) => Some((at.file, *block)),
            SymbolKind::Definition { keyword, scope, .. } if *keyword != PACKAGE_KW => {
                Some((at.file, *scope))
            }
            // A clocking block's signal is what it stands for, which this
            // file has resolved if the block stands before the use. One it
            // names and nothing declares is reported where it names it.
            SymbolKind::Clocking(clocking) if at.file == self.file => {
                let signal = (clocking.signals.iter()).find(|it| &*it.name.text == name);
                let found = match signal {
                    Some(signal) => self.names.expr(signal.signal),
                    None => (design.declared(at.file, clocking.scope, name)).map(|symbol| {
                        Resolution::Declared(SymbolRef {
                            file: at.file,
                            symbol,
                        })
                    }),
                };
                return Some(match found {
                    Some(found @ Resolution::Declared(_)) => found,
                    _ => Resolution::UNRESOLVED,
                });
            }
            // A port, net or variable whose type names an interface, or a
            // modport of one, as an interface port or a virtual interface
            // does; or a covergroup, whose cover points are its members. A
            // struct's member is no name, through a typedef or a type
            // parameter, whose value only a body gives; one of a type sema
            // cannot see may be anything.
            SymbolKind::Port(Port { ty, .. })
            | SymbolKind::Variable(Data { ty, .. })
            | SymbolKind::Net(Data { ty, .. }) => {
                let TypeKind::Named(named) = ty.kind else {
                    return None;
                };
                // An array of them has an array's methods.
                if selects.is_some_and(|it| it < ty.dims.len() - ty.packed) {
                    return Some(Resolution::UNRESOLVED);
                }
                let hir = &design[at.file];
                let named = hir.interface_name(named);
                let found = match &hir[named].kind {
                    ExprKind::Name(_) | ExprKind::Scoped { .. } if at.file == self.file => {
                        self.names.expr(named)
                    }
                    ExprKind::Name(name) => design.definition(name).map(Resolution::Declared),
                    _ => None,
                };
                let Some(Resolution::Declared(found)) = found else {
                    return Some(Resolution::UNRESOLVED);
                };
                let at = found;
                let file = found.file;
                let found = self.symbol_at(found);
                match &found.kind {
                    SymbolKind::Definition {
                        keyword: INTERFACE_KW,
                        ..
                    } => {
                        interface = Some(at);
                        scope(at)
                    }
                    SymbolKind::Covergroup(covergroup) => Some((file, covergroup.points)),
                    SymbolKind::Typedef(_)
                    | SymbolKind::Parameter(Parameter { is_type: true, .. }) => return None,
                    _ => None,
                }
            }
            _ => return None,
        };
        let Some((file, scope)) = within else {
            return Some(Resolution::UNRESOLVED);
        };
        Some(match design.declared(file, scope, name) {
            Some(symbol) => Resolution::Declared(SymbolRef { file, symbol }),
            None => match interface {
                Some(at) if lacks(design, file, scope, name) => {
                    Resolution::Undeclared(Searched::Interface(at))
                }
                _ => Resolution::UNRESOLVED,
            },
        })
    }

    /// What `name` is in each other arm of a construct whose arms share the
    /// name of a generate block `base` reaches, `found` aside: the arms one
    /// block's name stands for, and those an arm of `base` itself does.
    fn arms(&self, base: ExprId, name: &str, found: SymbolRef) -> Box<[SymbolRef]> {
        let design = self.design;
        let head = selected(self.hir, base).0;
        let reached = match self.names.expr(head) {
            Some(Resolution::Declared(at)) => Some(at),
            _ => None,
        };
        let arms_reached = self.names.arms(head).iter().copied();
        let mut arms = Vec::new();
        for at in reached.into_iter().chain(arms_reached) {
            let SymbolKind::Block(_) = design.symbol(at).kind else {
                continue;
            };
            let others = design.arms(at).iter().map(|&symbol| SymbolRef {
                file: at.file,
                symbol,
            });
            for block in std::iter::once(at).chain(others) {
                let SymbolKind::Block(scope) = design.symbol(block).kind else {
                    continue;
                };
                if let Some(symbol) = design.declared(block.file, scope, name) {
                    let member = SymbolRef {
                        file: block.file,
                        symbol,
                    };
                    if member != found && !arms.contains(&member) {
                        arms.push(member);
                    }
                }
            }
        }
        arms.into()
    }

    /// `base::name`: a package's member, a class's, or `$unit`'s.
    fn scoped(&mut self, scope: ScopeId, expr: ExprId, base: ExprId, name: &Name) {
        let hir = self.hir;
        let found = match &hir[base].kind {
            ExprKind::System(unit) if &**unit == "$unit" => {
                self.design.unit_member(self.file, &name.text)
            }
            // In an object's `randomize() with {…}`, a name around the call
            // rather than the object's member.
            ExprKind::Keyword(LOCAL_KW) => {
                let object = self.object.take();
                let found = self.lookup(scope, &name.text);
                self.object = object;
                found
            }
            ExprKind::Name(package) => {
                // A class in scope comes before a package, and what else
                // a name in scope may be has no members modelled.
                let found = self.lookup(scope, package);
                let class = match found {
                    Resolution::Declared(at) => {
                        !matches!(self.symbol_at(at).kind, SymbolKind::Definition { .. })
                    }
                    _ => false,
                };
                let named = match found {
                    Resolution::Declared(at) => self.class_at(at),
                    _ => None,
                };
                match (self.design.package(package), named) {
                    (_, Some(at)) => {
                        self.names.exprs[base.index()] = Some(found);
                        self.own_class(scope, base);
                        self.class_member(at, &name.text)
                    }
                    (Some(at), _) if !class => {
                        self.names.exprs[base.index()] = Some(Resolution::Declared(at));
                        self.design.member_of(package, &name.text, 0)
                    }
                    (None, _) if !class && &**package == "std" => {
                        self.names.exprs[base.index()] = Some(Resolution::UNRESOLVED);
                        self.design.member_of(package, &name.text, 0)
                    }
                    _ => {
                        self.expr(scope, base);
                        Resolution::unknown(self.names.hidden(base))
                    }
                }
            }
            // `C #(8)::name`, or `C::type_id::name`.
            _ => {
                self.expr(scope, base);
                let head = match hir[base].kind {
                    ExprKind::Call { callee, .. } => callee,
                    _ => base,
                };
                match self.names.expr(head) {
                    Some(Resolution::Declared(at)) => match self.class_at(at) {
                        Some(class) => self.class_member(class, &name.text),
                        None => Resolution::UNRESOLVED,
                    },
                    _ => Resolution::UNRESOLVED,
                }
            }
        };
        self.names.exprs[expr.index()] = Some(found);
    }

    /// `C::name`: a member of the class `class`, or one every class has.
    fn class_member(&self, class: SymbolRef, name: &str) -> Resolution {
        match self.design.class_member(class, name) {
            Resolution::Undeclared(_) if CLASS_METHODS.contains(&name) => Resolution::UNRESOLVED,
            found => found,
        }
    }
}

/// Whether nothing in `scope` of `file`, an interface's, may declare `name`,
/// which it does not declare itself: no region it leaves opaque, no
/// generate block without a name, whose `genblk` name no table holds, no
/// `extern` declaration standing in for a body elsewhere, no import, no
/// modport entry, no net a use declares implicitly, and no instance a
/// `bind` adds.
fn lacks(design: &Design, file: FileId, scope: ScopeId, name: &str) -> bool {
    let hir = &design[file];
    let interface = &hir[scope];
    if interface.opaque || design.is_bound_name(name) {
        return false;
    }
    if let Some(owner) = interface.owner
        && let SymbolKind::Definition {
            prototype: true, ..
        } = hir[owner].kind
    {
        return false;
    }
    if !matches!(
        design.imported(file, scope, name, 0),
        Resolution::Undeclared(_)
    ) {
        return false;
    }
    let unnamed = |body: ScopeId| hir[body].owner.is_none();
    let mut uses = Vec::new();
    for member in &interface.members {
        let found = match member {
            Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
                arms.iter().any(|arm| unnamed(arm.body))
            }
            Member::GenerateFor { body, .. } | Member::Generate(body) => unnamed(*body),
            Member::Declare(symbol) => match &hir[*symbol].kind {
                SymbolKind::Modport(items) => items.iter().any(|item| &*item.name.text == name),
                SymbolKind::Instance(instance) => {
                    read(hir, &instance.connections, &mut uses);
                    false
                }
                _ => false,
            },
            Member::Assign(assignments) => {
                for &assignment in assignments {
                    if let ExprKind::Assign { lhs, .. } = hir[assignment].kind {
                        assigned(hir, lhs, &mut uses);
                    }
                }
                false
            }
            _ => false,
        };
        if found {
            return false;
        }
    }
    !(uses.iter()).any(|&used| matches!(&hir[used].kind, ExprKind::Name(it) if &**it == name))
}

/// `expr` past the selects of its elements, and how many there are; `None`
/// if one is a range, which leaves an array.
pub(crate) fn selected(hir: &Hir, expr: ExprId) -> (ExprId, Option<usize>) {
    let (mut head, mut selects) = (expr, Some(0));
    while let ExprKind::Select { base, range, .. } = hir[head].kind {
        selects = selects.filter(|_| range.is_none()).map(|it| it + 1);
        head = base;
    }
    (head, selects)
}

/// The names a continuous assignment's target is made of: itself, or each
/// element of a concatenation, past its selects. Any of them may be a net
/// that use declares, as in `assign {carry, sum[3:0]} = a + b`.
fn assigned(hir: &Hir, expr: ExprId, names: &mut Vec<ExprId>) {
    let (head, _) = selected(hir, expr);
    match &hir[head].kind {
        ExprKind::Concat(elements) => {
            for &element in elements {
                assigned(hir, element, names);
            }
        }
        ExprKind::Replication { concat, .. } => assigned(hir, *concat, names),
        _ => names.push(head),
    }
}

/// The names the connections of an instance read, in the order written.
/// Any of them may be a net that use declares, wherever it stands in its
/// connection, as in `.q({unused, q[4:0]})` or `.push(valid & ~full)`. The
/// base of a member is a hierarchical name, and a callee or a type names no
/// net.
fn read(hir: &Hir, args: &[Arg], names: &mut Vec<ExprId>) {
    for arg in args {
        if let Arg::Positional(Some(value))
        | Arg::Named {
            value: Some(value), ..
        } = arg
        {
            reads(hir, *value, names);
        }
    }
}

fn reads(hir: &Hir, expr: ExprId, names: &mut Vec<ExprId>) {
    let each = |exprs: &[ExprId], names: &mut Vec<ExprId>| {
        for &expr in exprs {
            reads(hir, expr, names);
        }
    };
    match &hir[expr].kind {
        ExprKind::Name(_) => names.push(expr),
        ExprKind::Unary { operand, .. }
        | ExprKind::Postfix { operand, .. }
        | ExprKind::Cast { operand, .. } => reads(hir, *operand, names),
        ExprKind::Binary { lhs, rhs, .. } => each(&[*lhs, *rhs], names),
        ExprKind::Conditional {
            condition,
            then_value,
            else_value,
            ..
        } => each(&[*condition, *then_value, *else_value], names),
        ExprKind::Select { base, index, range } => {
            each(&[*base, *index], names);
            if let Some((_, end)) = range {
                reads(hir, *end, names);
            }
        }
        ExprKind::Concat(parts) => each(parts, names),
        ExprKind::Replication { count, concat } => each(&[*count, *concat], names),
        ExprKind::Inside { expr, set } => {
            reads(hir, *expr, names);
            each(set, names);
        }
        ExprKind::Call { args, .. } => read(hir, args, names),
        _ => {}
    }
}

//! The files of a design, and the names they declare where other files can
//! reach them.

use std::ops::Index;
use std::sync::{Arc, OnceLock};

use astli_syntax::SyntaxKind::{INTERFACE_KW, PACKAGE_KW};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::hir::{
    Bind, BindId, Class, Data, ExprId, ExprKind, Hir, Member, OpaqueId, Parameter, Port, ScopeId,
    ScopeKind, Symbol, SymbolId, SymbolKind, Type, TypeKind,
};
use crate::resolve::{CLASS_METHODS, Names, Object, Resolution, Resolver, STD, Searched};
use crate::unknown::Reason;

/// How deep `export`s may lead from one package to another before the
/// answer is unknown, which a cycle of them would otherwise not give.
const EXPORT_DEPTH: usize = 16;

/// How many classes up from one its members are looked for, past which they
/// are unknown, as a cycle of classes extending each other would be.
const BASE_DEPTH: usize = 64;

/// What a class extends.
enum Base {
    None,
    Class(SymbolRef),
    /// A class no file declares, a type parameter, or what sema cannot
    /// tell.
    Unknown,
}

/// A file of a [`Design`], by its position among the files it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(pub(crate) u32);

impl FileId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A symbol of some file of a design.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolRef {
    pub file: FileId,
    pub symbol: SymbolId,
}

/// The HIRs of the files a design is made of, each its own compilation unit
/// or [all of them one](Design::one_unit), and the two namespaces they
/// share: design elements (modules, interfaces, programs) and packages.
///
/// A name declared twice in one of them is the last file's, as a filelist
/// compiled in order has it. Which one a compiler would keep is a guess,
/// though, so a name a package declared twice lacks is unknown rather than
/// undeclared: the other one may declare it.
#[derive(Debug)]
pub struct Design {
    files: Vec<Arc<Hir>>,
    /// What the names each file uses refer to, resolved when first asked.
    names: Vec<OnceLock<Names>>,
    /// For each file, for each scope, the names declared there.
    tables: Vec<Vec<FxHashMap<Box<str>, SymbolId>>>,
    /// Each generate block that shares its name with others its scope
    /// declares, the arms of one construct, and those others.
    arms: FxHashMap<SymbolRef, Box<[SymbolId]>>,
    definitions: FxHashMap<Box<str>, SymbolRef>,
    /// The names of the definitions declared inside another, a package
    /// among them, which an instance looks for around itself, and in what
    /// is imported there, before among `definitions`.
    nested: FxHashSet<Box<str>>,
    /// For each file, what each of its `bind`s binds into.
    targets: Vec<Vec<BindTarget>>,
    /// The `bind` adding each instance one adds.
    bound: FxHashMap<SymbolRef, BindId>,
    packages: FxHashMap<Box<str>, SymbolRef>,
    /// The packages declared more than once.
    ambiguous: FxHashSet<Box<str>>,
    /// The modules, interfaces and programs declared more than once.
    twice: FxHashSet<Box<str>>,
    /// The names regions left opaque at the top of a file spell, each with
    /// the first region that spells it.
    opaque: FxHashMap<Box<str>, (FileId, OpaqueId)>,
    /// What the files share besides, where they are one compilation unit.
    unit: Option<Unit>,
}

/// What the files of one compilation unit declare and import at their top
/// level, `$unit`, which each sees of the files before it.
#[derive(Debug, Default)]
struct Unit {
    /// The declaration each name has, design elements and packages aside,
    /// and the first file to declare it, if only by a forward typedef.
    declared: FxHashMap<Box<str>, (SymbolRef, FileId)>,
    /// The files that import at their top level, or hold a region there that
    /// is not lowered, in order.
    open: Vec<FileId>,
}

/// What a `bind` adds its instances to. A name alone is a definition, or
/// where no definition is so named, an instance, which takes every file's
/// definitions to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BindTarget {
    /// Every instance of the definition a name alone names.
    Definition(SymbolRef),
    /// The instances its paths name: a path, a name alone that is no
    /// definition, or a list after `:`, which binds into those of the
    /// `definition` before it alone. The definition of an instance a path
    /// names is the path's resolution.
    Instances { definition: Option<SymbolRef> },
    /// A list after `:` of instances of a definition no file declares,
    /// which binds into none.
    Undeclared,
}

/// What a lookup through scopes skips, or adds, for the one asking.
#[derive(Clone, Copy, Default)]
pub(crate) struct Filter<'a> {
    /// An instance's definition: only a module, interface, program or
    /// checker is one, and what a file declares at its top level is left to
    /// the definitions every file shares, which keep the last file's where
    /// two declare one.
    pub definition: bool,
    /// Resolving a file in order: whether what a scope of the file declares
    /// stands above the use, or the name is skipped there, so that what is
    /// declared around the scope comes first. `None` where every declaration
    /// does.
    pub declared: Option<&'a dyn Fn(ScopeId, SymbolId) -> bool>,
    /// The object an object's `randomize` randomizes, whose members its
    /// arguments and constraints name before what the call's scope
    /// declares.
    pub object: Option<Object<'a>>,
    /// A `bind`'s, looked up in its target, which sees what the target
    /// declares and imports but not what a file does outside its
    /// definitions (23.11). A type is in sight still: to override a type
    /// parameter it must be declared for both the `bind` and the target, as
    /// a header that both files include does.
    pub bound: bool,
}

impl Design {
    /// A design of `files`, in filelist order. A file is shared, so a design
    /// made again after one file changes keeps the others as they are.
    pub fn new(files: Vec<Arc<Hir>>) -> Design {
        let mut definitions = FxHashMap::default();
        let mut nested = FxHashSet::default();
        let mut bound = FxHashMap::default();
        let mut packages = FxHashMap::default();
        let mut ambiguous = FxHashSet::default();
        let mut twice = FxHashSet::default();
        let mut opaque = FxHashMap::default();
        let mut tables = Vec::with_capacity(files.len());
        let mut arms = FxHashMap::default();
        for (index, hir) in files.iter().enumerate() {
            let file = FileId(index as u32);
            let mut scopes = Vec::with_capacity(hir.scopes.len());
            for (id, scope) in hir.scopes() {
                let mut table = FxHashMap::default();
                let mut blocks: FxHashMap<&str, Vec<SymbolId>> = FxHashMap::default();
                for member in &scope.members {
                    match member {
                        Member::Declare(symbol) => {
                            // The first declaration of a name stands, but a
                            // forward typedef or an `extern` definition gives
                            // way to what it announces; a second is an error
                            // that is not this table's to report.
                            let name = hir[*symbol].name.text.clone();
                            if let SymbolKind::Block(_) = hir[*symbol].kind {
                                (blocks.entry(&hir[*symbol].name.text).or_default()).push(*symbol);
                            }
                            if id != hir.root() && is_definition(&hir[*symbol].kind) {
                                nested.insert(name.clone());
                            }
                            let first = table.entry(name).or_insert(*symbol);
                            if announces(&hir[*first].kind) && !announces(&hir[*symbol].kind) {
                                *first = *symbol;
                            }
                        }
                        Member::Bind(bind) => {
                            for &symbol in &hir[*bind].instances {
                                bound.insert(SymbolRef { file, symbol }, *bind);
                            }
                        }
                        _ => {}
                    }
                }
                for (_, blocks) in blocks.into_iter().filter(|(_, it)| it.len() > 1) {
                    for &symbol in &blocks {
                        let others = blocks.iter().filter(|&&it| it != symbol).copied();
                        arms.insert(SymbolRef { file, symbol }, others.collect());
                    }
                }
                scopes.push(table);
            }
            tables.push(scopes);

            for member in &hir[hir.root()].members {
                if let Member::Opaque(body) = member {
                    for name in hir.spelled(*body) {
                        opaque.entry(Box::from(name)).or_insert((file, *body));
                    }
                }
                let Member::Declare(symbol) = member else {
                    continue;
                };
                let SymbolKind::Definition {
                    keyword, prototype, ..
                } = hir[*symbol].kind
                else {
                    continue;
                };
                let name = hir[*symbol].name.text.clone();
                let at = SymbolRef {
                    file,
                    symbol: *symbol,
                };
                match keyword {
                    PACKAGE_KW => {
                        if packages.insert(name.clone(), at).is_some() {
                            ambiguous.insert(name);
                        }
                    }
                    // A body stands in for an `extern` declaration of it,
                    // wherever each is, and externs agree or are wrong.
                    _ => {
                        let earlier = definitions.get(&name).map(|it: &SymbolRef| {
                            announces(&files[it.file.index()][it.symbol].kind)
                        });
                        match earlier {
                            Some(false) if prototype => {}
                            Some(false) => {
                                definitions.insert(name.clone(), at);
                                twice.insert(name);
                            }
                            _ => {
                                definitions.insert(name, at);
                            }
                        }
                    }
                }
            }
        }
        let targets: Vec<Vec<BindTarget>> = (files.iter())
            .map(|hir| {
                (hir.binds.iter())
                    .map(|it| bind_target(&definitions, it))
                    .collect()
            })
            .collect();
        Design {
            names: files.iter().map(|_| OnceLock::new()).collect(),
            targets,
            files,
            tables,
            arms,
            definitions,
            nested,
            bound,
            packages,
            ambiguous,
            twice,
            opaque,
            unit: None,
        }
    }

    /// A design of `files`, one compilation unit in this order: what one
    /// declares or imports outside any design element, the files after it
    /// see. Their spans must resolve against the same origins, so that a
    /// finding in one can point into another.
    pub fn one_unit(files: Vec<Arc<Hir>>) -> Design {
        let mut design = Design::new(files);
        let mut unit = Unit::default();
        for (file, hir) in design.files() {
            let root = &hir[hir.root()];
            for member in &root.members {
                let &Member::Declare(symbol) = member else {
                    continue;
                };
                let kind = &hir[symbol].kind;
                if matches!(kind, SymbolKind::Definition { .. }) {
                    continue;
                }
                let at = SymbolRef { file, symbol };
                let name = hir[symbol].name.text.clone();
                let (first, _) = unit.declared.entry(name).or_insert((at, file));
                if announces(&design.symbol(*first).kind) && !announces(kind) {
                    *first = at;
                }
            }
            let imports = |member: &Member| matches!(member, Member::Import(it) if !it.export);
            if root.opaque || root.members.iter().any(imports) {
                unit.open.push(file);
            }
        }
        design.unit = Some(unit);
        design
    }

    /// What the compilation unit of `file` declares as `name` in another of
    /// its files, design elements and packages aside: one before `file`, or
    /// any if `anywhere`. A subroutine is declared in the whole of the unit.
    pub(crate) fn unit_declares(
        &self,
        file: FileId,
        name: &str,
        anywhere: bool,
    ) -> Option<SymbolRef> {
        let &(at, since) = self.unit.as_ref()?.declared.get(name)?;
        let seen = || {
            since < file
                || anywhere
                || matches!(self.symbol(at).kind, SymbolKind::Subroutine { .. })
        };
        (at.file != file && seen()).then_some(at)
    }

    /// `at`, or what a file after it in its compilation unit declares for it
    /// if it is a forward typedef at the top level.
    fn announced(&self, at: SymbolRef) -> SymbolRef {
        let symbol = self.symbol(at);
        match symbol.kind {
            SymbolKind::Forward if symbol.scope == self[at.file].root() => {
                (self.unit_declares(at.file, &symbol.name.text, true)).unwrap_or(at)
            }
            _ => at,
        }
    }

    /// What `$unit::name` refers to in `file`.
    pub(crate) fn unit_member(&self, file: FileId, name: &str) -> Resolution {
        let root = |file: FileId| self[file].root();
        if let Some(symbol) = self.declared(file, root(file), name) {
            return Resolution::Declared(self.announced(SymbolRef { file, symbol }));
        }
        if let Some(at) = self.unit_declares(file, name, true) {
            return Resolution::Declared(at);
        }
        match (self.open_before(file).chain([file])).any(|it| self[it][root(it)].opaque) {
            true => Resolution::UNRESOLVED,
            false => Resolution::Undeclared(Searched::Package),
        }
    }

    /// The files of `file`'s compilation unit before it whose top level may
    /// show it more than [`Design::unit_declares`] tells.
    fn open_before(&self, file: FileId) -> impl Iterator<Item = FileId> + '_ {
        let open = self.unit.iter().flat_map(|unit| &unit.open);
        open.copied().take_while(move |&it| it < file)
    }

    /// What `bind` of `file` binds into.
    pub(crate) fn target(&self, file: FileId, bind: BindId) -> BindTarget {
        self.targets[file.index()][bind.index()]
    }

    pub fn files(&self) -> impl Iterator<Item = (FileId, &Hir)> {
        (self.files.iter().enumerate()).map(|(i, hir)| (FileId(i as u32), &**hir))
    }

    /// The symbol `at` names: one its file's HIR declares, or a net a name
    /// declares by its use, which its file's [`Names`] hold.
    pub fn symbol(&self, at: SymbolRef) -> &Symbol {
        let hir = &self[at.file];
        if at.symbol.index() < hir.symbols.len() {
            return &hir[at.symbol];
        }
        // Only a file's names give out one of its implicit nets, so they
        // are resolved by now.
        let names = self.names[at.file.index()].get();
        (names.and_then(|it| it.implicit_net(at.symbol))).expect("a symbol of its file")
    }

    /// Whether `at` is a net a name declares by its use, which no
    /// declaration is written for.
    pub fn is_implicit(&self, at: SymbolRef) -> bool {
        at.symbol.index() >= self[at.file].symbols.len()
    }

    /// The module, interface or program called `name`.
    pub fn definition(&self, name: &str) -> Option<SymbolRef> {
        self.definitions.get(name).copied()
    }

    /// What a top called `name` builds: the module, interface or program so
    /// called, else the package. A package's name is in a namespace of its
    /// own, so one may share it with a design element, which is the one
    /// built.
    pub fn top(&self, name: &str) -> Option<SymbolRef> {
        self.definition(name).or_else(|| self.package(name))
    }

    /// The definition the instance `at` is of: a module, interface, program
    /// or checker declared in a definition around it, or a checker imported
    /// there, else the one a file declares at its top level. A `bind`'s
    /// instance is looked for where it is bound: in the definition it names,
    /// or where no definition is so named, around the `bind`.
    pub(crate) fn instantiated(&self, at: SymbolRef) -> Option<SymbolRef> {
        let SymbolKind::Instance(instance) = &self.symbol(at).kind else {
            return None;
        };
        let name = &*instance.definition.text;
        if !self.nested.contains(name) {
            return self.definition(name);
        }
        let into = self.bound.get(&at).map(|&bind| self.target(at.file, bind));
        let body = match into {
            Some(
                BindTarget::Definition(it)
                | BindTarget::Instances {
                    definition: Some(it),
                },
            ) => match self.symbol(it).kind {
                SymbolKind::Definition { scope, .. } => Some((it.file, scope)),
                _ => None,
            },
            _ => None,
        };
        let (file, scope) = body.unwrap_or((at.file, self.symbol(at).scope));
        let filter = Filter {
            definition: true,
            ..Filter::default()
        };
        match self.lookup(file, scope, name, filter) {
            Resolution::Declared(found) => Some(found),
            _ => None,
        }
    }

    /// Whether the port `port` is an interface port, and the interface it
    /// names: `None` for a generic one, `interface bus`, which takes any.
    pub(crate) fn interface_port(&self, port: SymbolRef) -> Option<Option<SymbolRef>> {
        let SymbolKind::Port(Port {
            ty:
                Type {
                    kind: TypeKind::Named(named),
                    ..
                },
            ..
        }) = self.symbol(port).kind
        else {
            return None;
        };
        let hir = &self[port.file];
        let named = hir.interface_name(named);
        if let ExprKind::Keyword(INTERFACE_KW) = hir[named].kind {
            return Some(None);
        }
        match self.names(port.file).expr(named) {
            Some(Resolution::Declared(at)) => match self.symbol(at).kind {
                SymbolKind::Definition {
                    keyword: INTERFACE_KW,
                    ..
                } => Some(Some(at)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What `name`, used in `scope` of `file`, refers to, as `filter` has
    /// it: what the scope declares, then what it imports by name and by
    /// wildcard, then in a class what it inherits, then the same in each
    /// scope around it, up to the file's top level, or its compilation
    /// unit's where that holds more files, and past it a module, interface
    /// or program of the design. Where nothing declares
    /// it but what sema cannot see may, it is unknown: an import of a
    /// package no file declares, a class with a base not known, a region
    /// not lowered, a name of `std`, or one a file's opaque top level
    /// spells. The reason is the first of these met, from `scope` out, that
    /// is a region or a package two files declare.
    pub(crate) fn lookup(
        &self,
        file: FileId,
        scope: ScopeId,
        name: &str,
        filter: Filter,
    ) -> Resolution {
        self.lookup_at(file, scope, name, filter, 0)
    }

    /// [`Design::lookup`], `depth` classes and typedefs into finding a
    /// class's base.
    fn lookup_at(
        &self,
        file: FileId,
        scope: ScopeId,
        name: &str,
        filter: Filter,
        depth: usize,
    ) -> Resolution {
        let hir = &self[file];
        let mut unknown = None;
        let mut at = Some(scope);
        while let Some(scope) = at {
            let top_level = scope == hir.root();
            let admits = |at: SymbolRef| {
                let kind = &self.symbol(at).kind;
                (!filter.definition || is_definition(kind))
                    && (!(filter.bound && top_level) || is_definition(kind) || is_type(kind))
            };
            if let Some(object) = filter.object
                && object.call == scope
                && (object.only).is_none_or(|only| only.iter().any(|it| &*it.text == name))
            {
                match object.class.map(|class| self.class_member(class, name)) {
                    Some(Resolution::Undeclared(_)) if !CLASS_METHODS.contains(&name) => {}
                    Some(found @ Resolution::Declared(_)) => return found,
                    _ => unclear(&mut unknown, Reason::Unresolved),
                }
            }
            if let Some(symbol) = self.declared(file, scope, name)
                && !(filter.definition && scope == hir.root())
                && (filter.declared).is_none_or(|declared| declared(scope, symbol))
                && admits(SymbolRef { file, symbol })
            {
                return Resolution::Declared(self.announced(SymbolRef { file, symbol }));
            }
            if top_level
                && let Some(at) = self.unit_declares(file, name, filter.declared.is_none())
                && admits(at)
            {
                return Resolution::Declared(at);
            }
            match self.imported(file, scope, name, 0) {
                found @ Resolution::Declared(at) if admits(at) => return found,
                Resolution::Unknown(why) => unclear(&mut unknown, why.reason()),
                _ => {}
            }
            for file in self.open_before(file).filter(|_| top_level) {
                let root = self[file].root();
                match self.imported(file, root, name, 0) {
                    found @ Resolution::Declared(at) if admits(at) => return found,
                    Resolution::Unknown(why) => unclear(&mut unknown, why.reason()),
                    _ => {}
                }
                if self[file][root].opaque {
                    unclear(&mut unknown, self.opaque_in(file, root));
                }
            }
            if hir[scope].kind == ScopeKind::Class
                && let Some(owner) = hir[scope].owner
            {
                let class = SymbolRef {
                    file,
                    symbol: owner,
                };
                let found = match depth < BASE_DEPTH {
                    true => self.inherited_at(class, name, depth + 1),
                    false => Resolution::UNRESOLVED,
                };
                match found {
                    found @ Resolution::Declared(at) if admits(at) => return found,
                    Resolution::Unknown(why) => unclear(&mut unknown, why.reason()),
                    _ => {}
                }
            }
            if hir[scope].opaque {
                unclear(&mut unknown, self.opaque_in(file, scope));
            }
            at = hir[scope].parent;
        }
        if let Some(definition) = self.definition(name) {
            return Resolution::Declared(definition);
        }
        if let Some(&(file, opaque)) = self.opaque.get(name) {
            unclear(&mut unknown, Reason::Opaque(file, opaque));
        }
        if STD.contains(&name) {
            match self.member_of("std", name, 0) {
                found @ Resolution::Declared(_) if !filter.definition => return found,
                _ => unclear(&mut unknown, Reason::Unresolved),
            }
        }
        match unknown {
            Some(why) => Resolution::unknown(why),
            None => Resolution::Undeclared(Searched::Scopes),
        }
    }

    /// What the name of `symbol` refers to around the scope that declares
    /// it: a declaration in a scope above, or what a wildcard import brings
    /// in, there or above. That is what `symbol` hides.
    pub fn hidden_by(&self, symbol: SymbolRef) -> Option<SymbolRef> {
        let hir = &self[symbol.file];
        let declared = self.symbol(symbol);
        let (name, scope) = (&declared.name.text, declared.scope);
        let found = match (
            self.imported(symbol.file, scope, name, 0),
            hir[scope].parent,
        ) {
            (found @ Resolution::Declared(_), _) => found,
            (_, Some(parent)) => self.lookup(symbol.file, parent, name, Filter::default()),
            _ => return None,
        };
        match found {
            Resolution::Declared(found) => Some(found),
            _ => None,
        }
    }

    pub fn package(&self, name: &str) -> Option<SymbolRef> {
        self.packages.get(name).copied()
    }

    /// What `scope` of `file` imports as `name`: by name first, then by
    /// wildcard.
    pub(crate) fn imported(
        &self,
        file: FileId,
        scope: ScopeId,
        name: &str,
        depth: usize,
    ) -> Resolution {
        let imports = || {
            self[file][scope]
                .members
                .iter()
                .filter_map(|member| match member {
                    Member::Import(import) if !import.export => Some(import),
                    _ => None,
                })
        };
        let by_name =
            imports().find(|import| import.item.as_ref().is_some_and(|it| &*it.text == name));
        if let Some(import) = by_name {
            // An item its package lacks is the import's error, not the use's.
            return match self.member_of(&import.package.text, name, depth) {
                Resolution::Undeclared(_) => Resolution::UNRESOLVED,
                found => found,
            };
        }
        let mut unknown = None;
        for import in imports().filter(|import| import.item.is_none()) {
            match self.member_of(&import.package.text, name, depth) {
                Resolution::Undeclared(_) => {}
                Resolution::Unknown(why) => unclear(&mut unknown, why.reason()),
                found => return found,
            }
        }
        match unknown {
            Some(why) => Resolution::unknown(why),
            None => Resolution::Undeclared(Searched::Scopes),
        }
    }

    /// What `package::name` refers to: what the package declares, or
    /// exports. The built-in `std` has the members the standard gives it,
    /// none of them modelled but what a file that stands for it declares.
    pub(crate) fn member_of(&self, package: &str, name: &str, depth: usize) -> Resolution {
        let Some(at) = self.package(package) else {
            return match package {
                "std" if !STD.contains(&name) => Resolution::Undeclared(Searched::Package),
                _ => Resolution::UNRESOLVED,
            };
        };
        let hir = &self[at.file];
        let SymbolKind::Definition { scope, .. } = hir[at.symbol].kind else {
            return Resolution::UNRESOLVED;
        };
        if let Some(symbol) = self.declared(at.file, scope, name) {
            return Resolution::Declared(SymbolRef {
                file: at.file,
                symbol,
            });
        }
        if depth == EXPORT_DEPTH {
            return Resolution::UNRESOLVED;
        }
        let mut unknown = None;
        if self.is_ambiguous(package) {
            unknown = Some(Reason::Twice(at));
        } else if hir[scope].opaque {
            unknown = Some(self.opaque_in(at.file, scope));
        }
        for member in &hir[scope].members {
            match member {
                // `export *::*` exports whatever the package imports; `export
                // p::*` and `export p::name` what it imports from `p`.
                Member::Import(export) if export.export => {
                    let found = match (&*export.package.text, &export.item) {
                        ("*", _) => self.imported(at.file, scope, name, depth + 1),
                        (_, Some(item)) if &*item.text != name => continue,
                        (from, _) => self.member_of(from, name, depth + 1),
                    };
                    match found {
                        Resolution::Undeclared(_) => {}
                        Resolution::Unknown(why) => unclear(&mut unknown, why.reason()),
                        found => return found,
                    }
                }
                _ => {}
            }
        }
        match unknown {
            Some(why) => Resolution::unknown(why),
            None if package == "std" && STD.contains(&name) => Resolution::UNRESOLVED,
            None => Resolution::Undeclared(Searched::Package),
        }
    }

    /// Why what `scope` of `file`, an opaque one, does not declare is
    /// unknown: the first region it holds.
    fn opaque_in(&self, file: FileId, scope: ScopeId) -> Reason {
        match self[file].first_opaque(scope) {
            Some(opaque) => Reason::Opaque(file, opaque),
            None => Reason::Unresolved,
        }
    }

    /// Whether a region some file leaves opaque at its top level spells
    /// `name`, which may be a module or package it declares.
    pub(crate) fn spelled_opaque(&self, name: &str) -> bool {
        self.opaque.contains_key(name)
    }

    /// Whether more than one file declares the module, interface or program
    /// `name`, which one a compiler keeps being a guess.
    pub(crate) fn is_declared_twice(&self, name: &str) -> bool {
        self.twice.contains(name)
    }

    /// Whether a `bind` adds the instance `at`.
    pub(crate) fn is_bound(&self, at: SymbolRef) -> bool {
        self.bound.contains_key(&at)
    }

    /// Whether a `bind` adds an instance called `name`, to whatever it
    /// binds into.
    pub(crate) fn is_bound_name(&self, name: &str) -> bool {
        (self.bound.keys()).any(|&at| &*self.symbol(at).name.text == name)
    }

    /// Whether more than one file declares the package `name`.
    pub fn is_ambiguous(&self, package: &str) -> bool {
        self.ambiguous.contains(package)
    }

    /// What each name `file` uses refers to, resolved once however often
    /// it is asked, from any thread.
    pub fn names(&self, file: FileId) -> &Names {
        self.names[file.index()].get_or_init(|| Resolver::new(self, file).run())
    }

    /// `name` as a member of `class`: one it declares, or inherits.
    pub(crate) fn class_member(&self, class: SymbolRef, name: &str) -> Resolution {
        let SymbolKind::Class(Class { scope, .. }) = self.symbol(class).kind else {
            return Resolution::UNRESOLVED;
        };
        if let Some(symbol) = self.declared(class.file, scope, name) {
            return Resolution::Declared(SymbolRef {
                file: class.file,
                symbol,
            });
        }
        if self[class.file][scope].opaque {
            return Resolution::unknown(self.opaque_in(class.file, scope));
        }
        self.inherited(class, name)
    }

    /// The constructor `class` declares, if it does.
    pub fn constructor(&self, class: SymbolRef) -> Option<SymbolRef> {
        let SymbolKind::Class(Class { scope, .. }) = self.symbol(class).kind else {
            return None;
        };
        let file = class.file;
        let symbol = self.declared(file, scope, "new")?;
        matches!(self[file][symbol].kind, SymbolKind::Subroutine { .. })
            .then_some(SymbolRef { file, symbol })
    }

    /// `name` as a member `class` inherits from the classes it extends;
    /// unknown where one of them is not known, or holds what is not lowered.
    pub(crate) fn inherited(&self, class: SymbolRef, name: &str) -> Resolution {
        self.inherited_at(class, name, 0)
    }

    /// [`Design::inherited`], `depth` classes and typedefs into finding
    /// another's base.
    fn inherited_at(&self, class: SymbolRef, name: &str, depth: usize) -> Resolution {
        let searched = Searched::Class(class);
        let mut class = class;
        for _ in 0..BASE_DEPTH {
            let base = match self.base(class, depth) {
                Base::None => return Resolution::Undeclared(searched),
                Base::Unknown => return Resolution::UNRESOLVED,
                Base::Class(base) => base,
            };
            let SymbolKind::Class(Class { scope, .. }) = self.symbol(base).kind else {
                return Resolution::UNRESOLVED;
            };
            if let Some(symbol) = self.declared(base.file, scope, name) {
                return Resolution::Declared(SymbolRef {
                    file: base.file,
                    symbol,
                });
            }
            if self[base.file][scope].opaque {
                return Resolution::unknown(self.opaque_in(base.file, scope));
            }
            class = base;
        }
        Resolution::UNRESOLVED
    }

    /// Whether `class` is `base`, or extends it, through however many
    /// classes; `None` where one of them is not known, or implements an
    /// interface class, whose own bases are not followed.
    pub(crate) fn extends(&self, class: SymbolRef, base: SymbolRef) -> Option<bool> {
        let mut class = class;
        for _ in 0..BASE_DEPTH {
            if class == base {
                return Some(true);
            }
            let SymbolKind::Class(Class { implements, .. }) = &self.symbol(class).kind else {
                return None;
            };
            if !implements.is_empty() {
                return None;
            }
            class = match self.base(class, 0) {
                Base::None => return Some(false),
                Base::Unknown => return None,
                Base::Class(base) => base,
            };
        }
        None
    }

    /// The classes `class` extends and implements, those that are known.
    pub(crate) fn bases(&self, class: SymbolRef) -> Vec<SymbolRef> {
        let SymbolKind::Class(Class { implements, .. }) = &self.symbol(class).kind else {
            return Vec::new();
        };
        let scope = self.symbol(class).scope;
        let implemented = implements.iter().map(|ty| match ty.kind {
            TypeKind::Named(name) => self.class_named(class.file, scope, name, 0, &mut 0),
            _ => Base::Unknown,
        });
        (std::iter::once(self.base(class, 0)).chain(implemented))
            .filter_map(|base| match base {
                Base::Class(base) => Some(base),
                _ => None,
            })
            .collect()
    }

    /// The class `class` extends, its name found from where `class` is
    /// declared, `depth` classes and typedefs in.
    fn base(&self, class: SymbolRef, depth: usize) -> Base {
        let SymbolKind::Class(Class {
            extends: Some((base, _)),
            ..
        }) = &self.symbol(class).kind
        else {
            return Base::None;
        };
        match base.kind {
            TypeKind::Named(name) => {
                self.class_named(class.file, self.symbol(class).scope, name, depth, &mut 0)
            }
            _ => Base::Unknown,
        }
    }

    /// The class `at` is, or a typedef of names, as `type_id` in
    /// `T::type_id::create()`.
    pub(crate) fn class_at(&self, at: SymbolRef) -> Option<SymbolRef> {
        match &self.symbol(at).kind {
            SymbolKind::Class(_) => Some(at),
            SymbolKind::Typedef(Type {
                kind: TypeKind::Named(name),
                dims,
                packed,
            }) if dims.len() == *packed => {
                match self.class_named(at.file, self.symbol(at).scope, *name, 0, &mut 0) {
                    Base::Class(class) => Some(class),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The class a handle holds, `selects` of its elements in: a port, net
    /// or variable whose type names one, directly or through typedefs, and
    /// with as many unpacked dimensions. With fewer selects, it is an array
    /// of handles, whose members are its methods.
    pub(crate) fn class_of(&self, handle: SymbolRef, selects: Option<usize>) -> Option<SymbolRef> {
        let (SymbolKind::Port(Port { ty, .. })
        | SymbolKind::Variable(Data { ty, .. })
        | SymbolKind::Net(Data { ty, .. })) = &self.symbol(handle).kind
        else {
            return None;
        };
        let TypeKind::Named(name) = ty.kind else {
            return None;
        };
        let mut unpacked = ty.dims.len() - ty.packed;
        match self.class_named(
            handle.file,
            self.symbol(handle).scope,
            name,
            0,
            &mut unpacked,
        ) {
            Base::Class(class) if selects == Some(unpacked) => Some(class),
            _ => None,
        }
    }

    /// The array whose index `base.name`, written in `file`, asks for: that
    /// of the array method whose iterator `base` is, if `name` is its index
    /// method, `index` unless the call names another.
    pub(crate) fn indexed(&self, file: FileId, base: ExprId, name: &str) -> Option<ExprId> {
        let Some(Resolution::Declared(at)) = self.names(file).expr(base) else {
            return None;
        };
        let SymbolKind::Iterator(Some(array)) = self.symbol(at).kind else {
            return None;
        };
        // A `with`'s scope declares its iterator, then the index method if
        // the call names one.
        let hir = &self[at.file];
        let index = match hir[self.symbol(at).scope].members.get(1) {
            Some(Member::Declare(index)) => &*hir[*index].name.text,
            _ => "index",
        };
        (name == index).then_some(array)
    }

    /// The class `expr`, a type's name in `file`, names from `scope`;
    /// `unpacked` counts the unpacked dimensions of the typedefs it goes
    /// through. `depth` counts those so far, and the classes whose base was
    /// looked for to get here, which a class's base named by what an outer
    /// class inherits takes.
    fn class_named(
        &self,
        file: FileId,
        scope: ScopeId,
        expr: ExprId,
        depth: usize,
        unpacked: &mut usize,
    ) -> Base {
        let hir = &self[file];
        let found = match &hir[expr].kind {
            ExprKind::Name(name) => self.lookup_at(file, scope, name, Filter::default(), depth),
            ExprKind::Scoped { base, name } => match &hir[*base].kind {
                ExprKind::Name(package) => self.member_of(package, &name.text, 0),
                _ => Resolution::UNRESOLVED,
            },
            // `B #(T)`.
            ExprKind::Call { callee, .. } => {
                return self.class_named(file, scope, *callee, depth, unpacked);
            }
            _ => Resolution::UNRESOLVED,
        };
        let Resolution::Declared(at) = found else {
            return Base::Unknown;
        };
        match &self.symbol(at).kind {
            SymbolKind::Class(_) => Base::Class(at),
            SymbolKind::Typedef(Type {
                kind: TypeKind::Named(name),
                dims,
                packed,
            }) if depth < BASE_DEPTH => {
                *unpacked += dims.len() - packed;
                self.class_named(at.file, self.symbol(at).scope, *name, depth + 1, unpacked)
            }
            _ => Base::Unknown,
        }
    }

    /// The modport the declaration of `at` names, `bus_if.mp bus`, of the
    /// interface it names: an interface port's, or a virtual interface's.
    pub(crate) fn modport_of(&self, at: SymbolRef) -> Option<SymbolRef> {
        if self.is_implicit(at) {
            return None;
        }
        let (SymbolKind::Port(Port { ty, .. }) | SymbolKind::Variable(Data { ty, .. })) =
            &self.symbol(at).kind
        else {
            return None;
        };
        let TypeKind::Named(named) = ty.kind else {
            return None;
        };
        let ExprKind::Member { base, name } = &self[at.file][named].kind else {
            return None;
        };
        let interface = self[at.file].interface_name(*base);
        let Some(Resolution::Declared(interface)) = self.names(at.file).expr(interface) else {
            return None;
        };
        let SymbolKind::Definition {
            keyword: INTERFACE_KW,
            scope,
            ..
        } = self.symbol(interface).kind
        else {
            return None;
        };
        let file = interface.file;
        let symbol = self.declared(file, scope, &name.text)?;
        matches!(self[file][symbol].kind, SymbolKind::Modport(_))
            .then_some(SymbolRef { file, symbol })
    }

    /// The symbol `name` declares directly in `scope` of `file`.
    pub(crate) fn declared(&self, file: FileId, scope: ScopeId, name: &str) -> Option<SymbolId> {
        self.tables[file.index()][scope.index()].get(name).copied()
    }

    /// The other generate blocks named as `block` is in its scope, the
    /// other arms of its construct, of which one is built.
    pub(crate) fn arms(&self, block: SymbolRef) -> &[SymbolId] {
        self.arms.get(&block).map_or(&[], |it| &**it)
    }

    /// The name `expr`, written in `file`, ends with as a scope of the
    /// hierarchy, once the selects after it and a modport of what they
    /// select are taken off: `bus` of `bus[1].mp`, `u.bus` of `u.bus[0]`.
    /// With it, the selects taken off, the one right after the name first.
    pub(crate) fn head(&self, file: FileId, expr: ExprId) -> (ExprId, Vec<ExprId>) {
        let hir = &self[file];
        let modport = |expr: ExprId| match self.names(file).expr(expr) {
            Some(Resolution::Declared(at)) => {
                matches!(self.symbol(at).kind, SymbolKind::Modport(_))
            }
            _ => false,
        };
        let mut head = expr;
        let mut selects = Vec::new();
        loop {
            head = match hir[head].kind {
                ExprKind::Select { base, .. } => {
                    selects.push(head);
                    base
                }
                ExprKind::Member { base, .. } if modport(head) => base,
                _ => break,
            };
        }
        selects.reverse();
        (head, selects)
    }
}

/// What `bind` binds into, given the design's `definitions`.
fn bind_target(definitions: &FxHashMap<Box<str>, SymbolRef>, bind: &Bind) -> BindTarget {
    let Some(target) = &bind.target else {
        return BindTarget::Instances { definition: None };
    };
    match (definitions.get(&target.text), bind.chosen) {
        (Some(&definition), false) => BindTarget::Definition(definition),
        (Some(&definition), true) => BindTarget::Instances {
            definition: Some(definition),
        },
        (None, false) => BindTarget::Instances { definition: None },
        (None, true) => BindTarget::Undeclared,
    }
}

/// Whether a declaration of `kind` announces another that stands in for it:
/// a forward typedef, or an `extern` definition.
fn announces(kind: &SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Forward
            | SymbolKind::Definition {
                prototype: true,
                ..
            }
    )
}

/// Whether a declaration of `kind` is one an instance can be of.
fn is_definition(kind: &SymbolKind) -> bool {
    matches!(kind, SymbolKind::Definition { keyword, .. } if *keyword != PACKAGE_KW)
}

impl Index<FileId> for Design {
    type Output = Hir;

    fn index(&self, file: FileId) -> &Hir {
        &self.files[file.index()]
    }
}

/// Whether a declaration of `kind` is a type.
fn is_type(kind: &SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Typedef(_)
            | SymbolKind::Forward
            | SymbolKind::Class(_)
            | SymbolKind::Parameter(Parameter { is_type: true, .. })
    )
}

/// Notes one more reason a name is unknown: the first that names a cause is
/// kept.
fn unclear(unknown: &mut Option<Reason>, why: Reason) {
    if matches!(unknown, None | Some(Reason::Unresolved)) {
        *unknown = Some(why);
    }
}

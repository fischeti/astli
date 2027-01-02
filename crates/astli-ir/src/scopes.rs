//! The scopes a module is flattened from, and the signals each declares.
//!
//! An interface's body is shared by its instances, and by the ports
//! connected to one, so a frame alone does not tell whose signal a name is:
//! each instance and each port is a scope of its own here.

use astli_sema::{
    Built, Elaboration, ExprId, ExprKind, FileId, Member, Resolution, ScopeId, SymbolKind,
    SymbolRef, Ty, Value,
};
use astli_syntax::SyntaxKind::*;
use astli_syntax::spelled_name;
use rustc_hash::FxHashMap;

use crate::lower::Modules;
use crate::{Direction, Port, Signal, SignalId};

/// A scope of a module, by its place in [`Scopes::all`].
pub(crate) type At = usize;

pub(crate) struct Scope {
    /// The frame whose names it holds.
    pub frame: usize,
    /// The scope around it, whose names it sees too: none for an interface,
    /// which sees only its own.
    pub parent: Option<At>,
    /// What stands before a name in it.
    pub prefix: Box<str>,
    /// Whether what it holds is part of the module, as it is not of the
    /// interface a port is connected to.
    pub inside: bool,
    children: FxHashMap<Box<str>, At>,
    /// Each array of interfaces, and each loop's blocks, by name: the index
    /// and the scope of each, an array's from its left bound to its right.
    arrays: FxHashMap<Box<str>, Vec<(i64, At)>>,
}

/// What an expression names as a scope.
#[derive(Debug, Clone)]
pub(crate) enum Named {
    One(At),
    Many(Vec<(i64, At)>),
}

/// The port of a definition that a port of the module stands for.
#[derive(Debug, Clone)]
pub(crate) struct PortOf {
    pub symbol: SymbolRef,
    /// For a signal of an interface: which element of the port it is of,
    /// from an array's left bound, and its name there.
    pub through: Option<(usize, Box<str>)>,
}

pub(crate) struct Scopes<'a> {
    pub elaboration: &'a Elaboration,
    pub built: &'a Built,
    pub modules: &'a Modules<'a>,
    pub all: Vec<Scope>,
    pub signals: Vec<Signal>,
    pub ports: Vec<Port>,
    pub port_of: Vec<PortOf>,
    declared: FxHashMap<(At, SymbolRef), SignalId>,
    named: FxHashMap<Box<str>, SignalId>,
}

/// How an interface is declared into a module.
#[derive(Clone, Copy)]
enum View<'v> {
    /// As an instance, which is part of it.
    Inside,
    /// As the element `usize` of the port `SymbolRef`, whose modport gives
    /// each signal's direction.
    Port(
        SymbolRef,
        usize,
        &'v str,
        Option<&'v FxHashMap<SymbolRef, Direction>>,
    ),
}

impl<'a> Scopes<'a> {
    /// The scopes of the body `built`'s `frame` is, its ports' only where
    /// `ports_only`.
    pub fn new(modules: &'a Modules<'a>, frame: usize, ports_only: bool) -> Scopes<'a> {
        let (elaboration, built) = (modules.elaboration, modules.built);
        let mut scopes = Scopes {
            elaboration,
            built,
            modules,
            all: Vec::new(),
            signals: Vec::new(),
            ports: Vec::new(),
            port_of: Vec::new(),
            declared: FxHashMap::default(),
            named: FxHashMap::default(),
        };
        let root = scopes.scope(frame, None, "".into(), true);
        scopes.definition_ports(root);
        if !ports_only {
            scopes.contents(root);
            scopes.connect_interfaces();
        }
        scopes
    }

    fn scope(&mut self, frame: usize, parent: Option<At>, prefix: Box<str>, inside: bool) -> At {
        self.all.push(Scope {
            frame,
            parent,
            prefix,
            inside,
            children: FxHashMap::default(),
            arrays: FxHashMap::default(),
        });
        self.all.len() - 1
    }

    /// Adds the scope `name` of `at`, and to an array where `name` ends in
    /// an index.
    fn add_child(&mut self, at: At, name: &str, child: At) {
        self.all[at].children.insert(name.into(), child);
        if let Some((array, index)) = name.strip_suffix(']').and_then(|it| it.rsplit_once('['))
            && let Ok(index) = index.parse()
        {
            let elements = self.all[at].arrays.entry(array.into()).or_default();
            elements.push((index, child));
        }
    }

    fn signal(&mut self, at: At, symbol: SymbolRef, ty: Ty) -> SignalId {
        let design = self.elaboration.design();
        let kind = &design.symbol(symbol).kind;
        let net = match kind {
            SymbolKind::Net(_) => true,
            // An output with a data type and no net type is a variable, and
            // an interface's signal is what it is there.
            SymbolKind::Port(port) => match port.direction {
                Some(OUTPUT_KW) => {
                    !matches!(port.keyword, None | Some(VAR_KW))
                        || matches!(port.ty.kind, astli_sema::TypeKind::Implicit { .. })
                }
                Some(REF_KW) => false,
                _ => port.keyword != Some(VAR_KW),
            },
            _ => false,
        };
        let name = spelled_name(&design.symbol(symbol).name.text);
        let name: Box<str> = format!("{}{name}", self.all[at].prefix).into();
        let id = SignalId(self.signals.len() as u32);
        self.declared.insert((at, symbol), id);
        self.named.insert(name.clone(), id);
        self.signals.push(Signal {
            name,
            net,
            ty,
            declared: symbol,
        });
        id
    }

    fn file_and_scope(&self, at: At) -> (FileId, ScopeId) {
        let frame = &self.built.frames()[self.all[at].frame];
        (frame.file, frame.scope)
    }

    /// The ports of the definition `at` is the body of.
    fn port_symbols(&self, at: At) -> Vec<SymbolRef> {
        let (file, scope) = self.file_and_scope(at);
        let hir = &self.elaboration.design()[file];
        let owner = hir[scope].owner.map(|owner| &hir[owner].kind);
        match owner {
            Some(SymbolKind::Definition { ports, .. }) => (ports.iter())
                .map(|&symbol| SymbolRef { file, symbol })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn body(&self, at: At) -> astli_sema::BodyId {
        self.built.frames()[self.all[at].frame].body
    }

    /// The module's own ports, an interface's as those of its signals.
    fn definition_ports(&mut self, root: At) {
        for port in self.port_symbols(root) {
            let ty = self.elaboration.type_of(self.body(root), port.symbol);
            let name = &self.elaboration.design().symbol(port).name.text;
            let name = spelled_name(name).into_owned();
            let elements = interfaces(&ty);
            if elements.is_empty() {
                if self.elaboration.interface_port(port).is_none() {
                    let direction = direction(self.elaboration, port);
                    let signal = self.signal(root, port, ty);
                    self.ports.push(Port { signal, direction });
                    self.port_of.push(PortOf {
                        symbol: port,
                        through: None,
                    });
                }
                continue;
            }
            for (element, (index, interface)) in elements.into_iter().enumerate() {
                let Some(frame) = self.built.frame_of(interface.body) else {
                    continue;
                };
                let name = match index {
                    Some(index) => format!("{name}[{index}]"),
                    None => name.clone(),
                };
                let listed = (interface.modport.as_deref())
                    .map(|modport| self.modport(interface.definition, modport));
                let view = View::Port(port, element, "", listed.as_ref());
                self.interface(root, &name, frame, view, &mut Vec::new());
            }
        }
    }

    /// The direction of each signal `modport` of `interface` lists.
    fn modport(&self, interface: SymbolRef, modport: &str) -> FxHashMap<SymbolRef, Direction> {
        let hir = &self.elaboration.design()[interface.file];
        let names = self.elaboration.names(interface.file);
        let SymbolKind::Definition { scope, .. } = hir[interface.symbol].kind else {
            return FxHashMap::default();
        };
        let items = hir[scope].members.iter().find_map(|member| match member {
            Member::Declare(symbol) if &*hir[*symbol].name.text == modport => {
                match &hir[*symbol].kind {
                    SymbolKind::Modport(items) => Some(items),
                    _ => None,
                }
            }
            _ => None,
        });
        (items.into_iter().flatten())
            .filter_map(|item| {
                let direction = match item.direction {
                    INPUT_KW => Direction::Input,
                    OUTPUT_KW => Direction::Output,
                    INOUT_KW => Direction::Inout,
                    REF_KW => Direction::Ref,
                    _ => return None,
                };
                match names.expr(item.value) {
                    Some(Resolution::Declared(symbol)) => Some((symbol, direction)),
                    _ => None,
                }
            })
            .collect()
    }

    /// Declares an interface whose body is `frame` as `name` in `at`, below
    /// the interfaces whose frames `above` holds.
    fn interface(
        &mut self,
        at: At,
        name: &str,
        frame: usize,
        view: View,
        above: &mut Vec<usize>,
    ) -> Option<At> {
        // One that holds itself never ends.
        if above.contains(&frame) {
            return None;
        }
        above.push(frame);
        let prefix = format!("{}{name}.", self.all[at].prefix).into();
        let inside = matches!(view, View::Inside);
        let scope = self.scope(frame, None, prefix, inside);
        self.add_child(at, name, scope);
        for port in self.port_symbols(scope) {
            if self.elaboration.interface_port(port).is_none() {
                let ty = self.elaboration.type_of(self.body(scope), port.symbol);
                self.member(scope, port, ty, view, "");
            }
        }
        self.declarations(scope, view, "", above);
        above.pop();
        Some(scope)
    }

    /// Declares `symbol` of an interface or a block in `at`, named `within`
    /// and its own name below the port it is of, if it is of one.
    fn member(&mut self, at: At, symbol: SymbolRef, ty: Ty, view: View, within: &str) {
        let View::Port(port, element, base, listed) = view else {
            self.signal(at, symbol, ty);
            return;
        };
        let direction = match listed {
            None => Direction::Inout,
            Some(listed) => match listed.get(&symbol) {
                Some(&direction) => direction,
                None => return,
            },
        };
        let name = &self.elaboration.design().symbol(symbol).name.text;
        let through = format!("{base}{within}{}", spelled_name(name)).into();
        let signal = self.signal(at, symbol, ty);
        self.ports.push(Port { signal, direction });
        self.port_of.push(PortOf {
            symbol: port,
            through: Some((element, through)),
        });
    }

    /// Everything the module holds but its ports.
    fn contents(&mut self, root: At) {
        self.declarations(root, View::Inside, "", &mut Vec::new());
    }

    /// Declares the nets and variables of `at`, the generate blocks in it
    /// and the interfaces it instantiates.
    fn declarations(&mut self, at: At, view: View, within: &str, above: &mut Vec<usize>) {
        let elaboration = self.elaboration;
        let design = elaboration.design();
        let (file, scope) = self.file_and_scope(at);
        let body = self.body(at);
        let hir = &design[file];
        let written = hir[scope].members.iter().filter_map(|member| match member {
            Member::Declare(symbol) => Some(*symbol),
            _ => None,
        });
        let implicit = (elaboration.names(file).implicit())
            .filter(|(_, symbol)| symbol.scope == scope)
            .map(|(symbol, _)| symbol);
        for symbol in implicit.chain(written) {
            let symbol = SymbolRef { file, symbol };
            if matches!(
                design.symbol(symbol).kind,
                SymbolKind::Net(_) | SymbolKind::Variable(_)
            ) {
                let ty = elaboration.type_of(body, symbol.symbol);
                self.member(at, symbol, ty, view, within);
            }
        }
        let modules = self.modules;
        for &block in &modules.blocks[self.all[at].frame] {
            let name = &self.built.frames()[block].name;
            let prefix = format!("{}{name}.", self.all[at].prefix).into();
            let inner = self.scope(block, Some(at), prefix, self.all[at].inside);
            self.add_child(at, name, inner);
            let within = format!("{within}{name}.");
            self.declarations(inner, view, &within, above);
        }
        // A modport lists none of what an interface in this one holds.
        if let View::Port(_, _, _, Some(_)) = view {
            return;
        }
        for child in elaboration.children(body).iter() {
            let astli_sema::ChildKind::Instance {
                definition,
                body,
                dims: Some(dims),
                certain: true,
                ..
            } = &child.kind
            else {
                continue;
            };
            let Some(frame) = (self.built.frame_of(*body)).filter(|_| {
                matches!(
                    design.symbol(*definition).kind,
                    SymbolKind::Definition {
                        keyword: INTERFACE_KW,
                        ..
                    }
                )
            }) else {
                continue;
            };
            let names: Vec<String> = match dims[..] {
                [] => vec![child.name.to_string()],
                [(left, right)] => (between(left, right))
                    .map(|index| format!("{}[{index}]", child.name))
                    .collect(),
                _ => continue,
            };
            for name in names {
                let base = match view {
                    View::Port(_, _, base, _) => format!("{base}{within}{name}."),
                    View::Inside => String::new(),
                };
                let view = match view {
                    View::Port(port, element, _, listed) => {
                        View::Port(port, element, &base, listed)
                    }
                    View::Inside => View::Inside,
                };
                self.interface(at, &name, frame, view, above);
            }
        }
    }

    /// Gives each interface port of an interface instance the scope it is
    /// connected to.
    fn connect_interfaces(&mut self) {
        for at in 0..self.all.len() {
            for child in self.elaboration.children(self.body(at)).iter() {
                let astli_sema::ChildKind::Instance { symbol, .. } = child.kind else {
                    continue;
                };
                let inner: Vec<At> = match self.child(at, &child.name) {
                    Some(Named::One(inner)) => vec![inner],
                    Some(Named::Many(all)) => all.into_iter().map(|(_, inner)| inner).collect(),
                    None => continue,
                };
                for (port, bound) in self.elaboration.connections(symbol) {
                    let Some(&first) = inner.first() else {
                        continue;
                    };
                    let (file, _) = self.file_and_scope(first);
                    let port = SymbolRef { file, symbol: port };
                    if self.elaboration.interface_port(port).is_none() {
                        continue;
                    }
                    let Some(Named::One(to)) = self.bound(at, symbol.file, bound) else {
                        continue;
                    };
                    let name = &self.elaboration.design().symbol(port).name.text;
                    let name = spelled_name(name).into_owned();
                    for &inner in &inner {
                        self.add_child(inner, &name, to);
                    }
                }
            }
        }
    }

    /// The scope a connection written in `file` names, seen from `at`.
    pub fn bound(&self, at: At, file: FileId, bound: astli_sema::Bound) -> Option<Named> {
        match bound {
            astli_sema::Bound::Expr(expr) => self.name(at, file, expr),
            astli_sema::Bound::Name(Resolution::Declared(symbol), _) => {
                self.around(at, &self.elaboration.design().symbol(symbol).name.text)
            }
            astli_sema::Bound::Name(..) => None,
        }
    }

    /// The scope `name` directly in `at`, or an array of them.
    pub fn child(&self, at: At, name: &str) -> Option<Named> {
        let scope = &self.all[at];
        let one = scope.children.get(name).copied().map(Named::One);
        one.or_else(|| scope.arrays.get(name).cloned().map(Named::Many))
    }

    /// The scope `name` is in `at` or the nearest scope around it.
    fn around(&self, at: At, name: &str) -> Option<Named> {
        let name = spelled_name(name);
        self.outward(at).find_map(|at| self.child(at, &name))
    }

    /// `at` and each scope around it.
    pub fn outward(&self, at: At) -> impl Iterator<Item = At> {
        std::iter::successors(Some(at), |&at| self.all[at].parent)
    }

    /// The scope `expr`, written in `file`, names as seen from `at`: a
    /// generate block, an interface or a modport of one, or an array of
    /// either. `None` where it is none of the module's.
    pub fn name(&self, at: At, file: FileId, expr: ExprId) -> Option<Named> {
        let design = self.elaboration.design();
        match &design[file][expr].kind {
            ExprKind::Name(name) => self.around(at, name),
            ExprKind::Member { base, name } => {
                let of = self.name(at, file, *base)?;
                if let Some(Resolution::Declared(symbol)) = self.elaboration.names(file).expr(expr)
                    && let SymbolKind::Modport(_) = design.symbol(symbol).kind
                {
                    return Some(of);
                }
                match of {
                    Named::One(of) => self.child(of, &spelled_name(&name.text)),
                    Named::Many(_) => None,
                }
            }
            ExprKind::Select { base, index, range } => {
                let Named::Many(elements) = self.name(at, file, *base)? else {
                    return None;
                };
                // Written in `file`, which is not the module's where a `bind`
                // is, and evaluated in the module.
                let walked = self.elaboration.walk_in(self.body(at), file);
                let constant = |expr| match walked.eval(expr) {
                    Value::Bits(bits) => bits.to_i64(),
                    _ => None,
                };
                let first = constant(*index)?;
                let Some((op, end)) = *range else {
                    let found = elements.iter().find(|(it, _)| *it == first);
                    return found.map(|&(_, at)| Named::One(at));
                };
                let end = constant(end)?;
                let last = match op {
                    COLON => end,
                    PLUS_COLON => first.checked_add(end.checked_sub(1)?)?,
                    MINUS_COLON => first.checked_sub(end.checked_sub(1)?)?,
                    _ => return None,
                };
                let taken = first.min(last)..=first.max(last);
                Some(Named::Many(
                    (elements.into_iter())
                        .filter(|(it, _)| taken.contains(it))
                        .collect(),
                ))
            }
            _ => None,
        }
    }

    /// The scope whose frame declares `symbol`, `at` or one around it.
    pub fn declaring(&self, at: At, symbol: SymbolRef) -> Option<At> {
        let scope = self.elaboration.design().symbol(symbol).scope;
        (self.outward(at)).find(|&at| self.file_and_scope(at) == (symbol.file, scope))
    }

    /// The signal `symbol` is in `at`, the scope declaring it.
    pub fn signal_of(&self, at: At, symbol: SymbolRef) -> Option<SignalId> {
        self.declared.get(&(at, symbol)).copied()
    }

    /// The signal called `name` in the scope `at`.
    pub fn signal_named(&self, at: At, name: &str) -> Option<SignalId> {
        let name = format!("{}{name}", self.all[at].prefix);
        self.named.get(&*name).copied()
    }

    /// The net or variable that `expr`, written in `file`, names as seen
    /// from `at`, through the blocks and interfaces it goes through.
    pub fn signal_at(&self, at: At, file: FileId, expr: ExprId) -> Option<SignalId> {
        let found = match self.elaboration.names(file).expr(expr) {
            Some(Resolution::Declared(symbol)) => Some(symbol),
            _ => None,
        };
        match &self.elaboration.design()[file][expr].kind {
            ExprKind::Member { base, name } => {
                let Named::One(of) = self.name(at, file, *base)? else {
                    return None;
                };
                match found.and_then(|symbol| self.signal_of(of, symbol)) {
                    Some(signal) => Some(signal),
                    // Only the body says what a generic interface port's
                    // member is.
                    None => self.signal_named(of, &spelled_name(&name.text)),
                }
            }
            _ => self.signal_of(self.declaring(at, found?)?, found?),
        }
    }

    /// Adds the net `name`, which no source declares, for the port
    /// `declared`.
    pub fn between(&mut self, name: Box<str>, ty: Ty, declared: SymbolRef) -> SignalId {
        self.signals.push(Signal {
            name,
            net: true,
            ty,
            declared,
        });
        SignalId(self.signals.len() as u32 - 1)
    }

    /// The scopes that are part of the module.
    pub fn inside(&self) -> impl Iterator<Item = At> {
        (0..self.all.len()).filter(|&at| self.all[at].inside)
    }

    /// What `at` is of, as a place in its file.
    pub fn place(&self, at: At) -> (FileId, ScopeId, astli_sema::BodyId) {
        let (file, scope) = self.file_and_scope(at);
        (file, scope, self.body(at))
    }
}

/// The interfaces a port of type `ty` holds, each with its index in an
/// array, from its left bound to its right; none for any other type.
fn interfaces(ty: &Ty) -> Vec<(Option<i64>, &astli_sema::InterfaceTy)> {
    match ty {
        Ty::Interface(interface) => vec![(None, interface)],
        Ty::Array(array) => match &array.element {
            Ty::Interface(interface) => (between(array.left, array.right))
                .map(|index| (Some(index), &**interface))
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Each index from `left` to `right`, whichever is greater.
fn between(left: i64, right: i64) -> impl Iterator<Item = i64> {
    let step = if right < left { -1 } else { 1 };
    (0..=(right - left).abs()).map(move |place| left + step * place)
}

/// The direction of a port that is no interface: an `inout`'s where none is
/// known, as it may be either.
pub(crate) fn direction(elaboration: &Elaboration, port: SymbolRef) -> Direction {
    match &elaboration.design().symbol(port).kind {
        SymbolKind::Port(port) => match port.direction {
            Some(INPUT_KW) => Direction::Input,
            Some(OUTPUT_KW) => Direction::Output,
            Some(REF_KW) if port.keyword == Some(CONST_KW) => Direction::Input,
            Some(REF_KW) => Direction::Ref,
            _ => Direction::Inout,
        },
        _ => Direction::Inout,
    }
}

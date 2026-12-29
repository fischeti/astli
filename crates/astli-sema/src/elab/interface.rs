//! What an interface is as a type: an instance's, a port's and a virtual
//! interface's, and what a name read through one is.

use astli_syntax::SyntaxKind::{CLOCKING_KW, INTERFACE_KW};
use rustc_hash::FxHashMap;
use std::sync::Arc;

use super::{BodyId, Cx, Elaboration, Given};
use crate::bind::{Bound, bind};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::{InterfaceTy, Ty};
use crate::unknown::Reason;
use crate::value::Value;

impl Elaboration {
    /// The type of the instance `at`, one of `cx`'s body: an interface's is
    /// the interface with its parameters, any other has none.
    pub(super) fn instance_type(&self, cx: Cx, at: SymbolRef, instance: &Instance) -> Ty {
        let interface = |at: SymbolRef| {
            let symbol = self.design.symbol(at);
            matches!(
                symbol.kind,
                SymbolKind::Definition {
                    keyword: INTERFACE_KW,
                    ..
                }
            ) && !self.design.is_declared_twice(&symbol.name.text)
        };
        match self.child(cx.body, at) {
            Some((definition, body)) if interface(definition) => {
                let ty = self.interface_type(body, None, false, true);
                self.unpacked(cx, ty, &instance.dims)
            }
            _ => Ty::unknown(Reason::Undecided),
        }
    }

    /// The interface that the port `at` of a definition is, declared with
    /// `ty`, before its dimensions: the one connected to it, or where no
    /// instance connects the definition, the one it names at its defaults.
    /// `None` where it is no interface port.
    pub(super) fn port_interface(&self, cx: Cx, at: SymbolRef, ty: &Type) -> Option<Ty> {
        let hir = &self.design[at.file];
        // A subroutine's argument is a virtual interface.
        if hir[hir[at.symbol].scope].kind != ScopeKind::Definition {
            return None;
        }
        let named = self.interface_port(at)?;
        let modport = match ty.kind {
            TypeKind::Named(named) => match &hir[named].kind {
                ExprKind::Member { name, .. } => Some(&*name.text),
                _ => None,
            },
            _ => None,
        };
        let definition = match (self.given(cx.body, at.symbol), named) {
            (Some(Given::Interface(Ok(body))), _) => {
                return Some(self.interface_type(body, modport, false, true));
            }
            (Some(Given::Interface(Err(reason))), _) => return Some(Ty::unknown(reason)),
            (_, None) => return Some(Ty::unknown(Reason::Unmodelled(Construct::Interface))),
            (_, Some(definition)) => definition,
        };
        // A default type is a placeholder for the one each instance gives,
        // so what is of it is left open.
        let theirs = &self.design[definition.file];
        let open = (self.overridable(definition).iter())
            .filter(|&&it| is_type(&theirs[it].kind))
            .map(|&it| (it, Given::Open))
            .collect();
        Some(match self.built_with(definition, open) {
            Ok(body) => self.interface_type(body, modport, false, false),
            Err(reason) => Ty::unknown(reason),
        })
    }

    /// What the interface ports of `definition` are given where it is a top,
    /// which nothing connects: each an interface of its own, its parameters
    /// at their defaults, one for an array. A generic port names none.
    pub(super) fn top_interfaces(&self, definition: SymbolRef) -> Vec<(SymbolId, Given)> {
        let SymbolKind::Definition { ports, .. } = &self.design.symbol(definition).kind else {
            return Vec::new();
        };
        let file = definition.file;
        (ports.iter())
            .filter_map(|&symbol| {
                let of = self.interface_port(SymbolRef { file, symbol })??;
                let body = self.built_with(of, FxHashMap::default());
                Some((symbol, Given::Interface(body)))
            })
            .collect()
    }

    /// The interface each port of the top `top` is given, by its name.
    pub(crate) fn given_interfaces(&self, top: BodyId) -> Vec<(Box<str>, BodyId)> {
        let (file, _) = self.scope(top);
        let hir = &self.design[file];
        let held = self.bodies.get(top.index());
        let mut given: Vec<_> = (held.given.iter())
            .filter_map(|(&port, given)| match given {
                Given::Interface(Ok(body)) => Some((port, *body)),
                _ => None,
            })
            .collect();
        given.sort_unstable();
        (given.into_iter())
            .map(|(port, body)| (hir[port].name.text.clone(), body))
            .collect()
    }

    /// The virtual interface `name`, a type's name in `cx`, is, with the
    /// parameters and the modport it writes: `bus_if`, `bus_if #(8).phy`.
    /// `None` where it names no interface.
    pub(super) fn virtual_type(&self, cx: Cx, name: ExprId) -> Option<Ty> {
        let hir = &self.design[cx.file];
        let (path, modport) = match &hir[name].kind {
            ExprKind::Member { base, name } => (*base, Some(&*name.text)),
            _ => (name, None),
        };
        let (path, args) = match &hir[path].kind {
            ExprKind::Call { callee, args } => (*callee, &**args),
            _ => (path, &[][..]),
        };
        let Some(Resolution::Declared(definition)) = self.resolution(cx, path) else {
            return None;
        };
        let SymbolKind::Definition {
            keyword: INTERFACE_KW,
            overridable,
            ..
        } = &self.design.symbol(definition).kind
        else {
            return None;
        };
        let theirs = &self.design[definition.file];
        let given = (bind(theirs, overridable, args, self.design.names(cx.file)).into_iter())
            .filter_map(|(parameter, given)| match given {
                Bound::Expr(expr) => {
                    let (body, file) = (cx.body, cx.file);
                    Some((parameter, Given::Override { body, file, expr }))
                }
                Bound::Name(..) => None,
            })
            .collect();
        Some(match self.built_with(definition, given) {
            Ok(body) => self.interface_type(body, modport, true, true),
            Err(reason) => Ty::unknown(reason),
        })
    }

    /// The body of the interface `definition` with the parameters `given`;
    /// why not where two files declare it.
    fn built_with(
        &self,
        definition: SymbolRef,
        mut given: FxHashMap<SymbolId, Given>,
    ) -> Result<BodyId, Reason> {
        let symbol = self.design.symbol(definition);
        if self.design.is_declared_twice(&symbol.name.text) {
            return Err(Reason::Twice(definition));
        }
        // What its own interface ports are connected to is not in its type.
        if let SymbolKind::Definition { ports, .. } = &symbol.kind {
            let file = definition.file;
            for &symbol in ports {
                if self.interface_port(SymbolRef { file, symbol }).is_some() {
                    let unknown = Reason::Unmodelled(Construct::Interface);
                    given.insert(symbol, Given::Interface(Err(unknown)));
                }
            }
        }
        Ok(self.instantiate(definition, given, Vec::new()))
    }

    /// The parameters of `definition` an instance may override.
    fn overridable(&self, definition: SymbolRef) -> &[SymbolId] {
        match &self.design.symbol(definition).kind {
            SymbolKind::Definition { overridable, .. } => overridable,
            _ => &[],
        }
    }

    /// The type of the interface built as `body`. Its parameters are not
    /// `known` where they are an interface's defaults, which its instances
    /// may override.
    fn interface_type(
        &self,
        body: BodyId,
        modport: Option<&str>,
        is_virtual: bool,
        known: bool,
    ) -> Ty {
        let Some(definition) = self.definition_of(body) else {
            return Ty::unknown(Reason::Invalid);
        };
        // What its ports are connected to and what a path passes down to it
        // tell two instances apart, but not their types.
        let held = self.bodies.get(body.index());
        let parameter = |given: &Given| !matches!(given, Given::Interface(_));
        let parameters = match held.passed.is_empty() && held.given.values().all(parameter) {
            true => body,
            false => {
                let given = (held.given.iter())
                    .filter(|(_, given)| parameter(given))
                    .map(|(&symbol, given)| (symbol, given.clone()))
                    .collect();
                self.instantiate(definition, given, Vec::new())
            }
        };
        let hir = &self.design[definition.file];
        let decided = known
            && (self.overridable(definition).iter()).all(|&it| match is_type(&hir[it].kind) {
                true => !self.type_of(body, it).holds_unknown(),
                false => !self.value(body, it).holds_unknown(),
            });
        let mut name = hir[definition.symbol].name.text.to_string();
        if known {
            name += &self.parameters(definition, parameters);
        }
        Ty::Interface(Arc::new(InterfaceTy {
            name: name.into(),
            definition,
            body,
            parameters,
            decided,
            modport: modport.map(Into::into),
            is_virtual,
        }))
    }

    /// The type of `name` read through an `interface`: what its modport
    /// lists by that name, or the interface declares. A clocking block, as
    /// a modport, is the interface seen through it.
    pub(super) fn interface_member(&self, interface: &InterfaceTy, name: &str) -> Ty {
        let (file, scope) = self.scope(interface.body);
        let hir = &self.design[file];
        let cx = self.cx(interface.body);
        let declared = |name: &str| self.design.declared(file, scope, name);
        let listed = interface.modport.as_deref().and_then(declared);
        let listed = listed.and_then(|view| match &hir[view].kind {
            // A clocking block it lists, `clocking cb`, is found as any other.
            SymbolKind::Modport(items) => (items.iter())
                .find(|it| &*it.name.text == name && it.direction != CLOCKING_KW)
                .map(|it| it.value),
            SymbolKind::Clocking(clocking) => {
                (clocking.signals.iter().find(|it| &*it.name.text == name)).map(|it| it.signal)
            }
            _ => None,
        });
        if let Some(listed) = listed {
            return self.self_type(cx, listed);
        }
        match declared(name) {
            Some(symbol) => match hir[symbol].kind {
                SymbolKind::Modport(_) | SymbolKind::Clocking(_) => {
                    Ty::Interface(Arc::new(InterfaceTy {
                        modport: Some(name.into()),
                        ..interface.clone()
                    }))
                }
                _ => self.type_in(cx, SymbolRef { file, symbol }),
            },
            None => Ty::unknown(Reason::Unresolved),
        }
    }

    /// The value of `name` read through an `interface`: a parameter's.
    pub(super) fn interface_value(&self, interface: &InterfaceTy, name: &str) -> Value {
        let (file, scope) = self.scope(interface.body);
        match self.design.declared(file, scope, name) {
            Some(symbol) => self.symbol_value(self.cx(interface.body), SymbolRef { file, symbol }),
            None => Value::unknown(Reason::Unresolved),
        }
    }

    /// What an interface port that names `wanted`, or is a generic one, is
    /// given by what connects it in `cx`: the body of an interface, or why
    /// there is none.
    pub(super) fn connected(
        &self,
        cx: Cx,
        found: Bound,
        wanted: Option<SymbolRef>,
    ) -> Result<BodyId, Reason> {
        let body = match found {
            Bound::Expr(expr) => self.interface(cx, expr),
            Bound::Name(Resolution::Declared(at), _) => self.interface_at(cx, at),
            Bound::Name(..) => None,
        };
        let body = match body {
            Some(body) => body,
            // A port nothing connects, or an interface reached through
            // another instance, is one by its type alone.
            None => {
                let mut ty = match found {
                    Bound::Expr(expr) => self.self_type(cx, expr),
                    Bound::Name(Resolution::Declared(at), _) => self.type_in(cx, at),
                    Bound::Name(..) => return Err(Reason::Unresolved),
                };
                while let Ty::Array(array) = ty {
                    ty = array.element.clone();
                }
                match ty {
                    Ty::Interface(interface) => interface.body,
                    ty => return Err(ty.reason().unwrap_or(Reason::Invalid)),
                }
            }
        };
        // An instance of another interface than the port names is connected
        // in error, and tells the port nothing.
        match wanted.is_none_or(|wanted| Some(wanted) == self.definition_of(body)) {
            true => Ok(body),
            false => Err(Reason::Invalid),
        }
    }
}

/// Whether `kind` is a type parameter.
fn is_type(kind: &SymbolKind) -> bool {
    matches!(kind, SymbolKind::Parameter(Parameter { is_type: true, .. }))
}

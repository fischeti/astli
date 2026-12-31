//! `check`: the errors in one file of a design that name resolution, the
//! definitions' ports and parameters, and the types reveal.

use astli_syntax::SyntaxKind::{self, *};
use astli_text::{Diagnostic, Severity, Span};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

use crate::access::{Access, Driver, Write, accesses_and_writes};
use crate::bind::Bound;
use crate::built::{Built, Fate};
use crate::design::{BindTarget, Design, FileId, SymbolRef};
use crate::elab::{ChildKind, Elaboration};
use crate::hir::*;
use crate::resolve::{Resolution, Searched};
use crate::types::{Packed, Shape, StructTy, Ty};
use crate::value::Literal;
use crate::{bind, diagnostics, drivers, typing, unread};

/// The errors `file` of the design holds, in the order of the file: a name
/// declared nowhere, or only below its use, or twice in one scope, a
/// definition or package no file declares, a connection or override its
/// definition does not take, an argument its subroutine does not take, a
/// net a procedure assigns, a write to what may not be written, a `return`
/// or a
/// wait where it may not stand, a variable driven
/// twice, a value whose type does not convert to where it is given, an
/// operand its operator does not take, a hierarchical name, a net or a
/// variable where a constant is needed.
///
/// It reports only what it is sure of. Whatever sema cannot see into, it
/// concludes nothing from, and says so once, where it stands: a region it
/// leaves unread, a construct it does not type or evaluate where a check
/// needs it, a limit evaluation stops at, each with a code of
/// [`UNSUPPORTED`](crate::UNSUPPORTED), an error where the tops build it
/// and a warning elsewhere. Given what the tops build, an instance in a generate
/// block is judged by whether it is built: its errors are errors if it is,
/// and it says nothing if the definition is built and the block is not.
/// Without, such an instance may never be built, so its definition is not
/// looked for and what its connections get wrong is a warning. So is what
/// is wrong with an instance in a definition no top reaches, and a
/// variable driven twice, or a type that does not convert, in a definition
/// no top reaches, found at its defaults; what the tops build is checked by
/// [`check_built`].
pub fn check(elaboration: &Elaboration, file: FileId, built: Option<&Built>) -> Vec<Diagnostic> {
    let design = elaboration.design();
    let hir = &design[file];
    let names = design.names(file);
    let mut found = Vec::new();

    // The name before `::` is a package, or a class.
    let packages: FxHashSet<ExprId> = (hir.exprs())
        .filter_map(|(_, expr)| match expr.kind {
            ExprKind::Scoped { base, .. } => Some(base),
            _ => None,
        })
        .collect();
    for (id, expr) in hir.exprs() {
        let Some(Resolution::Undeclared(searched)) = names.expr(id) else {
            continue;
        };
        let class = |class: SymbolRef| &*design.symbol(class).name.text;
        match (&expr.kind, searched) {
            (ExprKind::Name(name), _) if packages.contains(&id) => {
                found.push(diagnostics::unknown_package(name, expr.span));
            }
            (ExprKind::Name(name), _) => {
                found.push(diagnostics::undeclared_name(name, expr.span));
            }
            (ExprKind::Scoped { name, .. }, Searched::Class(at)) => {
                found.push(diagnostics::not_in_class(
                    Some(class(at)),
                    &name.text,
                    name.span,
                ));
            }
            // Not `$unit`, which a file declares in part.
            (ExprKind::Scoped { base, name }, Searched::Package) => {
                if let ExprKind::Name(package) = &hir[*base].kind {
                    found.push(diagnostics::not_in_package(package, &name.text, name.span));
                }
            }
            // A handle's member, `h[i].name` among them, or one of `this`
            // or `super`, which names no class.
            (ExprKind::Member { base, name }, Searched::Class(at)) => {
                let class = match hir[*base].kind {
                    ExprKind::Keyword(_) => None,
                    _ => Some(class(at)),
                };
                found.push(diagnostics::not_in_class(class, &name.text, name.span));
            }
            (ExprKind::Member { name, .. }, Searched::Interface(at)) => {
                let interface = &design.symbol(at).name.text;
                found.push(diagnostics::not_in_interface(
                    interface, &name.text, name.span,
                ));
            }
            _ => {}
        }
    }
    // A compiler judges a member only in what it builds, so one in a
    // generate block that may not be built is a warning, and one in a block
    // never built is not told.
    for &(id, scope) in names.members() {
        let generated = match hir.enclosing(scope, ScopeKind::Generate) {
            None => Generated::No,
            Some(block) => fate(design, file, block, built),
        };
        if generated == Generated::Never {
            continue;
        }
        if let ExprKind::Member { base, name } = &hir[id].kind
            && let Some(ty) = known_struct(elaboration, file, scope, *base)
            && !ty.members.iter().any(|member| member.name == name.text)
            && design.indexed(file, *base, &name.text).is_none()
        {
            let mut diagnostic =
                diagnostics::not_in_struct(ty.union, ty.name.as_deref(), &name.text, name.span);
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }
    let (accesses, unassignable, members) = accesses_and_writes(design, file, names);
    let declared = |port| design.modport_of(port);
    let written = (&accesses[..], &members[..]);
    through_modports(elaboration, file, built, written, declared, &mut found);
    for (id, [first, second]) in names.ambiguous() {
        let ExprKind::Name(name) = &hir[*id].kind else {
            continue;
        };
        found.push(diagnostics::ambiguous_import(
            name,
            hir[*id].span,
            first,
            second,
        ));
    }
    for &(symbol, first) in names.redeclared() {
        let declared = &hir[symbol].name;
        found.push(diagnostics::declared_twice(
            &declared.text,
            declared.span,
            hir[first].span,
        ));
    }
    for &(at, symbol) in names.early() {
        let declared = &hir[symbol].name;
        found.push(diagnostics::used_before_declaration(
            &declared.text,
            at,
            declared.span,
        ));
    }

    // A packed struct's member given a default, wherever the struct is
    // written.
    for ty in hir.types() {
        if let TypeKind::Struct {
            packed: true,
            fields,
            ..
        } = &ty.kind
        {
            for field in fields {
                if let Some(default) = field.default {
                    let at = hir[default].span;
                    found.push(diagnostics::packed_member_default(&field.name.text, at));
                }
            }
        }
    }
    found.extend(unsized_in_concat(elaboration, file));

    // A `specparam` named in the value of a parameter that is not one.
    let values: Vec<Span> = (hir.symbols())
        .filter_map(|(_, symbol)| match &symbol.kind {
            SymbolKind::Parameter(Parameter {
                kind,
                value: Some(value),
                ..
            }) if *kind != ParameterKind::Specparam => Some(hir[*value].span),
            _ => None,
        })
        .collect();
    for (id, expr) in hir.exprs() {
        let (ExprKind::Name(_), Some(Resolution::Declared(at))) = (&expr.kind, names.expr(id))
        else {
            continue;
        };
        let SymbolKind::Parameter(Parameter {
            kind: ParameterKind::Specparam,
            ..
        }) = design.symbol(at).kind
        else {
            continue;
        };
        if values.iter().any(|value| value.contains(expr.span)) {
            let declared = &design.symbol(at).name;
            found.push(diagnostics::specparam_outside_specify(
                &declared.text,
                expr.span,
                declared.span,
            ));
        }
    }

    // A call's arguments, by position before those by name, and as its
    // subroutine takes them. A system call's are its own to say. What
    // `randomize() with` constrains finds names in the object first, so a
    // call there is not judged.
    let constrained: Vec<Span> = (hir.exprs())
        .filter_map(|(_, expr)| match expr.kind {
            ExprKind::Constrained { constraints, .. } => Some(hir[constraints].span),
            _ => None,
        })
        .collect();
    for (_, expr) in hir.exprs() {
        let ExprKind::Call { callee, args } = &expr.kind else {
            continue;
        };
        if matches!(hir[*callee].kind, ExprKind::System(_)) {
            continue;
        }
        found.extend(mixed("argument", hir, args));
        if !constrained.iter().any(|it| it.contains(expr.span)) {
            called(design, file, *callee, args, &mut found);
        }
    }

    // Where each procedure stands, whose writes of a net are errors, and
    // each expression that must be constant.
    let mut procedures = FxHashMap::default();
    // Where each thing that writes stands: a procedure, a continuous
    // assignment, an instance's connections.
    let mut writers = FxHashMap::default();
    let mut constants: Vec<(ExprId, Generated)> = Vec::new();
    for (id, scope) in hir.scopes() {
        let generated = match hir.enclosing(id, ScopeKind::Generate) {
            None => Generated::No,
            Some(block) => fate(design, file, block, built),
        };
        if generated == Generated::Never {
            continue;
        }
        // Whether tops were given and build no body of the definition
        // around the scope, which may then name what no file declares.
        let unbuilt = (hir.enclosing(id, ScopeKind::Definition))
            .and_then(|definition| hir[definition].owner)
            .is_some_and(|symbol| unreached(built, SymbolRef { file, symbol }));
        let mut declared = FxHashMap::default();
        for member in &scope.members {
            match member {
                Member::Import(import) => imported(design, import, &mut found),
                Member::Process(process) => {
                    procedures.insert(Driver::Process(process.body), generated);
                    writers.insert(Driver::Process(process.body), generated);
                }
                Member::Assign(assignments) => {
                    let drivers = assignments.iter().map(|&it| Driver::Assign(it));
                    writers.extend(drivers.map(|driver| (driver, generated)));
                }
                Member::GenerateIf(arms) => {
                    let conditions = arms.iter().flat_map(|arm| &arm.conditions);
                    constants.extend(conditions.map(|&expr| (expr, generated)));
                }
                Member::GenerateCase { selector, arms } => {
                    let labels = arms.iter().flat_map(|arm| &arm.conditions);
                    let exprs = std::iter::once(selector).chain(labels);
                    constants.extend(exprs.map(|&expr| (expr, generated)));
                }
                Member::GenerateFor { header, .. } => {
                    let exprs = header
                        .init
                        .iter()
                        .chain(&header.condition)
                        .chain(&header.step);
                    constants.extend(exprs.map(|&expr| (expr, generated)));
                }
                Member::Declare(symbol) => {
                    match &hir[*symbol].kind {
                        SymbolKind::Parameter(Parameter {
                            value: Some(value), ..
                        }) => constants.push((*value, generated)),
                        SymbolKind::Instance(instance) => {
                            let at = SymbolRef {
                                file,
                                symbol: *symbol,
                            };
                            instantiated(design, at, instance, generated, unbuilt, &mut found);
                            let judged = if unbuilt { Generated::Maybe } else { generated };
                            writers.insert(Driver::Instance(*symbol), judged);
                            let overrides =
                                instance.parameters.iter().filter_map(|arg| match arg {
                                    Arg::Positional(value) | Arg::Named { value, .. } => *value,
                                    _ => None,
                                });
                            constants.extend(overrides.map(|expr| (expr, generated)));
                        }
                        SymbolKind::Subroutine { .. } => {
                            procedures.insert(Driver::Subroutine(*symbol), generated);
                            writers.insert(Driver::Subroutine(*symbol), generated);
                        }
                        _ => {}
                    }
                    let mut bounds = Vec::new();
                    declared_bounds(hir, &hir[*symbol].kind, &mut bounds);
                    constants.extend(bounds.into_iter().map(|expr| (expr, generated)));
                    let at = SymbolRef {
                        file,
                        symbol: *symbol,
                    };
                    if let Some(mut diagnostic) = redeclared(design, at, &mut declared) {
                        if generated == Generated::Maybe {
                            diagnostic.severity = Severity::Warning;
                        }
                        found.push(diagnostic);
                    }
                }
                Member::Bind(id) => {
                    let bind = &hir[*id];
                    let target = design.target(file, *id);
                    let undeclared = match target {
                        BindTarget::Undeclared => bind.target.as_ref(),
                        // A name alone that is no definition must name an
                        // instance; a path is resolution's to report.
                        BindTarget::Instances { definition: None }
                            if !names_instance(design, file, bind) =>
                        {
                            bind.target.as_ref()
                        }
                        _ => None,
                    };
                    if let Some(target) = undeclared
                        && generated != Generated::Maybe
                        && !design.spelled_opaque(&target.text)
                    {
                        found.push(unknown_definition(target, unbuilt));
                    }
                    // What it binds is built where its target is.
                    let unbuilt = unbuilt
                        || match target {
                            BindTarget::Definition(at)
                            | BindTarget::Instances {
                                definition: Some(at),
                            } => unreached(built, at),
                            _ => false,
                        };
                    for &symbol in &bind.instances {
                        if let SymbolKind::Instance(instance) = &hir[symbol].kind {
                            let at = SymbolRef { file, symbol };
                            instantiated(design, at, instance, generated, unbuilt, &mut found);
                            let judged = if unbuilt { Generated::Maybe } else { generated };
                            writers.insert(Driver::Instance(symbol), judged);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // A name through the hierarchy in an expression that must be constant,
    // the whole of `a.b.c` rather than `a.b` too.
    for (id, expr) in hir.exprs() {
        let ExprKind::Member { base, name } = &expr.kind else {
            continue;
        };
        if !through_hierarchy(design, file, *base) || through_hierarchy(design, file, id) {
            continue;
        }
        let constant = constants
            .iter()
            .find(|(at, _)| hir[*at].span.contains(expr.span));
        if let Some(&(_, generated)) = constant {
            let mut diagnostic = diagnostics::not_constant(&name.text, expr.span);
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }
    // A net, a variable or a port in an expression that must be constant.
    for &(constant, generated) in &constants {
        let mut read = Vec::new();
        constant_reads(hir, constant, &mut read);
        for id in read {
            let Some(Resolution::Declared(at)) = names.expr(id) else {
                continue;
            };
            let what = match design.symbol(at).kind {
                SymbolKind::Net(_) => "a net",
                SymbolKind::Variable(_) => "a variable",
                SymbolKind::Port(_) => "a port",
                _ => continue,
            };
            let declared = &design.symbol(at).name;
            // A span is read against the file the diagnostic is in, or a
            // header that file includes.
            let place = (at.file == file).then_some(declared.span);
            let mut diagnostic =
                diagnostics::not_constant_value(&declared.text, what, hir[id].span, place);
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }

    for (&driver, &generated) in &procedures {
        for mut diagnostic in crate::control::control(hir, driver) {
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }
    for target in unassignable {
        if let Some(&generated) = writers.get(&target.driver) {
            let what = match hir[target.expr].kind {
                ExprKind::Literal { .. } | ExprKind::Time { .. } => "a literal",
                ExprKind::Replication { .. } => "a replication",
                ExprKind::Cast { .. } => "a cast",
                ExprKind::Unary { .. }
                | ExprKind::Postfix { .. }
                | ExprKind::Binary { .. }
                | ExprKind::Conditional { .. }
                | ExprKind::Inside { .. }
                | ExprKind::Dist { .. } => "an operator's result",
                _ => "a call's result",
            };
            let mut diagnostic = diagnostics::not_assignable(what, hir[target.expr].span);
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }
    for access in accesses {
        if let Some(&generated) = writers.get(&access.driver)
            && let Some(mut diagnostic) = unwritable(elaboration, file, &access)
        {
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
        let Some(&generated) = procedures.get(&access.driver) else {
            continue;
        };
        // What an assignment writes, rather than an argument a task may;
        // what a clocking block or a hierarchical name writes is not told
        // apart here.
        if access.write != Some(Write::Assign) || !access.certain || access.base.is_some() {
            continue;
        }
        if let Some(direction) = net(design, access.symbol) {
            let declared = &design.symbol(access.symbol).name;
            let mut diagnostic = diagnostics::procedural_net_assignment(
                &declared.text,
                direction,
                access.at,
                declared.span,
            );
            if generated == Generated::Maybe {
                diagnostic.severity = Severity::Warning;
            }
            found.push(diagnostic);
        }
    }

    let reached = |symbol| built.is_some_and(|built| built.reaches(SymbolRef { file, symbol }));
    found.extend(drivers::at_defaults(elaboration, file, reached));
    found.extend(typing::at_defaults(
        elaboration,
        file,
        reached,
        built.is_some(),
    ));
    found.extend(unread::regions(design, file, built));

    found.sort_by_key(|diagnostic| (diagnostic.at.src_id, diagnostic.at.start, diagnostic.code));
    found.dedup();
    found
}

/// The errors in what `built` builds that only its parameters' values
/// reveal, each with its file: a value whose type does not convert to where
/// it is given or an operand its operator does not take, an `$error` the
/// design runs while elaborating, a parameter without a default left without
/// a value, and what astli does not support where a check needs it, in any
/// file the tops build. Each body is checked with its parameters. A variable
/// that two things drive is told of the hardware built, by `astli-ir`.
pub fn check_built(elaboration: &Elaboration, built: &Built) -> Vec<(FileId, Diagnostic)> {
    let mut found = typing::built(built, elaboration, false, true);
    found.extend(elaboration_tasks(elaboration, built));
    found.extend(unset_parameters(elaboration, built));
    found.extend(connected_modports(elaboration, built));
    found.extend(endless(elaboration, built));
    found.extend(cut(elaboration, built));
    found
}

/// Each instance below which the tree never ends: no compiler builds it,
/// and the walks stop there, so nothing below is checked.
fn endless(elaboration: &Elaboration, built: &Built) -> Vec<(FileId, Diagnostic)> {
    let design = elaboration.design();
    (built.endless().iter())
        .filter_map(|endless| {
            let definition = design.instantiated(endless.instance)?;
            let instance = &design.symbol(endless.instance).name;
            let diagnostic = diagnostics::endless_instance(
                &instance.text,
                &design.symbol(definition).name.text,
                endless.repeats,
                instance.span,
            );
            Some((endless.instance.file, diagnostic))
        })
        .collect()
}

/// The first generate block past those the walk enters, told at its name,
/// or without one at the name of what holds it. Nothing past it is checked,
/// so a pass would say more than `check` found out.
fn cut(elaboration: &Elaboration, built: &Built) -> Option<(FileId, Diagnostic)> {
    let (file, block) = built.cut()?;
    let hir = &elaboration.design()[file];
    let owner = std::iter::successors(Some(block), |&scope| hir[scope].parent)
        .find_map(|scope| hir[scope].owner)?;
    let diagnostic = diagnostics::too_many_blocks(hir[owner].name.span);
    Some((file, diagnostic))
}

/// What each definition in what is built reaches through an interface
/// port that the modport its connection selects does not allow, where the
/// port names none: `.bus(u.mp)`, or a port of the instance's parent that
/// names one. A port connected so once is judged by that modport, whatever
/// else connects it elsewhere.
fn connected_modports(elaboration: &Elaboration, built: &Built) -> Vec<(FileId, Diagnostic)> {
    let design = elaboration.design();
    let mut found = Vec::new();
    let mut judged = FxHashSet::default();
    // Each file's accesses, and how its members that name no symbol are
    // written, made for the first port of it a connection restricts.
    type Written = (Vec<Access>, Vec<(Span, Write)>);
    let mut written: FxHashMap<FileId, Written> = FxHashMap::default();
    for frame in built.frames() {
        let hir = &design[frame.file];
        let names = design.names(frame.file);
        let instances = hir[frame.scope]
            .members
            .iter()
            .flat_map(|member| match member {
                Member::Declare(symbol) => std::slice::from_ref(symbol),
                Member::Bind(bind) => &hir[*bind].instances,
                _ => &[],
            });
        for &symbol in instances {
            let at = SymbolRef {
                file: frame.file,
                symbol,
            };
            let Some(definition) = design.instantiated(at) else {
                continue;
            };
            for (port, bound) in bind::connections(design, at) {
                let port = SymbolRef {
                    file: definition.file,
                    symbol: port,
                };
                let Some(Some(interface)) = design.interface_port(port) else {
                    continue;
                };
                if design.modport_of(port).is_some() {
                    continue;
                }
                let selected = match bound {
                    Bound::Expr(expr) => match names.expr(expr) {
                        Some(Resolution::Declared(modport))
                            if matches!(design.symbol(modport).kind, SymbolKind::Modport(_)) =>
                        {
                            Some(modport)
                        }
                        _ => match names.expr(crate::resolve::selected(hir, expr).0) {
                            Some(Resolution::Declared(given)) => design.modport_of(given),
                            _ => None,
                        },
                    },
                    Bound::Name(Resolution::Declared(given), _) => design.modport_of(given),
                    Bound::Name(..) => None,
                };
                // A modport of another interface than the port names is
                // connected in error, and restricts nothing.
                let Some(modport) = selected.filter(|modport| {
                    let theirs = &design[modport.file];
                    modport.file == interface.file
                        && theirs[theirs[modport.symbol].scope].owner == Some(interface.symbol)
                }) else {
                    continue;
                };
                if !judged.insert((port, modport)) {
                    continue;
                }
                let file = port.file;
                let (accesses, members) = written.entry(file).or_insert_with(|| {
                    let (accesses, _, members) =
                        accesses_and_writes(design, file, design.names(file));
                    (accesses, members)
                });
                let restricts = |it| (it == port).then_some(modport);
                let written = (&accesses[..], &members[..]);
                let mut theirs = Vec::new();
                through_modports(
                    elaboration,
                    file,
                    Some(built),
                    written,
                    restricts,
                    &mut theirs,
                );
                found.extend(theirs.into_iter().map(|diagnostic| (file, diagnostic)));
            }
        }
    }
    found
}

/// Each elaboration system task in what is built, with what its
/// arguments say in the body it runs in: a `$fatal` or an `$error` an
/// error, a `$warning` a warning. An `$info` reports nothing wrong, so
/// it is not told.
fn elaboration_tasks(elaboration: &Elaboration, built: &Built) -> Vec<(FileId, Diagnostic)> {
    let mut found = Vec::new();
    let mut told = FxHashSet::default();
    for frame in built.frames() {
        let hir = &elaboration.design()[frame.file];
        for member in &hir[frame.scope].members {
            let Member::ElaborationTask(task) = member else {
                continue;
            };
            let (callee, args) = match &hir[*task].kind {
                ExprKind::Call { callee, args } => (*callee, args.as_slice()),
                _ => (*task, &[][..]),
            };
            let ExprKind::System(name) = &hir[callee].kind else {
                continue;
            };
            // `$fatal`'s first argument says how the simulation ends.
            let args = match &**name {
                "$info" => continue,
                "$fatal" => args.get(1..).unwrap_or_default(),
                _ => args,
            };
            let message = elaboration.message(frame.body, args);
            let at = hir[*task].span;
            // Bodies built with other parameters may say the same.
            if told.insert((frame.file, at, message.clone())) {
                let diagnostic = diagnostics::elaboration_task(name, message, &frame.path, at);
                found.push((frame.file, diagnostic));
            }
        }
    }
    found
}

/// Each parameter without a default that what is built leaves without
/// a value: one no instance overrides and no `defparam` sets, and a
/// top's that is not set from outside the design. A `defparam` whose
/// path sema cannot follow, through an index it cannot evaluate, may
/// still set it, so a parameter of a name any `defparam` sets is not
/// told.
fn unset_parameters(elaboration: &Elaboration, built: &Built) -> Vec<(FileId, Diagnostic)> {
    let design = elaboration.design();
    let defparams = defparam_names(elaboration);
    let mut found = Vec::new();
    for &top in built.tops() {
        let (file, scope) = elaboration.scope(top);
        let Some(owner) = design[file][scope].owner else {
            continue;
        };
        let definition = SymbolRef {
            file,
            symbol: owner,
        };
        let name = &design.symbol(definition).name.text;
        for parameter in unset(
            elaboration,
            &elaboration.given_top(top),
            definition,
            &defparams,
        ) {
            let parameter = &design[file][parameter].name;
            let diagnostic =
                diagnostics::unset_top_parameter(name, &parameter.text, parameter.span);
            found.push((file, diagnostic));
        }
    }
    // Instances built with other parameters around them may leave out
    // the same.
    let mut told = FxHashSet::default();
    for frame in built.frames() {
        for child in elaboration.children(frame.body).iter() {
            let ChildKind::Instance {
                symbol,
                definition,
                ref given,
                certain: true,
                ..
            } = child.kind
            else {
                continue;
            };
            let instance = &design.symbol(symbol).name;
            for parameter in unset(elaboration, given, definition, &defparams) {
                if !told.insert((symbol, parameter)) {
                    continue;
                }
                let parameter = &design[definition.file][parameter].name;
                let diagnostic = diagnostics::unset_parameter(
                    &instance.text,
                    &parameter.text,
                    instance.span,
                    parameter.span,
                );
                found.push((symbol.file, diagnostic));
            }
        }
    }
    found
}

/// An import or export of a package no file declares, or of a name its
/// package lacks.
fn imported(design: &Design, import: &Import, found: &mut Vec<Diagnostic>) {
    let package = &import.package;
    // `export *::*` names no package.
    if &*package.text == "*" {
        return;
    }
    // No file declares the built-in `std`.
    if design.package(&package.text).is_none() && &*package.text != "std" {
        if !design.spelled_opaque(&package.text) {
            found.push(diagnostics::unknown_package(&package.text, package.span));
        }
        return;
    }
    if let Some(item) = &import.item
        && let Resolution::Undeclared(_) = design.member_of(&package.text, &item.text, 0)
    {
        found.push(diagnostics::not_in_package(
            &package.text,
            &item.text,
            item.span,
        ));
    }
}

/// The declaration of `at`, if it is the second of its name in a scope whose
/// first of each in its file is in `declared`: a compilation unit's top
/// level may be in several. A declaration that announces another, a
/// forward `typedef`, an `extern` or a prototype, is none; nor is a
/// constraint, which a class may declare with no body and define outside
/// it, nor a block one generate `if` or `case` names as another of its
/// arms, nor what sema leaves opaque.
fn redeclared(
    design: &Design,
    at: SymbolRef,
    declared: &mut FxHashMap<Box<str>, SymbolRef>,
) -> Option<Diagnostic> {
    let hir = &design[at.file];
    let name = &design.symbol(at).name;
    let exempt = |at: SymbolRef| {
        matches!(
            design.symbol(at).kind,
            SymbolKind::Forward
                | SymbolKind::Definition {
                    prototype: true,
                    ..
                }
                | SymbolKind::Subroutine {
                    prototype: true,
                    ..
                }
                | SymbolKind::Constraint(_)
                | SymbolKind::Other(_)
        )
    };
    // The generate `if` or `case` a block is an arm of, by its place in the
    // scope around it.
    let construct = |at: SymbolRef| {
        let symbol = design.symbol(at);
        let SymbolKind::Block(block) = symbol.kind else {
            return None;
        };
        (hir[symbol.scope].members.iter()).position(|member| match member {
            Member::GenerateIf(arms) | Member::GenerateCase { arms, .. } => {
                (arms.iter()).any(|arm| hir.blocks(arm.body).contains(&block))
            }
            _ => false,
        })
    };
    if name.text.is_empty() || exempt(at) {
        return None;
    }
    let element = matches!(design.symbol(at).kind, SymbolKind::Definition { .. });
    let first = *declared.entry(name.text.clone()).or_insert_with(|| {
        // A design element two files declare is told for the whole design.
        (design.unit_declares(at.file, &name.text, true))
            .filter(|it| design.symbol(at).scope == hir.root() && !element && it.file < at.file)
            .unwrap_or(at)
    });
    let arms = || construct(at).is_some_and(|it| construct(first) == Some(it));
    (first != at && !exempt(first) && !arms()).then(|| {
        let first = design.symbol(first).name.span;
        diagnostics::declared_twice(&name.text, name.span, first)
    })
}

/// Each unsized literal among the operands of a concatenation, or of a
/// replication's, in `file`, which leaves the concatenation's width to
/// the tool. An unpacked array's concatenation lists elements, each
/// unsized as it may be, and is written as a packed one is: only one that
/// is packed where it stands is looked at, as an operand of an operator or
/// what is given to something packed.
fn unsized_in_concat(elaboration: &Elaboration, file: FileId) -> Vec<Diagnostic> {
    let hir = &elaboration.design()[file];
    let mut literals = Vec::new();
    for (id, expr) in hir.exprs() {
        let ExprKind::Concat(parts) = &expr.kind else {
            continue;
        };
        for &part in parts {
            if let ExprKind::Literal {
                value, size: None, ..
            } = &hir[part].kind
                && matches!(**value, Literal::Bits(_) | Literal::Fill(_))
            {
                literals.push((id, part));
            }
        }
    }
    if literals.is_empty() {
        return Vec::new();
    }
    let mut parents = FxHashMap::default();
    for (id, _) in hir.exprs() {
        hir.expr_children(id, |child| {
            if let Node::Expr(child) = child {
                parents.insert(child, id);
            }
        });
    }
    let mut values = FxHashMap::default();
    for (id, symbol) in hir.symbols() {
        if let SymbolKind::Net(Data {
            init: Some(value), ..
        })
        | SymbolKind::Variable(Data {
            init: Some(value), ..
        })
        | SymbolKind::Parameter(Parameter {
            value: Some(value), ..
        }) = symbol.kind
        {
            values.insert(value, id);
        }
    }
    let names = elaboration.names(file);
    // Whether what `target` names, past its selects, is packed.
    let packed_target = |target: ExprId| {
        let (head, _) = crate::resolve::selected(hir, target);
        match names.expr(head) {
            Some(Resolution::Declared(at)) => packed_symbol(elaboration, at),
            _ => false,
        }
    };
    let packed = |concat: ExprId| {
        let mut at = concat;
        loop {
            let Some(&parent) = parents.get(&at) else {
                return (values.get(&at))
                    .is_some_and(|&symbol| packed_symbol(elaboration, SymbolRef { file, symbol }));
            };
            match &hir[parent].kind {
                ExprKind::Concat(_) | ExprKind::Replication { .. } => at = parent,
                ExprKind::Conditional { condition, .. } if *condition == at => return true,
                ExprKind::Conditional { .. } => at = parent,
                ExprKind::Assign { lhs, rhs, .. } => return *rhs == at && packed_target(*lhs),
                ExprKind::Unary { .. } => return true,
                // Two unpacked arrays may be compared.
                ExprKind::Binary { op, .. } => {
                    return !matches!(op, EQ_EQ | BANG_EQ | EQ_EQ_EQ | BANG_EQ_EQ);
                }
                _ => return false,
            }
        }
    };
    let mut found = Vec::new();
    for (concat, literal) in literals {
        if packed(concat) {
            found.push(diagnostics::unsized_concat(hir[literal].span));
        }
    }
    found
}

/// Whether `at`, a net, a variable or a parameter, is of a packed type at
/// its definition's defaults, and not one a type parameter names, which an
/// override may make unpacked.
fn packed_symbol(elaboration: &Elaboration, at: SymbolRef) -> bool {
    let design = elaboration.design();
    let symbol = design.symbol(at);
    let (SymbolKind::Net(Data { ty, .. })
    | SymbolKind::Variable(Data { ty, .. })
    | SymbolKind::Port(Port { ty, .. })
    | SymbolKind::Parameter(Parameter { ty, .. })) = &symbol.kind
    else {
        return false;
    };
    if let TypeKind::Named(name) = ty.kind
        && let Some(Resolution::Declared(named)) = design.names(at.file).expr(name)
        && let SymbolKind::Parameter(Parameter { is_type: true, .. }) = design.symbol(named).kind
    {
        return false;
    }
    let body = elaboration.body_at(at.file, symbol.scope);
    matches!(elaboration.type_of(body, at.symbol), Ty::Packed(_))
}

/// The struct or union `base`, written in `scope` of `file`, is at the
/// definition's defaults, where every member is known and it is the one
/// any parameters give it: `None` for anything else. A member whose type
/// sema cannot see may stand for one a build has, a package two files
/// declare may declare the struct another way, and where a type
/// parameter's default holds a struct, an override may give another.
fn known_struct(
    elaboration: &Elaboration,
    file: FileId,
    scope: ScopeId,
    base: ExprId,
) -> Option<Arc<StructTy>> {
    let design = elaboration.design();
    let hir = &design[file];
    let body = elaboration.body_at(file, scope);
    let ty = match elaboration.expr_type(body, base) {
        Ty::Struct(ty)
        | Ty::Packed(Packed {
            shape: Shape::Struct(ty),
            ..
        }) => ty,
        _ => return None,
    };
    if ty.members.iter().any(|member| member.ty.is_unknown()) {
        return None;
    }
    if let Some(typedef) = ty.typedef {
        let declared = &design[typedef.file];
        let home = declared.enclosing(design.symbol(typedef).scope, ScopeKind::Definition);
        let package = home.and_then(|it| declared[it].owner);
        if package.is_some_and(|it| design.is_ambiguous(&declared[it].name.text)) {
            return None;
        }
    }
    let definition = hir.enclosing(scope, ScopeKind::Definition);
    if let Some(SymbolKind::Definition { overridable, .. }) = definition
        .and_then(|it| hir[it].owner)
        .map(|it| &hir[it].kind)
    {
        let overridden = overridable.iter().any(|&parameter| {
            matches!(
                hir[parameter].kind,
                SymbolKind::Parameter(Parameter { is_type: true, .. })
            ) && holds_struct(&elaboration.type_of(body, parameter))
        });
        if overridden {
            return None;
        }
    }
    Some(ty)
}

/// Whether `ty` is a struct or union, or an array of them.
fn holds_struct(ty: &Ty) -> bool {
    fn packed(ty: &Packed) -> bool {
        match &ty.shape {
            Shape::Struct(_) => true,
            Shape::Array { element, .. } => packed(element),
            _ => false,
        }
    }
    match ty {
        Ty::Packed(ty) => packed(ty),
        Ty::Struct(_) => true,
        Ty::Array(array) => holds_struct(&array.element),
        Ty::Dynamic(array) => holds_struct(&array.element),
        Ty::Associative(array) => holds_struct(&array.element),
        _ => false,
    }
}

/// Whether `at` is a net, and if so the direction of the port it is: a net
/// declared as one, or a port of a module, interface or program that is
/// not a variable, as an input or inout is but with `var`, and an output
/// only with a data type and no net type.
fn net(design: &Design, at: SymbolRef) -> Option<Option<SyntaxKind>> {
    match &design.symbol(at).kind {
        SymbolKind::Net(_) => Some(None),
        SymbolKind::Port(_) => {
            let port = definition_port(design, at)?;
            let implicit = matches!(port.ty.kind, TypeKind::Implicit { .. });
            let direction = port.direction?;
            let net = match direction {
                INPUT_KW | INOUT_KW => port.keyword != Some(VAR_KW),
                OUTPUT_KW => match port.keyword {
                    Some(VAR_KW) => false,
                    Some(_) => true,
                    None => implicit,
                },
                _ => false,
            };
            net.then_some(Some(direction))
        }
        _ => None,
    }
}

/// The port `at` is, if it is one of a module, interface or program rather
/// than of a subroutine.
fn definition_port(design: &Design, at: SymbolRef) -> Option<&Port> {
    let hir = &design[at.file];
    let SymbolKind::Port(port) = &design.symbol(at).kind else {
        return None;
    };
    let home = design.symbol(at).scope;
    let owner = hir[home]
        .owner
        .filter(|_| hir[home].kind == ScopeKind::Definition)?;
    match hir[owner].kind {
        SymbolKind::Definition {
            keyword: MODULE_KW | INTERFACE_KW | PROGRAM_KW,
            ..
        } => Some(port),
        _ => None,
    }
}

/// What is wrong with `access`, if it writes what no write may reach: an
/// input that is a variable, which only its connection drives, or a
/// constant. What is written is the target of an assignment or an
/// increment, what an output or an inout connection drives, an output or
/// inout argument, and a member of a struct or a union written through; a
/// `ref` argument only shares what it is given, which a constant forbids
/// and an input does not. Only what a name alone writes is judged: through
/// a hierarchical name, it is another mistake, and a `force` or a clocking
/// block's drive is no write of these.
fn unwritable(elaboration: &Elaboration, file: FileId, access: &Access) -> Option<Diagnostic> {
    let design = elaboration.design();
    if !access.certain || access.base.is_some() {
        return None;
    }
    match access.write {
        Some(Write::Assign | Write::Argument | Write::Connection | Write::Shared) => {}
        Some(Write::Through) if own_part(elaboration, file, access) => {}
        _ => return None,
    }
    let declared = &design.symbol(access.symbol).name;
    // A span is placed in its own file's unit, so another file's, as a
    // package's constant or a `bind` into another file's definition names,
    // would point at nothing here.
    let declared_at = (access.symbol.file == file).then_some(declared.span);
    let input =
        definition_port(design, access.symbol).is_some_and(|port| port.direction == Some(INPUT_KW));
    if input && access.write != Some(Write::Shared) && net(design, access.symbol).is_none() {
        return Some(diagnostics::assigned_input(
            &declared.text,
            access.at,
            declared_at,
        ));
    }
    let what = match &design.symbol(access.symbol).kind {
        SymbolKind::Parameter(parameter) => match parameter.kind {
            ParameterKind::Overridable | ParameterKind::Demoted => "a parameter",
            ParameterKind::Local => "a local parameter",
            ParameterKind::Specparam => "a `specparam`",
        },
        SymbolKind::EnumMember { .. } => "an enum member",
        SymbolKind::Genvar(_) => "a genvar",
        SymbolKind::Port(port) if port.keyword == Some(CONST_KW) => "a `const ref` argument",
        SymbolKind::Variable(data) if data.keyword == Some(CONST_KW) => {
            // A class's constant declared without a value takes one in its
            // constructor.
            let constructor = match access.driver {
                Driver::Subroutine(at) => &*design[file][at].name.text == "new",
                _ => false,
            };
            if data.init.is_none() && constructor {
                return None;
            }
            "a `const` variable"
        }
        _ => return None,
    };
    Some(diagnostics::assigned_constant(
        &declared.text,
        what,
        access.at,
        declared_at,
    ))
}

/// Whether what `access` writes through its members is part of the value
/// its name holds: each member one of a struct or a union, as the type at
/// the definition's defaults has it. A member of an object or an interface
/// the name refers to is not, and where sema does not know the type, as a
/// type parameter's, it may be either.
fn own_part(elaboration: &Elaboration, file: FileId, access: &Access) -> bool {
    let hir = &elaboration.design()[file];
    let Some(mut at) = access.place else {
        return false;
    };
    let scope = match access.within {
        Some(within) => match hir[within].kind {
            SymbolKind::Definition { scope, .. } => scope,
            _ => return false,
        },
        None => hir.root(),
    };
    let body = elaboration.body_at(file, scope);
    loop {
        match hir[at].kind {
            ExprKind::Select { base, .. } => at = base,
            ExprKind::Member { base, .. } if elaboration.member(body, at).is_some() => at = base,
            ExprKind::Name(_) | ExprKind::Scoped { .. } => return true,
            _ => return false,
        }
    }
}

/// What `file` reaches through a port, or a virtual interface, that its
/// modport does not allow, the modport `restricts` gives it: a signal or a
/// subroutine the interface declares and the modport does not list, and a
/// write to what it lists as an input, among those `written` holds, the
/// file's accesses and how its members that name no symbol are written. A
/// parameter, a type and whatever else a modport cannot list is reached all
/// the same. One in a generate block that may not be built is a warning,
/// and one in a block never built is not told.
fn through_modports(
    elaboration: &Elaboration,
    file: FileId,
    built: Option<&Built>,
    written: (&[Access], &[(Span, Write)]),
    restricts: impl Fn(SymbolRef) -> Option<SymbolRef>,
    found: &mut Vec<Diagnostic>,
) {
    let design = elaboration.design();
    let hir = &design[file];
    let names = design.names(file);
    // How each member written is, by where its name stands; few files
    // hold a port of a modport, so it is made for the first.
    let writes = std::cell::OnceCell::new();
    let writes = || {
        writes.get_or_init(|| {
            let (accesses, members) = written;
            let through = (accesses.iter())
                .filter(|access| access.base.is_some() && access.certain)
                .filter_map(|access| Some((access.at, access.write?)));
            through
                .chain(members.iter().copied())
                .collect::<FxHashMap<Span, Write>>()
        })
    };
    for &(id, scope) in names.ported() {
        let ExprKind::Member { base, name } = &hir[id].kind else {
            continue;
        };
        let (head, _) = crate::resolve::selected(hir, *base);
        let Some(Resolution::Declared(port)) = names.expr(head) else {
            continue;
        };
        let Some(modport) = restricts(port) else {
            continue;
        };
        let theirs = &design[modport.file];
        let SymbolKind::Modport(items) = &theirs[modport.symbol].kind else {
            continue;
        };
        let interface = theirs[modport.symbol].scope;
        let generated = match hir.enclosing(scope, ScopeKind::Generate) {
            None => Generated::No,
            Some(block) => fate(design, file, block, built),
        };
        if generated == Generated::Never {
            continue;
        }
        // What the interface declares by that name; a modport expression's
        // entry is none of it.
        let member = match names.expr(id) {
            Some(Resolution::Declared(member)) => Some(member),
            _ => None,
        };
        let modport = &theirs[modport.symbol].name.text;
        let listed = items.iter().find(|item| item.name.text == name.text);
        let diagnostic = match (listed, member) {
            // What the interface leaves opaque may hold another entry.
            (None, Some(member)) if !theirs[interface].opaque => {
                let kept = matches!(
                    design.symbol(member).kind,
                    SymbolKind::Net(_)
                        | SymbolKind::Variable(_)
                        | SymbolKind::Port(_)
                        | SymbolKind::Subroutine { .. }
                        | SymbolKind::Clocking(_)
                );
                let Some(owner) = theirs[interface].owner.filter(|_| kept) else {
                    continue;
                };
                let interface = &theirs[owner].name.text;
                diagnostics::not_in_modport(interface, modport, &name.text, name.span)
            }
            (Some(item), _) if item.direction == INPUT_KW => {
                let writes = match writes().get(&name.span) {
                    Some(Write::Assign | Write::Argument | Write::Connection) => true,
                    // A member of it written is part of it where it holds
                    // only bits, rather than something it reaches.
                    Some(Write::Through) => member.is_some_and(|member| {
                        let body = elaboration.body_at(member.file, interface);
                        matches!(design.symbol(member).kind, SymbolKind::Net(_))
                            || (!design.is_implicit(member)
                                && matches!(
                                    elaboration.type_of(body, member.symbol),
                                    Ty::Packed(_)
                                ))
                    }),
                    _ => false,
                };
                if !writes {
                    continue;
                }
                diagnostics::assigned_modport_input(modport, &name.text, name.span)
            }
            _ => continue,
        };
        found.push(match generated {
            Generated::Maybe => Diagnostic {
                severity: Severity::Warning,
                ..diagnostic
            },
            _ => diagnostic,
        });
    }
}

/// Whether `expr`, past its selects, names a scope of the hierarchy: an
/// instance, a generate block, or a definition named from the top. An
/// interface port's member is not one, as it is the interface's.
fn through_hierarchy(design: &Design, file: FileId, expr: ExprId) -> bool {
    let (head, _) = crate::resolve::selected(&design[file], expr);
    let Some(Resolution::Declared(at)) = design.names(file).expr(head) else {
        return false;
    };
    match design.symbol(at).kind {
        SymbolKind::Instance(Instance { gate, .. }) => gate.is_none(),
        SymbolKind::Block(_) => true,
        SymbolKind::Definition { keyword, .. } => keyword != PACKAGE_KW,
        _ => false,
    }
}

/// The bounds of each dimension a declaration of `kind` writes, which must
/// be constant: of its type, the members of a struct in it and the base of
/// an enum, or of an array of instances.
fn declared_bounds(hir: &Hir, kind: &SymbolKind, bounds: &mut Vec<ExprId>) {
    fn of_type(hir: &Hir, ty: &Type, bounds: &mut Vec<ExprId>) {
        match &ty.kind {
            TypeKind::Struct { fields, .. } => {
                for field in fields {
                    of_type(hir, &field.ty, bounds);
                }
            }
            TypeKind::Enum(id) => of_type(hir, &hir[*id].base, bounds),
            _ => {}
        }
        dims(&ty.dims, bounds);
    }
    fn dims(dims: &[Dim], bounds: &mut Vec<ExprId>) {
        for dim in dims {
            match dim {
                Dim::Range(left, right) => bounds.extend([*left, *right]),
                Dim::Single(size) => bounds.push(*size),
                Dim::Empty | Dim::Wildcard => {}
            }
        }
    }
    match kind {
        SymbolKind::Typedef(written)
        | SymbolKind::Port(Port { ty: written, .. })
        | SymbolKind::Parameter(Parameter { ty: written, .. })
        | SymbolKind::Net(Data { ty: written, .. })
        | SymbolKind::Variable(Data { ty: written, .. }) => of_type(hir, written, bounds),
        SymbolKind::Instance(instance) => dims(&instance.dims, bounds),
        _ => {}
    }
}

/// Whether the system function `name` asks of a type or its dimensions,
/// as `$bits` does: what it is given is not read, so its value is a
/// constant whatever that is.
pub fn is_type_query(name: &str) -> bool {
    matches!(
        name,
        "$bits"
            | "$size"
            | "$left"
            | "$right"
            | "$low"
            | "$high"
            | "$increment"
            | "$dimensions"
            | "$unpacked_dimensions"
            | "$typename"
            | "$isunbounded"
    )
}

/// Whether a call of the system function `name` is a constant where its
/// arguments are: one the standard lets a constant expression call, as
/// `$clog2` is, and `$urandom` and `$time` are not. A query of a type is
/// one whatever it is given, [`is_type_query`].
pub fn is_constant_function(name: &str) -> bool {
    matches!(
        name,
        // Timescales.
        "$timeunit"
            | "$timeprecision"
            // Conversions.
            | "$rtoi"
            | "$itor"
            | "$realtobits"
            | "$bitstoreal"
            | "$shortrealtobits"
            | "$bitstoshortreal"
            | "$signed"
            | "$unsigned"
            // Mathematics.
            | "$clog2"
            | "$ln"
            | "$log10"
            | "$exp"
            | "$sqrt"
            | "$pow"
            | "$floor"
            | "$ceil"
            | "$sin"
            | "$cos"
            | "$tan"
            | "$asin"
            | "$acos"
            | "$atan"
            | "$atan2"
            | "$hypot"
            | "$sinh"
            | "$cosh"
            | "$tanh"
            | "$asinh"
            | "$acosh"
            | "$atanh"
            // Bit vectors.
            | "$countbits"
            | "$countones"
            | "$onehot"
            | "$onehot0"
            | "$isunknown"
            | "$sformatf"
    )
}

/// The names `expr`, an expression that must be constant, reads the value
/// of. Not the base of a member, which may be an interface port's or have
/// a method that asks only its type, nor what a query of a type or its
/// dimensions asks about, nor a pattern's key, which names a member.
fn constant_reads(hir: &Hir, expr: ExprId, read: &mut Vec<ExprId>) {
    match &hir[expr].kind {
        ExprKind::Name(_) | ExprKind::Scoped { .. } => read.push(expr),
        ExprKind::Member { .. } | ExprKind::Type(_) => {}
        ExprKind::Call { callee, .. } if matches!(&hir[*callee].kind, ExprKind::System(name) if is_type_query(name)) =>
            {}
        ExprKind::Pattern { ty, items } => {
            if let Some(ty) = ty {
                constant_reads(hir, *ty, read);
            }
            for item in items {
                constant_reads(hir, item.value, read);
            }
        }
        _ => hir.expr_children(expr, |child| {
            if let Node::Expr(child) = child {
                constant_reads(hir, child, read);
            }
        }),
    }
}

/// Whether an instance stands in a generate block, and whether that is
/// built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Generated {
    No,
    Built,
    /// Maybe, for all sema knows.
    Maybe,
    /// Never, in a definition the tops build.
    Never,
}

/// Whether the generate block `block` of `file` is built: if it or one
/// around it is undecided, maybe; otherwise never, if its definition is
/// built.
pub(crate) fn fate(
    design: &Design,
    file: FileId,
    block: ScopeId,
    built: Option<&Built>,
) -> Generated {
    let Some(built) = built else {
        return Generated::Maybe;
    };
    let hir = &design[file];
    if built.fate(file, block) == Some(Fate::Built) {
        return Generated::Built;
    }
    let mut at = Some(block);
    while let Some(scope) = at {
        match hir[scope].kind {
            ScopeKind::Definition => {
                let reached = hir[scope]
                    .owner
                    .is_some_and(|symbol| built.reaches(SymbolRef { file, symbol }));
                return if reached {
                    Generated::Never
                } else {
                    Generated::Maybe
                };
            }
            ScopeKind::File => return Generated::Maybe,
            _ if built.fate(file, scope) == Some(Fate::Undecided) => return Generated::Maybe,
            _ => {}
        }
        at = hir[scope].parent;
    }
    Generated::Maybe
}

/// Whether there are tops and none builds a body of `definition`.
fn unreached(built: Option<&Built>, definition: SymbolRef) -> bool {
    built.is_some_and(|built| !built.reaches(definition))
}

const UNBUILT: &str = "in a definition no top builds, so an error only if one does";

/// `name`, which should name a definition and which no file declares: an
/// error, unless it stands in what no top builds, whose own needs a design
/// need not list.
fn unknown_definition(name: &Name, unbuilt: bool) -> Diagnostic {
    let mut diagnostic = diagnostics::unknown_definition(&name.text, name.span);
    if unbuilt {
        diagnostic.severity = Severity::Warning;
        diagnostic.notes.push(UNBUILT.to_string());
    }
    diagnostic
}

/// An instance of a definition no file declares, or whose connections or
/// overrides its definition does not take. One that may not be built may
/// stand in a branch elaboration never takes, for a definition no file
/// needs to declare, so its definition is not looked for and what its
/// connections get wrong is a warning. Where no top builds what it stands
/// in, `unbuilt`, each of these is one.
fn instantiated(
    design: &Design,
    symbol: SymbolRef,
    instance: &Instance,
    generated: Generated,
    unbuilt: bool,
    found: &mut Vec<Diagnostic>,
) {
    if instance.gate.is_some() {
        return;
    }
    let name = &design.symbol(symbol).name;
    let generated = generated == Generated::Maybe;
    let definition = &instance.definition;
    let Some(at) = design.instantiated(symbol) else {
        if !generated && !design.spelled_opaque(&definition.text) {
            found.push(unknown_definition(definition, unbuilt));
        }
        return;
    };
    let SymbolKind::Definition {
        keyword,
        scope,
        ports,
        ports_known,
        overridable,
        parameters_known,
        ..
    } = &design.symbol(at).kind
    else {
        return;
    };
    let hir = &design[at.file];
    // A local parameter exists, but cannot be overridden.
    let local = |name: &str| {
        design.declared(at.file, *scope, name).is_some_and(
            |symbol| matches!(&hir[symbol].kind, SymbolKind::Parameter(it) if it.is_local()),
        )
    };

    let ports = Takes {
        what: "port",
        definition: &definition.text,
        hir,
        formals: ports,
        local: &|_| false,
        known: *ports_known,
    };
    let mut wrong = Vec::new();
    let here = &design[symbol.file];
    wrong.extend(mixed("port", here, &instance.connections));
    ports.given(&instance.connections, name.span, &mut wrong);
    // Unconnected, an interface port's members name nothing, and a `ref`
    // port refers to nothing.
    for (port, _) in bind::unconnected(design, symbol).unwrap_or_default() {
        let interface = design.interface_port(port).is_some();
        let reference = matches!(
            &design.symbol(port).kind,
            SymbolKind::Port(Port {
                direction: Some(REF_KW),
                ..
            })
        );
        if interface || reference {
            let port = &design.symbol(port).name.text;
            let diagnostic =
                diagnostics::port_not_connected(interface, &definition.text, port, name.span);
            wrong.push(diagnostic);
        }
    }
    let parameters = Takes {
        what: "parameter",
        definition: &definition.text,
        hir,
        formals: overridable,
        local: &local,
        known: *parameters_known,
    };
    // What a UDP's instance gives in `#( … )` is its delay.
    if *keyword != PRIMITIVE_KW {
        wrong.extend(mixed("parameter", here, &instance.parameters));
        parameters.given(&instance.parameters, definition.span, &mut wrong);
    }
    // The standard makes it an error once the instance is built, which an
    // instance in a generate branch, or in what no top builds, may never be.
    let maybe = match (unbuilt, generated) {
        (true, _) => Some(UNBUILT),
        (_, true) => Some("in a generate construct, so an error only if elaboration builds it"),
        _ => None,
    };
    if let Some(note) = maybe {
        for diagnostic in &mut wrong {
            diagnostic.severity = Severity::Warning;
            diagnostic.notes.push(note.to_string());
        }
    }
    found.append(&mut wrong);
}

/// A call's arguments that its subroutine does not take, where sema
/// resolves it to a function, a task, a class's method, a DPI import or a
/// `let`.
fn called(
    design: &Design,
    file: FileId,
    callee: ExprId,
    args: &[Arg],
    found: &mut Vec<Diagnostic>,
) {
    let hir = &design[file];
    let (at, by_super) = match &hir[callee].kind {
        ExprKind::Name(_) => (hir[callee].span, false),
        ExprKind::Member { base, name } => {
            let by_super = matches!(hir[*base].kind, ExprKind::Keyword(SUPER_KW));
            (name.span, by_super)
        }
        ExprKind::Scoped { name, .. } => (name.span, false),
        _ => return,
    };
    let Some(Resolution::Declared(subroutine)) = design.names(file).expr(callee) else {
        return;
    };
    let declared = design.symbol(subroutine);
    let (SymbolKind::Subroutine { scope, ports, .. } | SymbolKind::Let { scope, ports, .. }) =
        &declared.kind
    else {
        return;
    };
    // `new` alone constructs whatever it is assigned to, not the class
    // whose constructor the name finds.
    if &*declared.name.text == "new" && !by_super {
        return;
    }
    if guessed(design, subroutine) {
        return;
    }
    let theirs = &design[subroutine.file];
    let opaque = |arg: &Arg| matches!(arg, Arg::Positional(Some(value)) if matches!(hir[*value].kind, ExprKind::Opaque(_)));
    let takes = Takes {
        what: "argument",
        definition: &declared.name.text,
        hir: theirs,
        formals: ports,
        local: &|_| false,
        known: !theirs[*scope].opaque && !args.iter().any(opaque),
    };
    takes.given(args, at, found);
    takes.missing(args, at, found);
}

/// Whether `at` is declared in a package, module, interface or program that
/// more than one file declares, so which declaration a compiler keeps, and
/// what it declares, is a guess.
fn guessed(design: &Design, at: SymbolRef) -> bool {
    let hir = &design[at.file];
    let mut scope = Some(design.symbol(at).scope);
    while let Some(id) = scope {
        if let Some(owner) = hir[id].owner
            && let SymbolKind::Definition { keyword, .. } = hir[owner].kind
        {
            let name = &hir[owner].name.text;
            let twice = match keyword {
                PACKAGE_KW => design.is_ambiguous(name),
                _ => design.is_declared_twice(name),
            };
            if twice {
                return true;
            }
        }
        scope = hir[id].parent;
    }
    false
}

/// What a definition takes: its ports, or the parameters an instance may
/// override; or what a subroutine takes, its arguments.
struct Takes<'a> {
    what: &'static str,
    definition: &'a str,
    /// Where `formals` are declared.
    hir: &'a Hir,
    formals: &'a [SymbolId],
    /// Whether a name is a local parameter, which exists and cannot be
    /// overridden.
    local: &'a dyn Fn(&str) -> bool,
    /// Whether `formals` is all of them.
    known: bool,
}

impl Takes<'_> {
    /// Checks `args` against what is taken; `at` is where a count is
    /// reported.
    fn given(&self, args: &[Arg], at: Span, found: &mut Vec<Diagnostic>) {
        let bound = bind::formals(self.hir, self.formals, args);
        let has = self.formals.len();
        let extra = (args.iter().zip(&bound))
            .filter(|(arg, formal)| matches!(arg, Arg::Positional(_)) && formal.is_none())
            .count();
        if self.known && extra > 0 {
            found.push(diagnostics::too_many(
                self.what,
                self.definition,
                has + extra,
                has,
                at,
            ));
        }
        let mut seen: FxHashMap<&str, Span> = FxHashMap::default();
        for (arg, formal) in args.iter().zip(&bound) {
            let (Arg::Named { name, .. } | Arg::Implicit { name, .. }) = arg else {
                continue;
            };
            if let Some(&first) = seen.get(&*name.text) {
                found.push(diagnostics::connected_twice(
                    self.what, &name.text, name.span, first,
                ));
                continue;
            }
            seen.insert(&name.text, name.span);
            if formal.is_some() {
                continue;
            }
            let text = &*name.text;
            if (self.local)(text) {
                found.push(diagnostics::local_parameter(
                    self.definition,
                    text,
                    name.span,
                ));
            } else if self.known {
                let definition = self.definition;
                found.push(diagnostics::unknown_connection(
                    self.what, definition, text, name.span,
                ));
            }
        }
    }

    /// Reports each formal without a default that `args` give no value,
    /// leaving it out or empty; `at` is where each is reported.
    fn missing(&self, args: &[Arg], at: Span, found: &mut Vec<Diagnostic>) {
        if !self.known {
            return;
        }
        let bound = bind::formals(self.hir, self.formals, args);
        let given: FxHashSet<SymbolId> = (args.iter().zip(bound))
            .filter(|(arg, _)| match arg {
                Arg::Positional(value) | Arg::Named { value, .. } => value.is_some(),
                Arg::Implicit { .. } => true,
                Arg::Wildcard(_) => false,
            })
            .filter_map(|(_, formal)| formal)
            .collect();
        for &formal in self.formals {
            let SymbolKind::Port(port) = &self.hir[formal].kind else {
                continue;
            };
            if port.default.is_none() && !given.contains(&formal) {
                let name = &self.hir[formal].name;
                let missing = diagnostics::missing_argument(self.definition, &name.text, at);
                found.push(missing);
            }
        }
    }
}

/// Where `args`, written in `hir`, mix arguments by position and by name as
/// the standard does not allow: an instance gives its `what`, "port" or
/// "parameter", all one way, `.*` by name, and a call gives its arguments
/// by position first. Reported at the first argument out of place. A
/// position left empty, as a trailing comma leaves one, gives nothing
/// either way, so is neither kind; a list holding what is not lowered may
/// hold either, so is not judged.
fn mixed(what: &'static str, hir: &Hir, args: &[Arg]) -> Option<Diagnostic> {
    // Where each argument is written, and whether by name.
    let mut kinds = Vec::new();
    for arg in args {
        let kind = match arg {
            Arg::Positional(None) => continue,
            Arg::Positional(Some(value)) => match hir[*value].kind {
                ExprKind::Opaque(_) => return None,
                _ => (hir[*value].span, false),
            },
            Arg::Named { name, .. } | Arg::Implicit { name, .. } => (name.span, true),
            Arg::Wildcard(at) => (*at, true),
        };
        kinds.push(kind);
    }
    let named = match what {
        "argument" => true,
        _ => kinds.first()?.1,
    };
    let first = kinds.iter().position(|&(_, by_name)| by_name == named)?;
    let &(at, _) = (kinds[first..].iter()).find(|&&(_, by_name)| by_name != named)?;
    Some(diagnostics::mixed_arguments(what, at, kinds[first]))
}

/// Whether the paths of `bind` are one, which names an instance.
fn names_instance(design: &Design, file: FileId, bind: &Bind) -> bool {
    let &[path] = bind.paths.as_slice() else {
        return false;
    };
    match design.names(file).expr(path) {
        Some(Resolution::Declared(at)) => {
            matches!(design.symbol(at).kind, SymbolKind::Instance(_))
        }
        _ => false,
    }
}

/// The parameters of `definition` without a default that are not among those
/// `given` a value, by an instance or to a top. A prototype's are its definition's, which
/// another file declares.
fn unset(
    elaboration: &Elaboration,
    given: &[SymbolId],
    definition: SymbolRef,
    defparams: &FxHashSet<Box<str>>,
) -> Vec<SymbolId> {
    let design = elaboration.design();
    let SymbolKind::Definition {
        overridable,
        parameters_known: true,
        prototype: false,
        ..
    } = &design.symbol(definition).kind
    else {
        return Vec::new();
    };
    let hir = &design[definition.file];
    (overridable.iter().copied())
        .filter(|&id| {
            matches!(
                &hir[id].kind,
                SymbolKind::Parameter(Parameter { value: None, .. })
            )
        })
        .filter(|&id| !defparams.contains(&hir[id].name.text))
        .filter(|&id| !given.contains(&id))
        .collect()
}

/// The name each `defparam` in the design sets, the last of its path.
fn defparam_names(elaboration: &Elaboration) -> FxHashSet<Box<str>> {
    let mut names = FxHashSet::default();
    for (_, hir) in elaboration.design().files() {
        for (_, scope) in hir.scopes() {
            for member in &scope.members {
                let Member::Defparam(assignments) = member else {
                    continue;
                };
                for &assignment in assignments {
                    let ExprKind::Assign { lhs, .. } = hir[assignment].kind else {
                        continue;
                    };
                    match &hir[lhs].kind {
                        ExprKind::Member { name, .. } => names.insert(name.text.clone()),
                        ExprKind::Name(name) => names.insert(name.clone()),
                        _ => continue,
                    };
                }
            }
        }
    }
    names
}

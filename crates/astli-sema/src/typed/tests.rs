//! Each typed body agrees with the queries it is built from: every
//! expression's own type is [`Walked::expr_type`]'s; each tree, read back
//! as contexts, is the one [`Walked::context`] gives its root, each value
//! where it stands [`Walked::eval_in`]'s; and each conversion
//! [`TypedBody::conversions`] lists stands at the type it is given to.
//! And each [`Place`] is a declaration its frame lists, but for the kinds
//! [`Place`] names.
//! Over every frame of each file of `tests/data` elaborated alone, each of
//! its definitions at its defaults, and its packages; and of the corpus,
//! and of each benchmark variant built from its top.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_testing::{benchmarks, corpus};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use super::*;
use crate::conversions::ConversionKind;
use crate::design::Design;
use crate::elab::TopSetting;
use crate::lower;
use crate::unknown::Reason;

/// A typed expression read back as the context it gives: the node it
/// stands for, and the conversions above it.
struct Read {
    context: Context,
    /// The outermost node: the expression, or a conversion of it.
    outer: ExprId,
    /// The expression's node, below its conversions.
    node: ExprId,
}

/// The contexts the tree at `root` gives, each before those of its
/// operands, as [`Walked::context`] gives them.
fn read(typed: &TypedBody, root: ExprId, out: &mut Vec<Read>) {
    let outer = root;
    let mut target = None;
    let mut ty = None;
    let mut at = root;
    // A conversion stands above what it converts: a given one outermost.
    while let ExprKind::Convert { operand, how, .. } = &typed[at].kind {
        match how {
            How::Operand => ty = Some(typed[at].ty.clone()),
            _ => target = Some(typed[at].ty.clone()),
        }
        at = *operand;
    }
    let node = &typed[at];
    let ty = ty.unwrap_or_else(|| node.ty.clone());
    out.push(Read {
        context: Context {
            expr: node.hir,
            own: node.own.clone(),
            // Given to what it already is, it stands with no conversion.
            target: Some(target.unwrap_or_else(|| ty.clone())),
            ty,
        },
        outer,
        node: at,
    });
    let mut operands = Vec::new();
    // The walk does not go into a constraint, of which each is a root.
    if !matches!(node.kind, ExprKind::Constrained { .. }) {
        typed.operands(at, |operand| operands.push(operand));
    }
    for operand in operands {
        read(typed, operand, out);
    }
}

/// The type a conversion's value is given to, as the elaboration has it;
/// `None` for one this view does not give, or a comparison.
fn target(
    elaboration: &Elaboration,
    typed: &TypedBody,
    walked: &Walked,
    kind: &ConversionKind,
) -> Option<(hir::ExprId, Ty)> {
    let symbol_type = |symbol| {
        let file = typed.file();
        elaboration.symbol_type(typed.body(), SymbolRef { file, symbol })
    };
    let (value, ty) = match *kind {
        ConversionKind::Assign {
            op: EQ | LT_EQ,
            lhs,
            rhs,
        } => (rhs, walked.expr_type(typed[lhs].hir)),
        ConversionKind::Init { data, value } => (value, symbol_type(data.symbol)),
        ConversionKind::Default { parameter, value } => (value, symbol_type(parameter.symbol)),
        ConversionKind::Override {
            instance,
            parameter,
            value,
        } => (value, elaboration.type_of(instance.body, parameter)),
        ConversionKind::Connection {
            instance,
            connection,
            output: false,
        } => match connection.value {
            Connected::Expr(value) => (value, elaboration.type_of(instance.body, connection.port)),
            _ => return None,
        },
        ConversionKind::Argument { formal, value, .. } => {
            let ty = elaboration.symbol_type(typed.body(), formal);
            // Only the specialization that the method is called in says.
            if ty.reason() == Some(Reason::Unset) {
                return None;
            }
            (value, ty)
        }
        ConversionKind::Return { function, value } => (value, symbol_type(function.symbol)),
        _ => return None,
    };
    Some((typed[value].hir, ty))
}

/// What a typed body declares, each with its type where it gives one.
fn declarations(typed: &TypedBody) -> FxHashMap<SymbolId, Option<Ty>> {
    let mut declared = FxHashMap::default();
    let mut locals: Vec<&Data> = Vec::new();
    let mut members: Vec<&Member> = typed.members().iter().collect();
    while let Some(member) = members.pop() {
        match member {
            Member::Data(data) => locals.push(data),
            Member::Parameter(it) => drop(declared.insert(it.symbol, Some(it.ty.clone()))),
            Member::Declare { symbol, ty, .. } => drop(declared.insert(*symbol, ty.clone())),
            Member::Instance(Instance { symbol, .. }) | Member::Leaf { symbol, .. } => {
                declared.insert(*symbol, None);
            }
            Member::Subroutine(it) => {
                declared.insert(it.symbol, it.returns.clone());
                for formal in &it.formals {
                    declared.insert(formal.symbol, Some(formal.ty.clone()));
                }
                locals.extend(&it.locals);
            }
            Member::Class {
                symbol,
                members: inner,
            } => {
                declared.insert(*symbol, None);
                members.extend(inner);
            }
            _ => {}
        }
    }
    for (_, stmt) in typed.stmts() {
        match &stmt.kind {
            StmtKind::Block { locals: it, .. }
            | StmtKind::If { locals: it, .. }
            | StmtKind::For { locals: it, .. }
            | StmtKind::Foreach { locals: it, .. } => locals.extend(it),
            StmtKind::Case { items, .. } => {
                locals.extend(items.iter().flat_map(|item| &item.locals));
            }
            _ => {}
        }
    }
    for (_, expr) in typed.exprs() {
        if let ExprKind::Conditional { locals: it, .. } = &expr.kind {
            locals.extend(it);
        }
    }
    declared.extend(locals.iter().map(|it| (it.symbol, Some(it.ty.clone()))));
    declared
}

/// Every place `typed` gives.
fn places(typed: &TypedBody, walked: &Walked, built: &Built) -> FxHashSet<Place> {
    let mut places = FxHashSet::default();
    for (id, expr) in typed.exprs() {
        match &expr.kind {
            ExprKind::Name(_) => places.extend(typed.place(walked, built, id)),
            // An argument's formal is where the subroutine is.
            ExprKind::Call { callee, args, .. } => {
                let Some(callee) = typed.place(walked, built, *callee) else {
                    continue;
                };
                places.extend(args.iter().filter_map(|arg| arg.formal).map(
                    |symbol| match callee {
                        Place::Frame { frame, .. } => Place::Frame { frame, symbol },
                        Place::Shared { body, .. } => Place::Shared { body, symbol },
                    },
                ));
            }
            _ => {}
        }
    }
    for member in typed.members() {
        if let Member::Instance(instance) = member {
            for connection in &instance.connections {
                if let Connected::Wildcard { place, .. } = connection.value {
                    places.extend(place);
                }
            }
        }
    }
    places
}

/// What one frame declares and the places it gives, and what it and the
/// queries disagree on, each at an expression of a file.
struct Checked {
    declared: FxHashSet<SymbolRef>,
    places: FxHashSet<Place>,
    found: Vec<(FileId, hir::ExprId, String)>,
}

/// What the typed bodies of the tops and the packages `built` and the
/// queries disagree on; and that each place they give is a declaration
/// listed by the frame it is in.
fn disagreements(
    elaboration: &Elaboration,
    built: &[Built; 2],
) -> Vec<(FileId, hir::ExprId, String)> {
    let design = elaboration.design();
    let [tops, packages] = built
        .each_ref()
        .map(|built| check_frames(elaboration, built));
    let mut unlisted = Vec::new();
    for (frames, own) in [(&tops, &built[0]), (&packages, &built[1])] {
        for (at, place) in (frames.iter().enumerate())
            .flat_map(|(at, frame)| frame.places.iter().map(move |place| (at, place)))
        {
            let (symbol, declares) = match place {
                Place::Frame { frame, symbol } => (symbol, Some(&frames[*frame])),
                Place::Shared { body, symbol } => {
                    let frame = built[1].frame_of(*body);
                    (symbol, frame.map(|frame| &packages[frame]))
                }
            };
            let declared = design.symbol(*symbol);
            let excepted = match declares {
                Some(_) => match declared.kind {
                    // A label.
                    SymbolKind::Block(_) | SymbolKind::Label(_) => true,
                    // The iterator of a `with`.
                    SymbolKind::Iterator(_) => true,
                    // A constant a block or a subroutine declares.
                    SymbolKind::Parameter(_) | SymbolKind::EnumMember { .. } => matches!(
                        design[symbol.file][declared.scope].kind,
                        hir::ScopeKind::Block | hir::ScopeKind::Subroutine
                    ),
                    _ => false,
                },
                // A file's top level, which is no frame.
                None => {
                    let hir = &design[symbol.file];
                    hir.enclosing(declared.scope, hir::ScopeKind::Definition)
                        .is_none()
                }
            };
            if !excepted && !declares.is_some_and(|frame| frame.declared.contains(symbol)) {
                unlisted.push(format!(
                    "{} names `{}`, {:.40}",
                    own.frames()[at].path,
                    declared.name.text,
                    format!("{:?}", declared.kind),
                ));
            }
        }
    }
    assert!(unlisted.is_empty(), "not listed:\n{}", unlisted.join("\n"));
    (tops.into_iter().chain(packages))
        .flat_map(|frame| frame.found)
        .collect()
}

fn check_frames(elaboration: &Elaboration, built: &Built) -> Vec<Checked> {
    TypedBody::each(elaboration, built, |typed, walked| {
        let mut checked = check_body(elaboration, built, &typed, walked);
        // What a `bind` adds is typed in its own file, and read with a walk
        // for it.
        for member in typed.members() {
            if let Member::Added(added) = member {
                let walked = elaboration.walk_in(added.body(), added.file());
                let added = check_body(elaboration, built, added, &walked);
                checked.places.extend(added.places);
                checked.found.extend(added.found);
            }
        }
        checked
    })
}

/// What `typed`, a frame's body or what a `bind` adds to it, and the queries
/// disagree on.
fn check_body(
    elaboration: &Elaboration,
    built: &Built,
    typed: &TypedBody,
    walked: &Walked,
) -> Checked {
    let mut found = Vec::new();
    let frame = &built.frames()[typed.frame()];
    let file = typed.file();
    let hir = &elaboration.design()[file];
    let mut say = |expr: hir::ExprId, what: String| {
        found.push((file, expr, format!("in {}: {what}", frame.path)))
    };

    // Each node's parent, and the roots, which have none.
    let mut parent = vec![None; typed.exprs.len()];
    for (id, _) in typed.exprs() {
        typed.operands(id, |operand| parent[operand.index()] = Some(id));
    }
    for (id, expr) in typed.exprs() {
        if !matches!(expr.kind, ExprKind::Convert { .. }) {
            let own = walked.expr_type(expr.hir);
            if expr.own != own {
                say(expr.hir, format!("own type {}, expr_type {own}", expr.own));
            }
        }
        // A constant inside what it is folded from, at its own type.
        if !matches!(expr.kind, ExprKind::Convert { .. })
            && expr.ty == expr.own
            && parent[id.index()].is_some_and(|it| typed[it].hir != expr.hir)
            && let Some(value) = typed.value(walked, id)
        {
            let evaluated = walked.eval(expr.hir);
            if value != evaluated {
                say(
                    expr.hir,
                    format!("folded to {value}, eval gives {evaluated}"),
                );
            }
        }
        // A name is at the frame around this one, or this one, that
        // holds what it resolves to: its body declares it, or for a
        // genvar, the iteration that builds the frame's block.
        if let Some(Place::Frame { frame: at, symbol }) = &typed.place(walked, built, id)
            && !matches!(hir[expr.hir].kind, hir::ExprKind::Member { .. })
        {
            let resolved = match elaboration.names(file).expr(expr.hir) {
                Some(Resolution::Declared(it)) => Some(it),
                _ => None,
            };
            let frames = built.frames();
            let around = std::iter::successors(Some(typed.frame()), |&it| frames[it].parent)
                .any(|it| it == *at);
            let owner = elaboration.owner(elaboration.cx(frame.body), *symbol);
            let body = frames[*at].body;
            let holds = owner == Some(body) || owner.is_some() && owner == elaboration.parent(body);
            if resolved != Some(*symbol) || !around || !holds {
                say(
                    expr.hir,
                    format!("at {}, which does not hold it", frames[*at].path),
                );
            }
        }
    }

    // Each declaration has the type its symbol does.
    let mut declared = FxHashSet::default();
    for (symbol, ty) in declarations(typed) {
        let at = SymbolRef { file, symbol };
        let theirs = elaboration.symbol_type(frame.body, at);
        if let Some(ty) = ty {
            let name = &elaboration.design().symbol(at).name.text;
            assert_eq!(ty, theirs, "{name} in {}", frame.path);
        }
        declared.insert(at);
    }

    // The case each selector and label is compared in.
    let mut compared: FxHashMap<hir::ExprId, Ty> = FxHashMap::default();
    for (_, stmt) in typed.stmts() {
        if let hir::StmtKind::Case {
            selector: Some(selector),
            items,
            keyword,
            matches: false,
            ..
        } = &hir[stmt.hir].kind
            && *keyword != RANDCASE_KW
        {
            let labels: Vec<_> = items.iter().flat_map(|it| it.labels.clone()).collect();
            let ty = walked.case_type(*selector, &labels);
            for expr in labels.iter().chain([selector]) {
                compared.insert(*expr, ty.clone());
            }
        }
    }

    // Each conversion's value, and the type it is given to.
    let mut given: FxHashMap<hir::ExprId, Ty> = FxHashMap::default();
    let mut conversions = Vec::new();
    typed.conversions(|conversion| conversions.push(conversion.kind));
    for kind in &conversions {
        if let Some((value, ty)) = target(elaboration, typed, walked, kind) {
            given.insert(value, ty);
        }
    }
    // A parameter's default, which the conversions list only where no
    // override is given, is typed whatever an instance gives; and an
    // override of an array of instances.
    let mut members: Vec<&Member> = typed.members().iter().collect();
    while let Some(member) = members.pop() {
        match member {
            Member::Parameter(Parameter {
                symbol,
                default: Some(_),
                ..
            }) => {
                if let SymbolKind::Parameter(hir::Parameter {
                    value: Some(value), ..
                }) = hir[*symbol].kind
                {
                    let at = SymbolRef {
                        file,
                        symbol: *symbol,
                    };
                    given.insert(value, elaboration.symbol_type(frame.body, at));
                }
            }
            // An array of instances, whose overrides the conversions
            // leave out with its connections.
            Member::Instance(Instance {
                array: true,
                body,
                overrides,
                ..
            }) => {
                for (parameter, value) in overrides {
                    let ty = elaboration.type_of(*body, *parameter);
                    given.insert(typed[*value].hir, ty);
                }
            }
            // An input's default, which only a call that leaves the
            // input out would give.
            Member::Subroutine(it) => {
                for formal in &it.formals {
                    if let (INPUT_KW, Some(default)) = (formal.direction, formal.default) {
                        given.insert(typed[default].hir, formal.ty.clone());
                    }
                }
            }
            Member::Class { members: inner, .. } => members.extend(inner),
            _ => {}
        }
    }

    // Each root against the walk's contexts, and the values where each
    // stands.
    let mut outermost: FxHashMap<hir::ExprId, Vec<ExprId>> = FxHashMap::default();
    let mut contexts = 0;
    for (root, expr) in typed.exprs() {
        if parent[root.index()]
            .is_some_and(|it| !matches!(typed[it].kind, ExprKind::Constrained { .. }))
        {
            continue;
        }
        let mut read_back = Vec::new();
        read(typed, root, &mut read_back);
        let stands = match (given.get(&expr.hir), compared.get(&expr.hir)) {
            (Some(ty), _) => Root::Given(ty),
            (None, Some(ty)) => Root::At(ty),
            (None, None) => Root::Own,
        };
        let mut walk = Vec::new();
        walked.context(expr.hir, stands, |context| walk.push(context));
        // A hierarchical name's base names a scope, and is dropped.
        let mut dropped = Vec::new();
        for read in &read_back {
            if let hir::ExprKind::Member { .. } = hir[read.context.expr].kind
                && let ExprKind::Name(_) = typed[read.node].kind
            {
                inside(hir, read.context.expr, &mut dropped);
            }
        }
        walk.retain(|context| !dropped.contains(&context.expr));
        let key = |context: &Context| {
            let target = context.target.clone().unwrap_or_else(|| context.ty.clone());
            (
                context.expr,
                context.own.clone(),
                context.ty.clone(),
                target,
            )
        };
        let ours: Vec<_> = read_back.iter().map(|it| key(&it.context)).collect();
        let theirs: Vec<_> = walk.iter().map(key).collect();
        if ours != theirs {
            let at = (ours.iter().zip(&theirs))
                .position(|(ours, theirs)| ours != theirs)
                .unwrap_or(ours.len().min(theirs.len()));
            let show = |it: Option<&(hir::ExprId, Ty, Ty, Ty)>| match it {
                Some((expr, own, ty, target)) => format!(
                    "`{}`: own {own}, at {ty}, to {target}",
                    hir.expr_text(*expr)
                ),
                None => "nothing".to_string(),
            };
            say(
                expr.hir,
                format!(
                    "context {at} is {}, the walk gives {}",
                    show(ours.get(at)),
                    show(theirs.get(at))
                ),
            );
            continue;
        }
        contexts += walk.len();
        for (read, context) in read_back.iter().zip(&walk) {
            outermost.entry(context.expr).or_default().push(read.outer);
            let Some(value) = typed.value(walked, read.outer) else {
                continue;
            };
            let evaluated = walked.eval_in(context);
            if value != evaluated {
                say(
                    context.expr,
                    format!("value {value}, eval_in gives {evaluated}"),
                );
            }
        }
    }
    let final_ty = |expr: hir::ExprId| -> Vec<Ty> {
        (outermost.get(&expr).into_iter().flatten())
            .map(|&it| typed[it].ty.clone())
            .collect()
    };

    // Each conversion stands at the type it is given to.
    for kind in &conversions {
        if let Some((value, ty)) = target(elaboration, typed, walked, kind) {
            let found = final_ty(value);
            if !found.contains(&ty) {
                let found: Vec<String> = found.iter().map(Ty::to_string).collect();
                say(value, format!("given to {ty}, typed at {found:?}"));
            }
        }
        if let ConversionKind::Compare { op, lhs, rhs } = kind {
            let lhs_expr = typed[*lhs].hir;
            let (lhs, rhs) = (final_ty(lhs_expr), final_ty(typed[*rhs].hir));
            if lhs.is_empty() || lhs != rhs {
                let op = op.punctuation_text().unwrap_or("?");
                say(lhs_expr, format!("`{op}` compares {lhs:?} with {rhs:?}"));
            }
        }
    }
    // And each given conversion is one listed, or what an operator
    // gives its operands: a cast, as a `let`'s formal with a type is of
    // its argument, a pattern, a concatenation of an unpacked array's
    // elements, a conditional choosing patterns, what fills `new[n]`.
    for (id, expr) in typed.exprs() {
        if !matches!(
            expr.kind,
            ExprKind::Convert {
                how: How::Given | How::Stream | How::Unpacked,
                ..
            }
        ) {
            continue;
        }
        let inside = parent[id.index()].map(|it| &typed[it].kind);
        // An argument where the conversions do not look, inside an
        // override or a connection, is given to its formal's type.
        if let Some(ExprKind::Call { args, .. }) = inside {
            let arg = args.iter().find(|arg| arg.value == id);
            if let Some(Argument {
                formal: Some(formal),
                ..
            }) = arg
            {
                let ty = elaboration.symbol_type(frame.body, *formal);
                if ty != expr.ty && ty.reason() != Some(Reason::Unset) {
                    say(
                        expr.hir,
                        format!("given to {}, its formal is {ty}", expr.ty),
                    );
                }
                continue;
            }
        }
        let around = parent[id.index()].map(|it| typed[it].hir);
        let filled = around.is_some_and(|it| hir.new_array(it).is_some());
        let inside = around.map(|it| &hir[it].kind);
        let operator = matches!(
            inside,
            Some(
                hir::ExprKind::Cast { .. }
                    | hir::ExprKind::Pattern { .. }
                    | hir::ExprKind::Concat(_)
                    | hir::ExprKind::Conditional { .. }
            )
        );
        let cast = matches!(inside, Some(hir::ExprKind::Call { callee, .. })
            if matches!(elaboration.names(file).expr(*callee), Some(Resolution::Declared(at))
                if matches!(elaboration.design().symbol(at).kind, SymbolKind::Let { .. })));
        if !operator && !filled && !cast && !given.contains_key(&expr.hir) {
            say(
                expr.hir,
                format!("given to {}, which no conversion lists", expr.ty),
            );
        }
    }
    if contexts == 0 && !typed.exprs.is_empty() {
        say(
            typed.exprs[0].hir,
            "no root agrees with the walk".to_string(),
        );
    }
    Checked {
        declared,
        places: places(typed, walked, built),
        found,
    }
}

/// The disagreements in the file at `path`, elaborated alone: every
/// definition at its defaults, and the packages.
fn alone(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut session = Session::new();
    let file = session.add(path, text);
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let definitions: Vec<SymbolRef> = (hir.symbols())
        .filter(|(_, it)| matches!(it.kind, SymbolKind::Definition { .. }))
        .map(|(symbol, _)| SymbolRef { file, symbol })
        .collect();
    let built = [
        Built::at_defaults(&elaboration, &definitions),
        Built::packages(&elaboration),
    ];
    let found = disagreements(&elaboration, &built);
    let origins = session.origins();
    (found.into_iter())
        .map(|(_, expr, what)| {
            let span = hir[expr].span;
            format!(
                "{}:{}: `{}` {what}",
                path.display(),
                origins.line_col(span.src_id, span.start),
                origins.slice(span)
            )
        })
        .collect()
}

fn check(files: &[PathBuf]) {
    let found: Vec<String> = (files.par_iter())
        .flat_map_iter(|path| alone(path))
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn typed_bodies_agree_with_the_queries() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    check(&corpus::listed(&data, &["sv"]));
}

/// What a `bind` adds is written in a file of its own, whose HIR ids are not
/// the target's: its names are the target's, and the ids of a file whose
/// expressions come first would read another's if any query took the wrong
/// file.
#[test]
fn a_bind_in_another_file_is_typed_in_its_own() {
    let design = "\
typedef logic [3:0] word_t;
module unrelated #(parameter int K = int'(word_t'(1)) + int'(word_t'(2))) ();
endmodule
module check #(parameter int W = 1, parameter type T = logic) (input logic [W-1:0] data, input logic valid);
endmodule
module inner;
  logic flag;
endmodule
module target #(parameter int W = 4);
  logic [W-1:0] data;
  logic valid;
  inner u_inner ();
endmodule
module top;
  target u ();
endmodule
";
    let binds = "\
module unrelated (input logic a, b, c, output logic [3:0] y);
  assign y = {a & b, b | c, c ^ a, a + b * c};
endmodule
bind target check #(.W(W)) u_check (.data, .valid(u_inner.flag & valid & data[1]));
";
    let (mut sessions, mut hirs) = (Vec::new(), Vec::new());
    for (name, text) in [("design.sv", design), ("binds.sv", binds)] {
        let mut session = Session::new();
        let file = session.add(name, text.to_string());
        let expanded = session.expand(file);
        hirs.push(Arc::new(lower(&parse_expanded(&session, &expanded.tokens))));
        sessions.push(session);
    }
    let elaboration = Elaboration::new(Arc::new(Design::new(hirs)));
    let top = elaboration.top("top").unwrap();
    let built = [
        Built::new(&elaboration, &[top]),
        Built::packages(&elaboration),
    ];
    assert_eq!(disagreements(&elaboration, &built), []);
    let dumps = TypedBody::each(&elaboration, &built[0], |typed, walked| {
        typed.dump(walked, &built[0])
    });
    let target = dumps.iter().find(|it| it.starts_with("top.u ")).unwrap();
    let added: Vec<&str> = target[target.find("  added").unwrap()..].lines().collect();
    assert_eq!(
        added,
        [
            "  added",
            "    instance u_check of check (frame 3)",
            "      override W",
            "        W: bit signed [31:0] = 32'sd4 at top.u.W",
            "      port input data: logic [3:0]",
            "        data: logic [3:0] at top.u.data",
            "      port input valid: logic",
            "        ((u_inner.flag & valid) & data[1]): logic",
            "          (u_inner.flag & valid): logic",
            "            u_inner.flag: logic at top.u.u_inner.flag",
            "            valid: logic at top.u.valid",
            "          data[1]: logic",
            "            data: logic [3:0] at top.u.data",
            "            1: bit signed [31:0] = 32'sd1",
        ]
    );
}

#[test]
fn corpus_typed_bodies_agree_with_the_queries() {
    let Some(files) = corpus::files() else {
        return;
    };
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "sv"))
        .collect();
    check(&files);
}

/// A benchmark variant: its files, how they are expanded, its top, and what
/// it sets of the top's parameters.
struct Variant {
    units: Vec<PathBuf>,
    build: Build,
    top: String,
    parameters: Vec<(String, TopSetting)>,
}

/// Each variant of `rtl-bench`, none if it was never fetched.
fn variants() -> Vec<Variant> {
    let (root, variants) = benchmarks::variants().unwrap_or_default();
    (variants.into_iter())
        .map(|variant| {
            let listed = variant.listed(&root);
            let build = (listed.include_dirs.into_iter()).fold(Build::new(), Build::include_dir);
            let build = (listed.defines.into_iter())
                .fold(build, |build, (name, body)| build.define(name, body));
            Variant {
                units: listed.files,
                build,
                top: variant.top,
                parameters: (variant.parameters.into_iter())
                    .map(|(name, value)| (name, TopSetting::Literal(value)))
                    .collect(),
            }
        })
        .collect()
}

impl Variant {
    /// Its files, each expanded and lowered, elaborated; and what the top
    /// builds with the packages.
    fn elaborate(&self) -> (Vec<Session<'static>>, Elaboration, [Built; 2]) {
        let mut sessions = Vec::new();
        let mut hirs = Vec::new();
        for path in &self.units {
            let mut session = Session::new().building(self.build.clone());
            let Some(file) = session.open(path) else {
                continue;
            };
            let expanded = session.expand(file);
            hirs.push(Arc::new(lower(&parse_expanded(&session, &expanded.tokens))));
            sessions.push(session);
        }
        let elaboration = Elaboration::new(Arc::new(Design::new(hirs)));
        let top = (elaboration.top_with(&self.top, &self.parameters))
            .unwrap_or_else(|why| panic!("no top {}: {why:?}", self.top));
        let built = [
            Built::new(&elaboration, &[top]),
            Built::packages(&elaboration),
        ];
        (sessions, elaboration, built)
    }
}

#[test]
fn corpus_typed_bodies_agree_with_the_queries_in_the_benchmarks() {
    let mut found = Vec::new();
    for variant in variants() {
        let (sessions, elaboration, built) = variant.elaborate();
        let design = elaboration.design();
        for (file, expr, what) in disagreements(&elaboration, &built) {
            let origins = sessions[file.index()].origins();
            let span = design[file][expr].span;
            let path = origins.path(span.src_id);
            found.push(format!(
                "{}:{}: `{}` {what}",
                path.map_or("?".into(), |it| it.display().to_string()),
                origins.line_col(span.src_id, span.start),
                origins.slice(span)
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// A typed body is the design's alone: the same whichever thread built
/// which body first.
#[test]
fn corpus_typed_bodies_are_the_same_on_one_thread_and_on_many() {
    let dumps = |variant: &Variant, threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let (_sessions, elaboration, built) = variant.elaborate();
            (built.iter())
                .flat_map(|built| {
                    TypedBody::each(&elaboration, built, |typed, walked| {
                        typed.dump(walked, built)
                    })
                })
                .collect::<Vec<String>>()
        })
    };
    let many = std::thread::available_parallelism()
        .map_or(8, |it| it.get())
        .max(4);
    for variant in variants() {
        let (one, all) = (dumps(&variant, 1), dumps(&variant, many));
        assert_eq!(one.len(), all.len(), "{}: frames differ", variant.top);
        for (one, all) in one.iter().zip(&all) {
            let differ = one
                .lines()
                .zip(all.lines())
                .position(|(one, all)| one != all);
            if let Some(line) = differ.or((one != all).then(|| one.lines().count())) {
                let around = |dump: &str| {
                    let lines: Vec<&str> =
                        dump.lines().skip(line.saturating_sub(3)).take(6).collect();
                    lines.join("\n")
                };
                let frame = one.lines().next().unwrap_or_default();
                panic!(
                    "{frame}, line {line}, on one thread:\n{}\non {many}:\n{}",
                    around(one),
                    around(all)
                );
            }
        }
    }
}

/// Adds each expression inside `expr` to `found`.
fn inside(hir: &Hir, expr: hir::ExprId, found: &mut Vec<hir::ExprId>) {
    hir.expr_children(expr, |child| {
        if let hir::Node::Expr(child) = child {
            found.push(child);
            inside(hir, child, found);
        }
    });
}

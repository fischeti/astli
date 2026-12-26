//! Every case under `tests/data/`, expanded and parsed, and compared with
//! the snapshot beside it: `lower/*.sv` lowered, its HIR written out in a
//! `.hir`; `resolve/*.sv` resolved, each name it uses and what it refers to
//! in a `.names`; `access/*.sv` walked, each read and write of a symbol and
//! what drives it in an `.access`; `check/*.sv` checked, each error in a
//! `.check`; `consts/*.sv` elaborated, each parameter's and enum member's
//! type and value in a `.consts`; `types/*.sv` elaborated, each port's,
//! net's, variable's and typedef's type, and those of each continuous
//! assignment's sides, a class's properties and its methods' assignments
//! included, in a `.types`; `tree/*.sv` elaborated from the
//! definition called `top`, its instance tree in a `.tree`; `check_top/*.sv`
//! checked as built from `top`, each error in a `.check`; `top/*.sv`, a top
//! built as each of its `//>` lines asks, what it gives in a `.top`;
//! `sites/*.sv`, with the `.svh` beside it that it may include, what stands
//! at each offset a `// ^` line marks in either, in a `.sites`;
//! `extents/*.sv`, with its `.svh` likewise, the text each process and
//! instance spans, in an `.extents`;
//! `context/*.sv` elaborated, the type and value each expression of a
//! parameter's value, a continuous assignment, a process's expression
//! statement and an `if`'s condition has where it stands, in a `.context`; `unknown/*.sv`, each
//! region it leaves opaque, and each value and type unknown at a
//! definition's defaults, a `foreach`'s variables' among them, with its
//! reason, in an `.unknown`; `typed/*.sv` built from the definition called
//! `top`, the typed body of each frame in a `.typed`, then each package's.
//!
//! A case must parse whole, so that sema is tested on the tree it is for,
//! except one named `unparsed*.sv`, for what the parser keeps as written;
//! and must expand without a problem, except one named `missing*.sv`, for an
//! `` `include `` not found.
//!
//! A case is a file, and the reason it exists is a comment inside it. Adding
//! one means writing the `.sv` and running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run -p astli-sema snapshots
//! ```
//!
//! which writes every snapshot that is missing or differs. The diff is the
//! review.

use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use astli_parse::{Parsed, parse_expanded};
use astli_preproc::{Build, Session};
use astli_sema::typed::{self, TypedBody};
use astli_sema::{
    BodyId, Built, Design, Driver, Elaboration, ExprId, ExprKind, Hir, Member, Node, Parameter,
    Reason, Resolution, Root, ScopeId, SiteKind, Sites, StmtId, StmtKind, SymbolId, SymbolKind,
    SymbolRef, TopError, TopSetting, TopValue, accesses, check, check_built, lower,
};
use astli_syntax::SyntaxKind::VERBATIM;
use astli_testing::snapshots;
use astli_text::{Origins, Span};

#[test]
fn snapshots_lower() {
    snapshots("lower", "hir", |_, parsed| lower(parsed).to_string());
}

#[test]
fn snapshots_resolve() {
    snapshots("resolve", "names", resolved);
}

#[test]
fn snapshots_access() {
    snapshots("access", "access", accessed);
}

#[test]
fn snapshots_check() {
    snapshots("check", "check", checked);
}

#[test]
fn snapshots_consts() {
    snapshots("consts", "consts", evaluated);
}

#[test]
fn snapshots_types() {
    snapshots("types", "types", typed);
}

#[test]
fn snapshots_context() {
    snapshots("context", "context", contexted);
}

#[test]
fn snapshots_unknown() {
    snapshots("unknown", "unknown", unknowns);
}

#[test]
fn snapshots_check_top() {
    snapshots("check_top", "check", |session, parsed| {
        let elaboration = elaborated(parsed);
        let design = elaboration.design();
        let (file, _) = design.files().next().unwrap();
        let top = elaboration.top("top").expect("a case has a `top`");
        let built = Built::new(&elaboration, &[top]);
        let mut found = check(&elaboration, file, Some(&built));
        found.extend(
            check_built(&elaboration, &built)
                .into_iter()
                .map(|(_, it)| it),
        );
        found.sort_by_key(|diagnostic| diagnostic.at.start);
        // What astli does not support in a package both find, told once.
        let mut seen = Vec::new();
        found.retain(|it| !seen.contains(it) && (seen.push(it.clone()), true).1);
        render(session, &found)
    });
}

#[test]
fn snapshots_tree() {
    snapshots("tree", "tree", |_, parsed| {
        let elaboration = elaborated(parsed);
        let top = elaboration.top("top").expect("a case has a `top`");
        elaboration.dump(top)
    });
}

#[test]
fn snapshots_typed() {
    snapshots("typed", "typed", |_, parsed| {
        let elaboration = elaborated(parsed);
        let top = elaboration.top("top").expect("a case has a `top`");
        let built = [
            Built::new(&elaboration, &[top]),
            Built::packages(&elaboration),
        ];
        (built.iter())
            .flat_map(|built| {
                TypedBody::each(&elaboration, built, |typed, walked| {
                    typed.dump(walked, built)
                })
            })
            .collect()
    });
}

#[test]
fn snapshots_top() {
    snapshots("top", "top", |_, parsed| {
        let elaboration = elaborated(parsed);
        let text = parsed.root.text().to_string();
        let mut out = String::new();
        for line in text.lines() {
            let Some(asked) = line.trim().strip_prefix("//> ") else {
                continue;
            };
            let answer = match asked.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["values", top, name, set @ ..] => top_set(&elaboration, top, set)
                    .and_then(|(body, _)| elaboration.top_values(body, name))
                    .map(|values| (values.iter().map(spelled)).collect::<Vec<_>>().join(", ")),
                ["set", top, set @ ..] => top_set(&elaboration, top, set).map(|(body, values)| {
                    (values.iter())
                        .map(|(name, value)| {
                            let held = top_parameter(&elaboration, body, name);
                            format!("{name} = {} is {held}", spelled(value))
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                }),
                ["literal", top, set @ ..] => {
                    let set: Vec<_> = (set.iter())
                        .map(|it| it.split_once('=').unwrap())
                        .map(|(name, text)| (name, TopSetting::Literal(text.into())))
                        .collect();
                    elaboration.top_with(top, &set).map(|body| {
                        let names = set.iter().map(|(name, _)| name);
                        (names.map(|name| {
                            format!("{name} = {}", top_parameter(&elaboration, body, name))
                        }))
                        .collect::<Vec<_>>()
                        .join(", ")
                    })
                }
                _ => panic!("not a request: {asked}"),
            };
            match answer {
                Ok(answer) => writeln!(out, "{asked}\n  {answer}").unwrap(),
                Err(err) => writeln!(out, "{asked}\n  {err:?}").unwrap(),
            }
        }
        out
    });
}

#[test]
fn snapshots_sites() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sites");
    including(&root, "sites", sited);
}

#[test]
fn snapshots_extents() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/extents");
    including(&root, "extents", extents);
}

/// Checks each `.sv` in `root`, which may include the `.svh`s beside it, as
/// `snapshots` does.
fn including(root: &Path, extension: &str, write: fn(&Origins, &Parsed) -> String) {
    snapshots::check_with(root, extension, &["svh"], |name, text| {
        let mut session = Session::new().building(Build::new().include_dir(root));
        let file = session.add(name, text);
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        assert!(
            expanded.diagnostics.is_empty() && parsed.diagnostics.is_empty(),
            "{name}: {:?}",
            (expanded.diagnostics.iter().chain(&parsed.diagnostics)).collect::<Vec<_>>()
        );
        write(session.origins(), &parsed)
    });
}

/// The extent of each process and instance the typed bodies below `top`
/// list: where it starts, and its text as spelled there.
fn extents(origins: &Origins, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let (_, hir) = elaboration.design().files().next().unwrap();
    let top = elaboration.top("top").expect("a case has a `top`");
    let built = Built::new(&elaboration, &[top]);
    TypedBody::each(&elaboration, &built, |typed, _| {
        let mut out = String::new();
        for member in typed.members() {
            let extent = match member {
                typed::Member::Process(process) => process.extent,
                typed::Member::Instance(typed::Instance { symbol, .. })
                | typed::Member::Leaf { symbol, .. } => match &hir[*symbol].kind {
                    SymbolKind::Instance(instance) => instance.extent,
                    kind => unreachable!("{kind:?} is no instance"),
                },
                _ => continue,
            };
            let spelled = origins.spelled(extent);
            let path = origins.path(spelled.src_id).unwrap().file_name().unwrap();
            let at = origins.line_col(spelled.src_id, spelled.start);
            let text = origins.slice(extent);
            writeln!(out, "{}:{at}\n{text}\n", path.display()).unwrap();
        }
        out
    })
    .concat()
}

/// What stands at each offset the case's `// ^` lines mark, in it and in
/// the header it includes: each `^` marks the column below which it stands
/// in the line above, the nearest that is no such line. A definition an
/// instance names says the path to each body it has as built from `top`.
fn sited(origins: &Origins, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let sites = Sites::new(design, file, origins);
    let top = elaboration.top("top").expect("a case has a `top`");
    let built = Built::new(&elaboration, &[top]);
    let place = |span: Span| {
        let span = origins.spelled(span);
        let path = origins.path(span.src_id).unwrap().file_name().unwrap();
        let at = origins.line_col(span.src_id, span.start);
        format!("{}:{at}", path.display())
    };
    let symbol = |at: Option<SymbolRef>| match at {
        Some(at) => {
            let symbol = design.symbol(at);
            let (kind, name) = (kind(&symbol.kind), &symbol.name.text);
            format!("{kind} {name} at {}", place(symbol.name.span))
        }
        None => "none".to_string(),
    };
    let resolution = |found: Resolution| match found {
        Resolution::Declared(at) if design.is_implicit(at) => {
            format!("implicit net at {}", place(design.symbol(at).name.span))
        }
        Resolution::Declared(at) => symbol(Some(at)),
        Resolution::Unknown(_) => "unknown".to_string(),
        Resolution::Undeclared(_) => "undeclared".to_string(),
    };
    let said = |kind: SiteKind| match kind {
        SiteKind::Use(_, found) => format!("use: {}", resolution(found)),
        SiteKind::Declaration(at) => format!("declaration: {}", symbol(Some(at))),
        SiteKind::Definition {
            instance,
            definition,
        } => {
            let bodies: Vec<&str> = (definition.into_iter())
                .flat_map(|it| built.bodies(design, it))
                .map(|frame| &*frame.path)
                .collect();
            let (instance, definition) = (&hir[instance].name.text, symbol(definition));
            format!("definition of {instance}: {definition}, built as {bodies:?}")
        }
        SiteKind::Formal { instance, formal } => {
            format!("formal of {}: {}", hir[instance].name.text, symbol(formal))
        }
        SiteKind::Positional { instance, formal } => {
            format!(
                "positional of {}: {}",
                hir[instance].name.text,
                symbol(formal)
            )
        }
        SiteKind::Package(at) => format!("package: {}", symbol(at)),
        SiteKind::Imported(found) => format!("imported: {}", resolution(found)),
        SiteKind::Target(_, at) => format!("bind target: {}", symbol(at)),
        SiteKind::Member { expr, scope } => {
            let body = elaboration.body_at(file, scope);
            match elaboration.member(body, expr) {
                Some(it) => format!("member: {} at {}: {}", it.name, place(it.span), it.ty),
                None => "member: none".to_string(),
            }
        }
        SiteKind::Field => "field".to_string(),
    };

    let mut out = String::new();
    let files = (origins.files())
        .filter(|&it| (origins.path(it)).is_some_and(|path| path.extension().is_some()));
    for src in files {
        let mut above = None;
        let mut start = 0;
        for line in origins.text(src).split_inclusive('\n') {
            let marks = line.trim_start().strip_prefix("//").is_some_and(|rest| {
                rest.contains('^') && rest.trim_end().chars().all(|c| c == ' ' || c == '^')
            });
            let line_start = start;
            start += line.len();
            if !marks {
                above = Some(line_start);
                continue;
            }
            let code = above.expect("a mark has a line above it");
            for (column, _) in line.char_indices().filter(|(_, c)| *c == '^') {
                let offset = (code + column) as u32;
                writeln!(out, "{}", place(Span::point(src, offset))).unwrap();
                let found: Vec<_> = sites.at(src, offset).collect();
                if found.is_empty() {
                    writeln!(out, "  nothing").unwrap();
                }
                for site in found {
                    let text = origins.slice(site.span);
                    writeln!(out, "  {text}: {}", said(site.kind)).unwrap();
                }
            }
        }
    }
    out
}

/// A symbol's kind, as a snapshot says it.
fn kind(kind: &SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Definition { .. } => "definition",
        SymbolKind::Class(_) => "class",
        SymbolKind::Constraint(_) => "constraint",
        SymbolKind::Port(_) => "port",
        SymbolKind::Parameter(_) => "parameter",
        SymbolKind::Net(_) => "net",
        SymbolKind::Variable(_) => "variable",
        SymbolKind::Genvar(_) => "genvar",
        SymbolKind::Typedef(_) | SymbolKind::Forward => "typedef",
        SymbolKind::EnumMember { .. } => "enum member",
        SymbolKind::Subroutine { .. } => "subroutine",
        SymbolKind::Property { .. } => "property",
        SymbolKind::Let { .. } => "let",
        SymbolKind::Modport(_) => "modport",
        SymbolKind::Clocking(_) => "clocking",
        SymbolKind::Covergroup(_) => "covergroup",
        SymbolKind::Coverpoint(_) => "cover point",
        SymbolKind::Iterator(_) => "iterator",
        SymbolKind::Instance(_) => "instance",
        SymbolKind::Block(_) => "block",
        SymbolKind::Label(_) => "label",
        SymbolKind::Other(_) => "other",
    }
}

/// Parameters of a top by name, each with a value read for it.
type Values<'a> = Vec<(&'a str, TopValue)>;

/// The body of `top` with each of `set`, `Name=text`, read as a value in
/// the body the ones before it give, and the values read.
fn top_set<'a>(
    elaboration: &Elaboration,
    top: &str,
    set: &[&'a str],
) -> Result<(BodyId, Values<'a>), TopError> {
    let mut values: Values = Vec::new();
    let settings = |values: &[(&'a str, TopValue)]| -> Vec<(&'a str, TopSetting)> {
        (values.iter())
            .map(|(name, value)| (*name, TopSetting::Value(value.clone())))
            .collect()
    };
    for it in set {
        let (name, text) = it.split_once('=').unwrap();
        let body = elaboration.top_with(top, &settings(&values))?;
        values.push((name, elaboration.top_value(body, name, text)?));
    }
    Ok((elaboration.top_with(top, &settings(&values))?, values))
}

/// A value by both its spellings, short and as an integer.
fn spelled(value: &TopValue) -> String {
    format!("{} ({})", value.short(), value.integer())
}

/// The value the parameter `name` of a top's `body` has.
fn top_parameter(elaboration: &Elaboration, body: BodyId, name: &str) -> String {
    let (file, scope) = elaboration.scope(body);
    let hir = &elaboration.design()[file];
    let symbol = (hir[scope].members.iter())
        .find_map(|member| match member {
            Member::Declare(it) if &*hir[*it].name.text == name => Some(*it),
            _ => None,
        })
        .expect("a parameter the top declares");
    format!("{}", elaboration.value(body, symbol))
}

/// The case as a design of one file.
fn elaborated(parsed: &Parsed) -> Elaboration {
    Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(parsed))])))
}

/// Checks each `.sv` in `tests/data/<dir>` against its `.<extension>`, as
/// `write` writes it from the case's session and tree.
fn snapshots(dir: &str, extension: &str, write: fn(&Session, &Parsed) -> String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(dir);
    snapshots::check(&root, extension, |name, text| {
        let (session, parsed) = parsed(name, text);
        write(&session, &parsed)
    });
}

/// The expanded tree of `text`, which must parse whole unless its name says
/// it may not.
fn parsed(name: &str, text: String) -> (Session<'static>, Parsed) {
    let mut session = Session::new();
    let file = session.add(name, text);
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    let verbatim = parsed
        .root
        .descendants()
        .any(|node| node.kind() == VERBATIM);
    let missing = name.starts_with("missing");
    let expanded_ok =
        (expanded.diagnostics.iter()).all(|it| missing && it.code.as_str() == "include-not-found");
    let unparsed = name.starts_with("unparsed");
    let parsed_ok =
        (parsed.diagnostics.iter()).all(|it| unparsed && it.code.as_str() == "not-parsed");
    assert!(
        expanded_ok && parsed_ok,
        "{name}: {:?}",
        (expanded.diagnostics.iter().chain(&parsed.diagnostics)).collect::<Vec<_>>()
    );
    assert!(!verbatim || unparsed, "{name}: not parsed whole");
    (session, parsed)
}

/// Each name the case uses, in the order written, and what it refers to.
fn resolved(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let names = design.names(file);
    let origins = session.origins();
    let at = |span: Span| origins.line_col(span.src_id, span.start);

    let mut found = Vec::new();
    for (id, expr) in hir.exprs() {
        let loose = match expr.kind {
            ExprKind::Loose(_) => "loose ",
            _ => "",
        };
        if let Some(resolution) = names.expr(id) {
            found.push((expr.span, loose, resolution));
        }
    }
    found.sort_by_key(|(span, _, _)| (span.start, span.end));
    found.dedup();

    let mut out = String::new();
    for (span, loose, resolution) in found {
        let what = match resolution {
            Resolution::Declared(symbol) if design.is_implicit(symbol) => {
                format!("implicit net at {}", at(design.symbol(symbol).name.span))
            }
            Resolution::Declared(symbol) => {
                let symbol = design.symbol(symbol);
                let kind = kind(&symbol.kind);
                format!("{kind} {} at {}", symbol.name.text, at(symbol.name.span))
            }
            Resolution::Unknown(_) => "unknown".to_string(),
            Resolution::Undeclared(_) => "undeclared".to_string(),
        };
        writeln!(
            out,
            "{}: {loose}{} -> {what}",
            at(span),
            origins.slice(span)
        )
        .unwrap();
    }
    out
}

/// Each access the case makes, in the order written: the name, read or
/// written, whether of all of it, and what drives it.
fn accessed(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let names = design.names(file);
    let origins = session.origins();
    let at = |span: Span| origins.line_col(span.src_id, span.start);

    let mut found = accesses(design, file, names);
    found.sort_by_key(|access| (access.at.start, access.at.end));
    let mut out = String::new();
    for access in found {
        let how = match (access.read, access.write.is_some()) {
            (true, true) => "rw",
            (true, false) => "r",
            _ => "w",
        };
        let part = if access.whole { "" } else { " part" };
        let part = if access.certain {
            part.to_string()
        } else {
            format!("{part} guessed")
        };
        let driver = match access.driver {
            Driver::Process(body) => format!("process at {}", at(hir[body].span)),
            Driver::Assign(assign) => format!("assign at {}", at(hir[assign].span)),
            Driver::Instance(it) => match &*hir[it].name.text {
                "" => format!("unnamed instance at {}", at(hir[it].name.span)),
                name => format!("instance {name}"),
            },
            Driver::Init(it) => format!("init of {}", hir[it].name.text),
            Driver::Subroutine(it) => format!("in {}", hir[it].name.text),
            Driver::Other => "other".to_string(),
        };
        let name = &design.symbol(access.symbol).name.text;
        writeln!(out, "{}: {name} {how}{part} by {driver}", at(access.at)).unwrap();
    }
    out
}

/// Each error `check` finds in the case, with its code.
fn checked(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, _) = design.files().next().unwrap();
    render(session, &check(&elaboration, file, None))
}

/// Each diagnostic a line, with its severity and code.
fn render(session: &Session, found: &[astli_text::Diagnostic]) -> String {
    let origins = session.origins();
    let mut out = String::new();
    for diagnostic in found {
        let at = origins.line_col(diagnostic.at.src_id, diagnostic.at.start);
        let (severity, code) = (diagnostic.severity, diagnostic.code);
        writeln!(out, "{at}: {severity}[{code}] {}", diagnostic.message).unwrap();
    }
    out
}

/// Each definition the case declares, and in the order written, each
/// parameter and enum member inside it, with its type and value at the
/// definition's defaults.
fn evaluated(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let origins = session.origins();

    let mut homes = vec![hir.root(); hir.symbols().count()];
    for (id, scope) in hir.scopes() {
        for member in &scope.members {
            if let Member::Declare(symbol) = member {
                homes[symbol.index()] = id;
            }
        }
    }
    let within = |mut scope: ScopeId, outer: ScopeId| loop {
        if scope == outer {
            return true;
        }
        match hir[scope].parent {
            Some(parent) => scope = parent,
            None => return false,
        }
    };

    let mut out = String::new();
    for member in &hir[hir.root()].members {
        let Member::Declare(definition) = member else {
            continue;
        };
        let SymbolKind::Definition { scope, .. } = hir[*definition].kind else {
            continue;
        };
        let at = SymbolRef {
            file,
            symbol: *definition,
        };
        let body = elaboration.body(at).expect("a definition has a body");
        writeln!(out, "{}", hir[*definition].name.text).unwrap();
        for (id, symbol) in hir.symbols() {
            if !within(homes[id.index()], scope)
                || !matches!(
                    symbol.kind,
                    SymbolKind::Parameter(_) | SymbolKind::EnumMember { .. }
                )
            {
                continue;
            }
            let at = origins.line_col(symbol.name.span.src_id, symbol.name.span.start);
            writeln!(
                out,
                "  {at}: {}: {} = {}",
                symbol.name.text,
                elaboration.type_of(body, id),
                elaboration.value(body, id)
            )
            .unwrap();
        }
    }
    out
}

/// Each region the case leaves opaque, where it stands and what it stands
/// for; then each definition it declares, and in the order written, each
/// parameter, enum member, port, net, variable and typedef inside it whose
/// value or type is unknown at the definition's defaults, each variable a
/// process's `foreach` declares whose type is, and each right side of a
/// continuous assignment, with the reason.
fn unknowns(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let origins = session.origins();
    let at = |span: Span| origins.line_col(span.src_id, span.start);
    let reason = |reason: Reason| match reason {
        Reason::Opaque(file, opaque) => {
            let region = &design[file][opaque];
            format!("opaque {} at {}", region.construct, at(region.span))
        }
        Reason::Unmodelled(construct) => format!("not modelled: {construct}"),
        Reason::Twice(package) => {
            let name = &design.symbol(package).name;
            format!("declared twice: {} at {}", name.text, at(name.span))
        }
        reason => format!("{reason:?}").to_lowercase(),
    };

    let mut out = String::new();
    for (_, region) in hir.opaques() {
        let names: Vec<&str> = (region.names.iter())
            .map(|&name| match &hir[name].kind {
                ExprKind::Loose(text) => &**text,
                _ => unreachable!("an opaque region's names are loose"),
            })
            .collect();
        let names = names.join(" ");
        writeln!(
            out,
            "{}: opaque {} ({names})",
            at(region.span),
            region.construct
        )
        .unwrap();
    }
    for member in &hir[hir.root()].members {
        let Member::Declare(definition) = member else {
            continue;
        };
        let SymbolKind::Definition { scope, .. } = hir[*definition].kind else {
            continue;
        };
        let body = (elaboration.body(SymbolRef {
            file,
            symbol: *definition,
        }))
        .expect("a definition has a body");
        let mut lines = Vec::new();
        for member in &hir[scope].members {
            match member {
                Member::Declare(symbol) => {
                    let declared = &hir[*symbol];
                    let span = declared.name.span;
                    let name = &declared.name.text;
                    if let SymbolKind::Parameter(_) | SymbolKind::EnumMember { .. } = declared.kind
                        && let Some(why) = elaboration.value(body, *symbol).reason()
                    {
                        lines.push((
                            span.start,
                            format!("  {}: {name} = {}", at(span), reason(why)),
                        ));
                    }
                    if let SymbolKind::Parameter(_)
                    | SymbolKind::Port(_)
                    | SymbolKind::Net(_)
                    | SymbolKind::Variable(_)
                    | SymbolKind::Typedef(_) = declared.kind
                        && let Some(why) = elaboration.type_of(body, *symbol).reason()
                    {
                        lines.push((
                            span.start,
                            format!("  {}: {name}: {}", at(span), reason(why)),
                        ));
                    }
                }
                Member::Process(process) => {
                    for symbol in loop_variables(hir, process.body) {
                        let declared = &hir[symbol];
                        let span = declared.name.span;
                        if let Some(why) = elaboration.type_of(body, symbol).reason() {
                            lines.push((
                                span.start,
                                format!("  {}: {}: {}", at(span), declared.name.text, reason(why)),
                            ));
                        }
                    }
                }
                Member::Assign(assignments) => {
                    for &assignment in assignments {
                        let ExprKind::Assign { rhs, .. } = hir[assignment].kind else {
                            continue;
                        };
                        let span = hir[rhs].span;
                        if let Some(why) = elaboration.eval(body, rhs).reason() {
                            let text = origins.slice(span);
                            lines.push((
                                span.start,
                                format!("  {}: {text} = {}", at(span), reason(why)),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        if lines.is_empty() {
            continue;
        }
        lines.sort_by_key(|(start, _)| *start);
        writeln!(out, "{}", hir[*definition].name.text).unwrap();
        for (_, line) in lines {
            writeln!(out, "{line}").unwrap();
        }
    }
    out
}

/// The variables each `foreach` in `stmt` declares.
fn loop_variables(hir: &Hir, stmt: StmtId) -> Vec<SymbolId> {
    let mut variables = Vec::new();
    let mut stack = vec![stmt];
    while let Some(stmt) = stack.pop() {
        if let StmtKind::Foreach { scope, .. } = hir[stmt].kind {
            variables.extend(hir[scope].members.iter().filter_map(|member| match member {
                Member::Declare(symbol) => Some(*symbol),
                _ => None,
            }));
        }
        hir.stmt_children(stmt, |child| {
            if let Node::Stmt(child) = child {
                stack.push(child);
            }
        });
    }
    variables
}

/// Each definition the case declares, and in the order written, the type of
/// each port, net, variable and typedef inside it, and of both sides of
/// each continuous assignment.
fn typed(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();

    let mut out = String::new();
    for member in &hir[hir.root()].members {
        let Member::Declare(definition) = member else {
            continue;
        };
        let SymbolKind::Definition { scope, .. } = hir[*definition].kind else {
            continue;
        };
        let body = (elaboration.body(SymbolRef {
            file,
            symbol: *definition,
        }))
        .expect("a definition has a body");
        writeln!(out, "{}", hir[*definition].name.text).unwrap();
        let mut lines = Vec::new();
        types_in(&elaboration, session, body, hir, scope, &mut lines);
        lines.sort_by_key(|(start, _)| *start);
        for (_, line) in lines {
            writeln!(out, "{line}").unwrap();
        }
    }
    out
}

/// The types `scope` gives its declarations and the sides of its
/// assignments, and those of each class it declares: its properties', and
/// the sides of the assignments its methods make.
fn types_in(
    elaboration: &Elaboration,
    session: &Session,
    body: BodyId,
    hir: &Hir,
    scope: ScopeId,
    lines: &mut Vec<(u32, String)>,
) {
    let origins = session.origins();
    let at = |span: Span| origins.line_col(span.src_id, span.start);
    let sides = |lines: &mut Vec<(u32, String)>, assignment: ExprId| {
        let ExprKind::Assign { lhs, rhs, .. } = hir[assignment].kind else {
            return;
        };
        for side in [lhs, rhs] {
            let span = hir[side].span;
            let ty = elaboration.expr_type(body, side);
            let text = origins.slice(span);
            lines.push((span.start, format!("  {}: {text}: {ty}", at(span))));
        }
    };
    for member in &hir[scope].members {
        match member {
            Member::Declare(symbol) => {
                let symbol_at = &hir[*symbol];
                match &symbol_at.kind {
                    SymbolKind::Port(_)
                    | SymbolKind::Net(_)
                    | SymbolKind::Variable(_)
                    | SymbolKind::Typedef(_) => {
                        let ty = elaboration.type_of(body, *symbol);
                        let span = symbol_at.name.span;
                        lines.push((
                            span.start,
                            format!("  {}: {}: {ty}", at(span), symbol_at.name.text),
                        ));
                    }
                    SymbolKind::Class(class) => {
                        types_in(elaboration, session, body, hir, class.scope, lines)
                    }
                    SymbolKind::Subroutine { body: stmts, .. } => {
                        let mut stack = stmts.clone();
                        while let Some(stmt) = stack.pop() {
                            match &hir[stmt].kind {
                                StmtKind::Expr(expr) => sides(lines, *expr),
                                StmtKind::Block { stmts, .. } => stack.extend(stmts),
                                StmtKind::If {
                                    then_branch,
                                    else_branch,
                                    ..
                                } => stack.extend(then_branch.iter().chain(else_branch)),
                                StmtKind::Case { items, .. } => {
                                    stack.extend(items.iter().filter_map(|item| item.body));
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            Member::Assign(assignments) => {
                for &assignment in assignments {
                    sides(lines, assignment);
                }
            }
            _ => {}
        }
    }
}

/// Each definition the case declares, and in the order written, each
/// expression of a parameter's value, a continuous assignment, and an
/// expression statement or an `if`'s condition of a process, with its own type, the type it is
/// evaluated at and what it is given to, where they differ, and its value
/// there. A parameter's value where it stands is the parameter's.
fn contexted(session: &Session, parsed: &Parsed) -> String {
    let elaboration = elaborated(parsed);
    let design = elaboration.design();
    let (file, hir) = design.files().next().unwrap();
    let origins = session.origins();
    let at = |span: Span| origins.line_col(span.src_id, span.start);

    let mut out = String::new();
    for member in &hir[hir.root()].members {
        let Member::Declare(definition) = member else {
            continue;
        };
        let SymbolKind::Definition { scope, .. } = hir[*definition].kind else {
            continue;
        };
        let body = (elaboration.body(SymbolRef {
            file,
            symbol: *definition,
        }))
        .expect("a definition has a body");
        let walked = elaboration.walk(body);
        writeln!(out, "{}", hir[*definition].name.text).unwrap();
        let mut write = |root: ExprId, stands: Root| {
            walked.context(root, stands, |context| {
                let span = hir[context.expr].span;
                let mut types = context.own.to_string();
                if context.ty != context.own {
                    write!(types, " -> {}", context.ty).unwrap();
                }
                if let Some(target) = &context.target {
                    write!(types, " -> {target}").unwrap();
                }
                let value = walked.eval_in(&context);
                let text = origins.slice(span);
                writeln!(out, "  {}: {text}: {types} = {value}", at(span)).unwrap();
            });
        };
        let mut stmts = Vec::new();
        for member in &hir[scope].members {
            match member {
                Member::Declare(symbol) => {
                    if let SymbolKind::Parameter(Parameter {
                        is_type: false,
                        value: Some(value),
                        ..
                    }) = hir[*symbol].kind
                    {
                        let ty = elaboration.type_of(body, *symbol);
                        let mut root = None;
                        walked.context(value, Root::Given(&ty), |context| {
                            root.get_or_insert(context);
                        });
                        let given = walked.eval_in(&root.expect("a root is given"));
                        assert_eq!(
                            given,
                            elaboration.value(body, *symbol),
                            "{}",
                            hir[*symbol].name.text
                        );
                        write(value, Root::Given(&ty));
                    }
                }
                Member::Assign(assignments) => {
                    for &assignment in assignments {
                        write(assignment, Root::Own);
                    }
                }
                Member::Process(process) => stmts.push(process.body),
                _ => {}
            }
        }
        while let Some(stmt) = stmts.pop() {
            match &hir[stmt].kind {
                StmtKind::Expr(expr) => write(*expr, Root::Own),
                StmtKind::Block { stmts: inner, .. } => stmts.extend(inner.iter().rev()),
                StmtKind::If {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                } => {
                    write(*condition, Root::Own);
                    stmts.extend(else_branch.iter().chain(then_branch));
                }
                StmtKind::Foreach { body, .. } => stmts.extend(body),
                _ => {}
            }
        }
    }
    out
}

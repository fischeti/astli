//! The corpus, lowered and resolved: every file's expanded tree lowers
//! without a panic, and its names resolve, each repository one design.
//!
//! A repository is not one design that compiles: it holds stale testbenches,
//! files only a define it lacks makes whole, and uses of repositories it
//! does not hold. So some names are undeclared, and they are a ratchet, as
//! are the names resolution cannot decide. Either count falling is progress
//! to record here; rising is a regression, or needs a reason.
//!
//! It also says how much of the corpus sema does not see, the share of names
//! that land in an opaque region; and how many of its parameters and enum
//! members evaluate, every definition at its defaults.
//!
//! From each top the index finds, each repository elaborates to a tree, and
//! every definition the tree reaches is in a file the index keeps for that
//! top: the files a top needs by name are a superset of those it builds.

use astli_testing::corpus;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_index::{Index, Summary};
use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{
    Arg, BodyId, ChildKind, Design, Elaboration, ExprId, ExprKind, FileId, Hir, Member, Resolution,
    ScopeId, StmtKind, SymbolId, SymbolKind, SymbolRef, Value, lower,
};

use crate::constructs::regions_are_listed;

/// Repositories every other one builds with, as a simulator supplies them:
/// each its directory, the one of its headers that holds, and its package.
/// They are counted once, in their own repository.
const LIBRARIES: &[(&str, &str, &str)] = &[("uvm", "src", "src/uvm_pkg.sv")];

/// Names declared nowhere the resolver looked, at the pinned corpus.
const UNDECLARED: usize = 450;
/// Names that may be declared where sema cannot see.
const UNKNOWN: usize = 26_588;

#[test]
fn corpus_lowers_and_resolves() {
    let Some(files) = corpus::files() else {
        return;
    };

    // A header is found in any directory of its repository that holds one.
    let mut headers: HashMap<String, BTreeSet<PathBuf>> = HashMap::new();
    let mut repos: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    // A `.sv` another file includes is part of that file's unit, not a unit
    // of its own, whatever its name says.
    let mut included: HashMap<String, BTreeSet<String>> = HashMap::new();
    for path in &files {
        let repo = corpus::repo(path);
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let names = (text.lines())
            .filter_map(|line| line.trim_start().strip_prefix("`include"))
            .filter_map(|rest| rest.split('"').nth(1))
            .filter_map(|name| name.rsplit('/').next());
        included
            .entry(repo.clone())
            .or_default()
            .extend(names.map(str::to_string));
        match path.extension().and_then(|e| e.to_str()) {
            Some("svh") => {
                let dir = path.parent().expect("a file is in a directory");
                headers.entry(repo).or_default().insert(dir.to_path_buf());
            }
            _ => repos.entry(repo).or_default().push(path.clone()),
        }
    }

    let (mut lowered, mut symbols, mut names, mut opaque) = (0, 0, 0, 0);
    let (mut evaluated, mut declared) = (0, 0);
    let mut tree = Built::default();
    let mut resolutions: BTreeMap<&str, usize> = BTreeMap::new();
    let mut undeclared: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let corpus = files[0].ancestors().find(|it| it.ends_with("corpus"));
    let corpus = corpus
        .expect("a corpus file is under corpus/")
        .to_path_buf();
    let libraries: Vec<_> = (LIBRARIES.iter())
        .filter(|(name, ..)| repos.contains_key(*name))
        .collect();
    for (repo, paths) in &repos {
        let others = libraries.iter().filter(|(name, ..)| name != repo);
        let dirs = (headers.get(repo).into_iter().flatten().cloned()).chain(
            others
                .clone()
                .map(|(name, dir, _)| corpus.join(name).join(dir)),
        );
        let dirs: Vec<PathBuf> = dirs.collect();
        let mut sessions = Vec::new();
        let mut hirs = Vec::new();
        let mut summaries = Vec::new();
        let own = paths.iter().filter(|path| {
            let name = path.file_name().map(|it| it.to_string_lossy().to_string());
            !name.is_some_and(|name| included[repo].contains(&name))
        });
        let packages = others.map(|(name, _, package)| corpus.join(name).join(package));
        let paths: Vec<PathBuf> = own.cloned().chain(packages).collect();
        // The files of the libraries this repository builds with.
        let mut theirs = BTreeSet::new();
        for path in &paths {
            // Its own directory first, as the projects' scripts name it.
            let own = path.parent().into_iter().map(Path::to_path_buf);
            let build = (own.chain(dirs.iter().cloned()))
                .fold(Build::new(), |build, dir| build.include_dir(dir));
            let mut session = Session::new().building(build);
            let Some(file) = session.open(path) else {
                continue; // not UTF-8; not ours to parse
            };
            let expanded = session.expand(file);
            let parsed = parse_expanded(&session, &expanded.tokens);
            if !path.starts_with(corpus.join(repo)) {
                theirs.insert(hirs.len());
            }
            let hir = lower(&parsed);
            regions_are_listed(&hir, &path.display().to_string());
            hirs.push(hir);
            summaries.push(Summary::new(session.origins(), file, &parsed));
            sessions.push(session);
        }
        lowered += hirs.len() - theirs.len();

        let shared = Arc::new(Design::new(hirs.into_iter().map(Arc::new).collect()));

        let elaboration = Elaboration::new(shared.clone());

        let design = elaboration.design();
        let index = Index::new(summaries);
        let tops: Vec<String> = (index.tops().into_iter())
            .map(|(_, top)| top.name.to_string())
            .collect();
        for top in &tops {
            // Which `bind`s apply depends on the top, so each has its own.
            let elaboration = Elaboration::with_tops(shared.clone(), &[top]);
            let Some(body) = elaboration.top(top) else {
                continue;
            };
            let kept: BTreeSet<usize> = index
                .reachable(&[top])
                .expect("a top the index lists")
                .into_iter()
                .collect();
            let mut built = Built::default();
            built.walk(&elaboration, body, 0);
            tree.instances += built.instances;
            tree.undecided += built.undecided;
            tree.missing += built.missing;
            for file in built.files {
                assert!(
                    kept.contains(&file.index()),
                    "{repo}: `{top}` builds from a file `files --top {top}` drops"
                );
            }
        }
        for (file, hir) in design.files() {
            if theirs.contains(&file.index()) {
                continue;
            }
            for (symbol, definition) in constants(hir) {
                let at = SymbolRef {
                    file,
                    symbol: definition,
                };
                let body = elaboration.body(at).expect("a definition has a body");
                declared += 1;
                if !matches!(elaboration.value(body, symbol), Value::Unknown(_)) {
                    evaluated += 1;
                }
            }
        }
        for ((file, hir), session) in design.files().zip(&sessions) {
            if theirs.contains(&file.index()) {
                continue;
            }
            symbols += hir.symbols().count();
            for (_, symbol) in hir.symbols() {
                if let SymbolKind::Other(body) = &symbol.kind {
                    opaque += hir[*body].names.len();
                }
            }
            for (_, scope) in hir.scopes() {
                for member in &scope.members {
                    if let Member::Opaque(body) = member {
                        opaque += hir[*body].names.len();
                    }
                }
            }
            for (_, stmt) in hir.stmts() {
                if let StmtKind::Opaque(body) = &stmt.kind {
                    opaque += hir[*body].names.len();
                }
            }

            let resolved = design.names(file);
            // A package no file declares is a dependency the corpus lacks.
            let packages: BTreeSet<_> = (hir.exprs())
                .filter_map(|(_, expr)| match expr.kind {
                    ExprKind::Scoped { base, .. } => Some(base),
                    _ => None,
                })
                .collect();
            let connected = connected(hir);
            for (id, expr) in hir.exprs() {
                match &expr.kind {
                    ExprKind::Name(_) if connected.contains(&id) => {}
                    ExprKind::Name(_) => names += 1,
                    ExprKind::Opaque(body) => opaque += hir[*body].names.len(),
                    // Counted with the region that spells it.
                    ExprKind::Loose(_) => continue,
                    _ => {}
                }
                let Some(resolution) = resolved.expr(id) else {
                    continue;
                };
                // An implicit `.name` is counted apart, so that the bounds
                // keep measuring the names they were set on.
                if connected.contains(&id) {
                    let kind = match resolution {
                        Resolution::Declared(_) => "connection declared",
                        _ => "connection unknown",
                    };
                    *resolutions.entry(kind).or_default() += 1;
                    continue;
                }
                // A member through the hierarchy is counted apart, as it
                // was not resolved at all before.
                if let ExprKind::Member { .. } = expr.kind {
                    let kind = match resolution {
                        Resolution::Declared(_) => "member declared",
                        _ => "member unknown",
                    };
                    *resolutions.entry(kind).or_default() += 1;
                    continue;
                }
                let kind = match resolution {
                    Resolution::Declared(at) if design.is_implicit(at) => "implicit",
                    Resolution::Declared(_) => "declared",
                    Resolution::Unknown(_) => "unknown",
                    Resolution::Undeclared(_) if packages.contains(&id) => "missing package",
                    Resolution::Undeclared(_) => "undeclared",
                };
                *resolutions.entry(kind).or_default() += 1;
                if kind == "undeclared" {
                    let origins = session.origins();
                    let at = origins.spelled(origins.reported_at(expr.span));
                    let text = origins.slice(expr.span).to_string();
                    let path = origins.path(at.src_id).map(|it| it.display().to_string());
                    let place = format!(
                        "{}:{}",
                        path.unwrap_or_default(),
                        origins.line_col(at.src_id, at.start)
                    );
                    let entry = undeclared.entry(text).or_insert((0, place));
                    entry.0 += 1;
                }
            }
        }
    }

    let share = 100.0 * opaque as f64 / (names + opaque).max(1) as f64;
    eprintln!(
        "{lowered} files lowered: {symbols} symbols, {names} names used and {opaque} in \
         opaque regions ({share:.1}%)"
    );
    eprintln!("resolved: {resolutions:?}");
    eprintln!("constants: {evaluated} of {declared} evaluated");
    eprintln!(
        "trees: {} instances, {} definitions declared nowhere, {} constructs undecided",
        tree.instances, tree.missing, tree.undecided
    );
    let mut worst: Vec<_> = undeclared.into_iter().collect();
    worst.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
    for (name, (count, place)) in worst.iter().take(20) {
        eprintln!("{count:6} {name:30} {place}");
    }

    let count = |kind| resolutions.get(kind).copied().unwrap_or(0);
    assert!(
        count("undeclared") <= UNDECLARED,
        "{} names undeclared, up from {UNDECLARED}",
        count("undeclared")
    );
    assert!(
        count("unknown") <= UNKNOWN,
        "{} names unknown, up from {UNKNOWN}",
        count("unknown")
    );
}

/// The names implicit `.name` connections and arguments connect.
fn connected(hir: &Hir) -> BTreeSet<ExprId> {
    let mut args: Vec<&Arg> = Vec::new();
    for (_, symbol) in hir.symbols() {
        match &symbol.kind {
            SymbolKind::Instance(instance) => {
                args.extend(&instance.parameters);
                args.extend(&instance.connections);
            }
            SymbolKind::Class(class) => {
                args.extend(class.extends.iter().flat_map(|(_, args)| args));
            }
            _ => {}
        }
    }
    for (_, expr) in hir.exprs() {
        if let ExprKind::Call { args: called, .. } = &expr.kind {
            args.extend(called);
        }
    }
    (args.into_iter())
        .filter_map(|arg| match arg {
            Arg::Implicit { value, .. } => Some(*value),
            _ => None,
        })
        .collect()
}

/// Each parameter and enum member `hir` declares in a definition, and that
/// definition.
fn constants(hir: &Hir) -> Vec<(SymbolId, SymbolId)> {
    let mut homes = vec![hir.root(); hir.symbols().count()];
    for (id, scope) in hir.scopes() {
        for member in &scope.members {
            if let Member::Declare(symbol) = member {
                homes[symbol.index()] = id;
            }
        }
    }
    let definition = |mut scope: ScopeId| loop {
        if let Some(owner) = hir[scope].owner
            && let SymbolKind::Definition { .. } = hir[owner].kind
        {
            return Some(owner);
        }
        scope = hir[scope].parent?;
    };
    (hir.symbols())
        .filter(|(_, symbol)| {
            matches!(
                symbol.kind,
                SymbolKind::Parameter(_) | SymbolKind::EnumMember { .. }
            )
        })
        .filter_map(|(id, _)| Some((id, definition(homes[id.index()])?)))
        .collect()
}

/// What a tree holds, counted as it is walked.
#[derive(Default)]
struct Built {
    instances: usize,
    undecided: usize,
    missing: usize,
    /// The files declaring a definition the tree instantiates.
    files: BTreeSet<FileId>,
}

impl Built {
    fn walk(&mut self, elaboration: &Elaboration, body: BodyId, depth: usize) {
        if depth > Elaboration::DEPTH {
            return;
        }
        for child in elaboration.children(body).iter() {
            match &child.kind {
                ChildKind::Instance {
                    definition, body, ..
                } => {
                    self.instances += 1;
                    self.files.insert(definition.file);
                    self.walk(elaboration, *body, depth + 1);
                }
                ChildKind::Block { body } => self.walk(elaboration, *body, depth + 1),
                ChildKind::Missing { .. } => self.missing += 1,
                ChildKind::Gate { .. } => self.instances += 1,
                ChildKind::Undecided { .. } => self.undecided += 1,
            }
        }
    }
}

//! What a design builds from its tops: which generate blocks exist, which
//! definitions are reached, and each body built with the blocks in it,
//! which [`check_built`](crate::check_built) and the width lints walk.

use std::sync::atomic::{AtomicUsize, Ordering};

use astli_syntax::SyntaxKind::PACKAGE_KW;
use astli_text::{Diagnostic, Severity};
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::design::{Design, FileId, SymbolRef};
use crate::elab::{Blocks, BodyId, ChildKind, Elaboration};
use crate::hir::*;

/// Whether what stands in a generate block is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    /// In some body the tops reach, or it stands in no generate block.
    Built,
    /// Maybe, for all sema knows: under a construct it cannot decide, and
    /// built in no body, in a definition no top builds, or without tops.
    Maybe,
    /// Never, in a definition the tops build.
    Never,
}

impl Fate {
    /// The fate of what stands in `scope` of `file`, as the generate blocks
    /// around it decide.
    pub(crate) fn of(design: &Design, file: FileId, scope: ScopeId, built: Option<&Built>) -> Fate {
        let hir = &design[file];
        let Some(block) = hir.enclosing(scope, ScopeKind::Generate) else {
            return Fate::Built;
        };
        let Some(built) = built else {
            return Fate::Maybe;
        };
        let fate = |scope| built.scopes.get(&(file, scope)).copied();
        if fate(block) == Some(Fate::Built) {
            return Fate::Built;
        }
        for scope in std::iter::successors(Some(block), |&it| hir[it].parent) {
            if hir[scope].kind == ScopeKind::Definition {
                let reached = (hir[scope].owner)
                    .is_some_and(|symbol| built.reaches(SymbolRef { file, symbol }));
                return if reached { Fate::Never } else { Fate::Maybe };
            }
            if fate(scope) == Some(Fate::Maybe) {
                return Fate::Maybe;
            }
        }
        Fate::Maybe
    }

    /// `diagnostic`, an error in what has this fate: a warning where it may
    /// not be built.
    pub(crate) fn told(self, mut diagnostic: Diagnostic) -> Diagnostic {
        if self == Fate::Maybe {
            diagnostic.severity = Severity::Warning;
        }
        diagnostic
    }
}

/// What elaborating a design from its tops builds.
///
/// Below an instance of a definition more than one file declares, nothing
/// is sure to be built: which one a compiler keeps is a guess, so the
/// generate blocks there are undecided and their drivers not compared.
///
/// The walk enters [`Elaboration::BLOCKS`] generate blocks, in the order
/// of its tops and of each body's children, and takes each other block
/// for undecided, building nothing below it. What it holds then depends on
/// the tops alone, not on what else asked the elaboration first.
///
/// It holds no reference to the elaboration that made it, so files are
/// checked against it in parallel.
#[derive(Debug, Default)]
pub struct Built {
    /// Whether each generate block the walk meets is built, by its scope:
    /// one it does not meet is not listed.
    scopes: FxHashMap<(FileId, ScopeId), Fate>,
    /// The definitions some instance, or a top, builds a body of.
    definitions: FxHashSet<SymbolRef>,
    /// Each body built for a definition, once however often it is
    /// instantiated, followed by the generate blocks built inside it.
    frames: Vec<Frame>,
    /// Each frame's place in `frames`, by its body.
    by_body: FxHashMap<BodyId, usize>,
    /// The tops built for sure.
    tops: Vec<BodyId>,
    /// The generate blocks walked.
    blocks: Blocks,
    /// The scope of the first generate block built for sure that the walk
    /// did not enter.
    cut: Option<(FileId, ScopeId)>,
    /// Each instance built for sure where the tree never ends, once.
    endless: Vec<Endless>,
}

/// An instance where the tree the tops build never ends, as far as a walk
/// can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Endless {
    pub instance: SymbolRef,
    /// Whether it builds a body that holds it, which repeats the tree below
    /// forever; otherwise the walk stopped at [`Elaboration::DEPTH`].
    pub repeats: bool,
}

/// A body built, or a generate block built in one.
#[derive(Debug)]
pub struct Frame {
    /// The instance's name, or the block's.
    pub name: Box<str>,
    /// Its place in the tree, the names from the top down.
    pub path: Box<str>,
    pub body: BodyId,
    pub file: FileId,
    /// The definition's scope, or the block's.
    pub scope: ScopeId,
    /// The frame a generate block is built in, by its place in
    /// [`Built::frames`]; `None` for a body.
    pub parent: Option<usize>,
    /// The parameters every instance that builds the body gives a value, in
    /// order, or a top is given: whose defaults it never evaluates.
    given: Box<[SymbolId]>,
}

impl Frame {
    /// Whether something that builds the body leaves its parameter `symbol`
    /// at its default.
    pub(crate) fn defaults(&self, symbol: SymbolId) -> bool {
        self.given.binary_search(&symbol).is_err()
    }
}

/// An instance a body holds, to walk once the body's frames are made.
struct Pending {
    instance: SymbolRef,
    body: BodyId,
    name: Box<str>,
    path: Box<str>,
    /// Whether it is built for sure.
    certain: bool,
    depth: usize,
}

/// Elaborates the bodies below `tops` on every core, so that the walk
/// after, which must go in order, finds each one's children made. It
/// stops near as many blocks as the walk enters, `limit`, though not at the
/// same ones, which only saves the walk the work.
fn prefetch(elaboration: &Elaboration, tops: &[BodyId], limit: usize) {
    let seen = Mutex::new(FxHashSet::default());
    let blocks = AtomicUsize::new(0);
    rayon::scope(|scope| {
        for &top in tops {
            visit(scope, elaboration, &seen, &blocks, limit, top, 0);
        }
    });
}

/// Elaborates `body`, and below it, in tasks of `scope`.
fn visit<'a>(
    scope: &rayon::Scope<'a>,
    elaboration: &'a Elaboration,
    seen: &'a Mutex<FxHashSet<BodyId>>,
    blocks: &'a AtomicUsize,
    limit: usize,
    body: BodyId,
    depth: usize,
) {
    if depth > Elaboration::DEPTH || !seen.lock().insert(body) {
        return;
    }
    scope.spawn(move |scope| {
        // The blocks of an outer loop are all counted before the first is
        // looked into, and each may build as many again.
        if blocks.load(Ordering::Relaxed) >= limit {
            return;
        }
        for child in elaboration.children(body).iter() {
            match child.kind {
                ChildKind::Instance { body, .. } => {
                    visit(scope, elaboration, seen, blocks, limit, body, depth + 1);
                }
                ChildKind::Block { body } if blocks.fetch_add(1, Ordering::Relaxed) < limit => {
                    visit(scope, elaboration, seen, blocks, limit, body, depth + 1);
                }
                _ => {}
            }
        }
    });
}

impl Built {
    /// Elaborates from each of `tops`.
    pub fn new(elaboration: &Elaboration, tops: &[BodyId]) -> Built {
        Built::up_to(elaboration, tops, Elaboration::BLOCKS)
    }

    /// [`Built::new`], entering at most `limit` generate blocks.
    fn up_to(elaboration: &Elaboration, tops: &[BodyId], limit: usize) -> Built {
        prefetch(elaboration, tops, limit);
        let mut built = Built {
            blocks: Blocks::up_to(limit),
            ..Built::default()
        };
        let mut seen = FxHashSet::default();
        for &top in tops {
            let (file, scope) = elaboration.scope(top);
            let hir = &elaboration.design()[file];
            let Some(owner) = hir[scope].owner else {
                continue;
            };
            let name = &hir[owner].name.text;
            let design = elaboration.design();
            let certain = match hir[owner].kind {
                SymbolKind::Definition {
                    keyword: PACKAGE_KW,
                    ..
                } => !design.is_ambiguous(name),
                _ => !design.is_declared_twice(name),
            };
            if certain {
                built.definitions.insert(SymbolRef {
                    file,
                    symbol: owner,
                });
                built.tops.push(top);
            }
            let path = name.clone();
            let above = &mut Vec::new();
            built.instance(
                elaboration,
                top,
                name.clone(),
                path.clone(),
                certain,
                &mut seen,
                above,
                0,
            );
            // No instance builds what a top's interface ports are given.
            for (name, body) in elaboration.given_interfaces(top) {
                let path = format!("{path}.{name}").into();
                built.instance(elaboration, body, name, path, certain, &mut seen, above, 1);
            }
        }
        built.find_given(elaboration);
        built
    }

    /// Works out what each frame's `given` holds, from every instance built.
    fn find_given(&mut self, elaboration: &Elaboration) {
        let mut found: FxHashMap<BodyId, Box<[SymbolId]>> = (self.tops.iter())
            .map(|&top| (top, elaboration.given_top(top)))
            .collect();
        for frame in &self.frames {
            for child in elaboration.children(frame.body).iter() {
                let ChildKind::Instance {
                    body,
                    given,
                    certain: true,
                    ..
                } = &child.kind
                else {
                    continue;
                };
                let all = found.entry(*body).or_insert_with(|| given.clone());
                if all != given {
                    *all = (all.iter().copied())
                        .filter(|it| given.binary_search(it).is_ok())
                        .collect();
                }
            }
        }
        for frame in &mut self.frames {
            frame.given = found.remove(&frame.body).unwrap_or_default();
        }
    }

    /// Each of `definitions` built at its parameters' defaults, with the
    /// generate blocks built in it but not what its instances build: of a
    /// definition no top reaches, the one body sure to be its own. Each
    /// builds at most [`Elaboration::ALONE`] blocks.
    pub(crate) fn at_defaults(elaboration: &Elaboration, definitions: &[SymbolRef]) -> Built {
        let mut built = Built::default();
        for &definition in definitions {
            if let Some(body) = elaboration.alone(definition) {
                let name = &elaboration.design().symbol(definition).name.text;
                built.alone(elaboration, body, name);
            }
        }
        built
    }

    /// What `file` declares at its top level, outside any definition or
    /// package: like a package's, one body whatever reaches it.
    pub(crate) fn top_level(elaboration: &Elaboration, file: FileId) -> Built {
        let mut built = Built::default();
        built.outermost(elaboration, file);
        built
    }

    /// What the class `body` is a specialization of declares, as a frame of
    /// its own, which no frame of its surroundings holds.
    pub fn class(elaboration: &Elaboration, body: BodyId) -> Built {
        let (file, scope) = elaboration.scope(body);
        let hir = &elaboration.design()[file];
        let name = hir[scope].owner.map_or("", |owner| &hir[owner].name.text);
        let mut built = Built::default();
        built.alone(elaboration, body, name);
        built
    }

    fn outermost(&mut self, elaboration: &Elaboration, file: FileId) {
        let root = elaboration.design()[file].root();
        self.alone(elaboration, elaboration.default_body(file, root), "$unit");
    }

    /// Adds `body`'s frames, and not what its instances build.
    fn alone(&mut self, elaboration: &Elaboration, body: BodyId, name: &str) {
        let (name, path) = (name.into(), name.into());
        let instances = &mut Vec::new();
        self.blocks = Blocks::up_to(Elaboration::ALONE);
        self.frame(elaboration, body, name, path, None, true, instances, 0);
    }

    /// Each package the design declares, built once, and the top level of
    /// each file that declares a function or a task there. Neither has
    /// parameters, so what it declares has one value whatever reaches it,
    /// and needs no top to be built.
    pub fn packages(elaboration: &Elaboration) -> Built {
        let (mut packages, mut files) = (Vec::new(), Vec::new());
        for (file, hir) in elaboration.design().files() {
            for member in &hir[hir.root()].members {
                let &Member::Declare(symbol) = member else {
                    continue;
                };
                match hir[symbol].kind {
                    SymbolKind::Definition {
                        keyword: PACKAGE_KW,
                        ..
                    } => packages.push(SymbolRef { file, symbol }),
                    SymbolKind::Subroutine { .. } => files.push(file),
                    _ => {}
                }
            }
        }
        files.dedup();
        let mut built = Built::at_defaults(elaboration, &packages);
        for file in files {
            built.outermost(elaboration, file);
        }
        built
    }

    /// Each body the tops build, once however often it is instantiated,
    /// followed by the generate blocks built inside it, each after the
    /// frame it is built in. Past the [`Elaboration::BLOCKS`] blocks the
    /// walk enters, a block is no frame and nothing below it is built: its
    /// scope is undecided, unless the walk entered another block of it.
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// The frame of `body`, by its place in [`frames`](Built::frames):
    /// `None` for a body the walk did not build for sure, or did not enter.
    pub fn frame_of(&self, body: BodyId) -> Option<usize> {
        self.by_body.get(&body).copied()
    }

    /// The frames of the bodies the tops build for `definition` of
    /// `design`, each a distinct body: instances whose parameters are equal
    /// share one, and its frame's path is the first that reaches it.
    /// Empty for a definition no top reaches, or one two files declare, of
    /// which nothing is built for sure.
    pub fn bodies<'a>(
        &'a self,
        design: &Design,
        definition: SymbolRef,
    ) -> impl Iterator<Item = &'a Frame> {
        let scope = match design.symbol(definition).kind {
            SymbolKind::Definition { scope, .. } => Some(scope),
            _ => None,
        };
        (self.frames.iter()).filter(move |frame| {
            frame.parent.is_none() && frame.file == definition.file && Some(frame.scope) == scope
        })
    }

    /// The tops built for sure.
    pub fn tops(&self) -> &[BodyId] {
        &self.tops
    }

    /// Whether the tops build a body of `definition`.
    pub(crate) fn reaches(&self, definition: SymbolRef) -> bool {
        self.definitions.contains(&definition)
    }

    /// Each instance built for sure where the tree never ends: one that
    /// builds a body holding it, or one past [`Elaboration::DEPTH`].
    pub(crate) fn endless(&self) -> &[Endless] {
        &self.endless
    }

    /// The scope of the first generate block the walk did not enter, if it
    /// stopped at a limit.
    pub(crate) fn cut(&self) -> Option<(FileId, ScopeId)> {
        self.cut
    }

    /// Walks `body`, built for sure if `certain`, below the bodies `above`.
    #[allow(clippy::too_many_arguments)]
    fn instance(
        &mut self,
        elaboration: &Elaboration,
        body: BodyId,
        name: Box<str>,
        path: Box<str>,
        certain: bool,
        seen: &mut FxHashSet<(BodyId, bool)>,
        above: &mut Vec<BodyId>,
        depth: usize,
    ) {
        if depth > Elaboration::DEPTH || !seen.insert((body, certain)) {
            return;
        }
        // The body's frames stand together, before those of the bodies it
        // instantiates.
        let mut instances = Vec::new();
        self.frame(
            elaboration,
            body,
            name,
            path,
            None,
            certain,
            &mut instances,
            depth,
        );
        above.push(body);
        for pending in instances {
            let repeats = above.contains(&pending.body);
            if pending.certain && (repeats || pending.depth > Elaboration::DEPTH) {
                let endless = Endless {
                    instance: pending.instance,
                    repeats,
                };
                if !self
                    .endless
                    .iter()
                    .any(|it| it.instance == endless.instance)
                {
                    self.endless.push(endless);
                }
            }
            if repeats {
                continue;
            }
            let Pending {
                body,
                name,
                path,
                certain,
                depth,
                ..
            } = pending;
            self.instance(elaboration, body, name, path, certain, seen, above, depth);
        }
        above.pop();
    }

    /// Walks `body`, a body or a generate block built in the frame
    /// `parent`, adding to `instances` each instance it holds.
    #[allow(clippy::too_many_arguments)]
    fn frame(
        &mut self,
        elaboration: &Elaboration,
        body: BodyId,
        name: Box<str>,
        path: Box<str>,
        parent: Option<usize>,
        certain: bool,
        instances: &mut Vec<Pending>,
        depth: usize,
    ) {
        let (file, scope) = elaboration.scope(body);
        let id = self.frames.len();
        if certain {
            self.by_body.insert(body, id);
            self.frames.push(Frame {
                name,
                path: path.clone(),
                body,
                file,
                scope,
                parent,
                given: Box::default(),
            });
        }
        for child in elaboration.children(body).iter() {
            match &child.kind {
                ChildKind::Instance {
                    symbol,
                    definition,
                    body,
                    certain: sure,
                    ..
                } => {
                    let certain = certain && *sure;
                    if certain {
                        self.definitions.insert(*definition);
                    }
                    let name = child.name.clone();
                    let path = format!("{path}.{name}").into();
                    instances.push(Pending {
                        instance: *symbol,
                        body: *body,
                        name,
                        path,
                        certain,
                        depth: depth + 1,
                    });
                }
                ChildKind::Block { body } => {
                    let (_, scope) = elaboration.scope(*body);
                    if !self.blocks.enter(*body) {
                        self.scopes.entry((file, scope)).or_insert(Fate::Maybe);
                        if certain {
                            self.cut.get_or_insert((file, scope));
                        }
                        continue;
                    }
                    let fate = if certain { Fate::Built } else { Fate::Maybe };
                    let entry = self.scopes.entry((file, scope)).or_insert(fate);
                    if fate == Fate::Built {
                        *entry = Fate::Built;
                    }
                    let name = child.name.clone();
                    let path = format!("{path}.{name}").into();
                    let parent = Some(id);
                    self.frame(
                        elaboration,
                        *body,
                        name,
                        path,
                        parent,
                        certain,
                        instances,
                        depth + 1,
                    );
                }
                ChildKind::Undecided { scopes, .. } => {
                    for &scope in scopes {
                        self.scopes.entry((file, scope)).or_insert(Fate::Maybe);
                    }
                }
                ChildKind::Missing { .. } | ChildKind::Gate { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use astli_parse::parse_expanded;
    use astli_preproc::Session;

    use super::*;
    use crate::diagnostics::EVALUATION_LIMIT;
    use crate::{check_built, lower};

    /// `check` tells of the first block past the limit, once, and of nothing
    /// where the design ends at it. The limit itself takes gigabytes to
    /// reach, so the walk is given a smaller one.
    #[test]
    fn a_walk_that_stops_is_told() {
        let text = "module top;
            for (genvar i = 0; i < 3; i++) begin : gen_row
                for (genvar j = 0; j < 3; j++) begin : gen_cell
                    logic a;
                end
            end
            for (genvar i = 0; i < 2; i++) logic b;
        endmodule";
        let mut session = Session::new();
        let file = session.add("top.sv", text.to_string());
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
        let top = elaboration.top("top").unwrap();
        // Three rows of three cells, then two blocks without a name.
        for (limit, at) in [
            (0, Some("gen_row")),
            (3, Some("gen_cell")),
            (4, Some("gen_row")),
            (12, Some("top")),
            (13, Some("top")),
            (14, None),
        ] {
            let built = Built::up_to(&elaboration, &[top], limit);
            let found: Vec<_> = check_built(&elaboration, &built)
                .into_iter()
                .map(|(_, it)| (it.code, session.origins().slice(it.at).to_string()))
                .collect();
            let expected: Vec<_> = at
                .map(|at| (EVALUATION_LIMIT, at.to_string()))
                .into_iter()
                .collect();
            assert_eq!(found, expected, "at most {limit} blocks");
        }
    }
}

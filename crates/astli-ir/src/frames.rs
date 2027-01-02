//! The typed bodies that what a module runs stands in: those of its own
//! scopes, and those of the packages and files whose functions it calls.

use std::cell::OnceCell;
use std::sync::OnceLock;

use astli_sema::typed::{self, Subroutine, TypedBody};
use astli_sema::{Built, Elaboration, FileId, ScopeId, SymbolId, SymbolRef, Walked};
use rustc_hash::FxHashMap;

use crate::lower::Modules;
use crate::scopes::{At, Scopes};

/// A design's packages, and the top levels of its files that declare a
/// subroutine, each typed once for all modules that call into it.
pub(crate) struct Packages {
    built: Built,
    of_scope: FxHashMap<(FileId, ScopeId), usize>,
    typed: Vec<OnceLock<TypedBody>>,
}

impl Packages {
    pub fn new(elaboration: &Elaboration) -> Packages {
        let built = Built::packages(elaboration);
        let frames = built.frames().iter().enumerate();
        Packages {
            of_scope: frames
                .map(|(place, frame)| ((frame.file, frame.scope), place))
                .collect(),
            typed: built.frames().iter().map(|_| OnceLock::new()).collect(),
            built,
        }
    }
}

/// A frame's typed body, and the walk that typed it.
type Typed<'a> = (Walked<'a>, TypedBody);

/// The typed bodies one module calls into, each made when it is asked for
/// and kept: that of a scope that declares no subroutine is dropped once it
/// is lowered, as a module may have thousands.
pub(crate) struct Frames<'a> {
    modules: &'a Modules<'a>,
    /// By the scope each is of.
    own: Vec<OnceCell<Typed<'a>>>,
    /// A walk of each package, which is a thread's own.
    packages: Vec<OnceCell<Walked<'a>>>,
}

impl<'a> Frames<'a> {
    pub fn new(modules: &'a Modules<'a>, scopes: &Scopes) -> Frames<'a> {
        let packages = modules.packages().typed.iter();
        Frames {
            modules,
            own: scopes.all.iter().map(|_| OnceCell::new()).collect(),
            packages: packages.map(|_| OnceCell::new()).collect(),
        }
    }

    /// The typed body of the scope `at`.
    pub fn typed(&self, scopes: &Scopes, at: At) -> Typed<'a> {
        let (frame, built) = (scopes.all[at].frame, self.modules.built);
        let walked = (self.modules.elaboration).walk(built.frames()[frame].body);
        let typed = TypedBody::new(&walked, built, frame);
        (walked, typed)
    }

    /// The typed body of the scope `at`, kept.
    pub fn kept(&self, scopes: &Scopes, at: At) -> (&Walked<'a>, &TypedBody) {
        let (walked, typed) = self.own[at].get_or_init(|| self.typed(scopes, at));
        (walked, typed)
    }

    /// The function or task `symbol` as `at` sees it, and what it stands in:
    /// `None` for one of a class or of another module.
    pub fn subroutine(
        &self,
        scopes: &Scopes,
        at: At,
        symbol: SymbolRef,
    ) -> Option<(At, &Walked<'a>, &TypedBody, &Subroutine)> {
        let (at, walked, typed) = match scopes.declaring(at, symbol) {
            Some(at) => {
                let (walked, typed) = self.kept(scopes, at);
                (at, walked, typed)
            }
            // Neither a package nor a file's top level names a signal, so
            // it is seen from anywhere.
            None => {
                let (elaboration, packages) = (self.modules.elaboration, self.modules.packages());
                let scope = elaboration.design().symbol(symbol).scope;
                let place = *packages.of_scope.get(&(symbol.file, scope))?;
                let body = packages.built.frames()[place].body;
                let walked = self.packages[place].get_or_init(|| elaboration.walk(body));
                let typed = packages.typed[place]
                    .get_or_init(|| TypedBody::new(walked, &packages.built, place));
                (at, walked, typed)
            }
        };
        let found = typed.members().iter().find_map(|member| match member {
            typed::Member::Subroutine(it) if it.symbol == symbol.symbol => Some(it),
            _ => None,
        })?;
        Some((at, walked, typed, found))
    }
}

/// A scope of the module and the typed body of its frame.
pub(crate) struct Body<'b, 'a> {
    pub at: At,
    pub typed: &'b TypedBody,
    pub walked: &'b Walked<'a>,
    pub frames: &'b Frames<'a>,
    /// The instances written in it, by their names.
    instances: FxHashMap<SymbolId, &'b typed::Instance>,
    /// What `bind`s add to it, each with the walk for the file of its
    /// `bind`, where its expressions are written.
    added: Vec<(Walked<'a>, &'b TypedBody)>,
    /// The place in `added` of the body that holds each instance a `bind`
    /// adds, by its symbol.
    bound_at: FxHashMap<SymbolRef, usize>,
    /// Whether it is what a `bind` adds.
    pub bound: bool,
}

impl<'b, 'a> Body<'b, 'a> {
    pub fn new(at: At, (walked, typed): &'b Typed<'a>, frames: &'b Frames<'a>) -> Body<'b, 'a> {
        let elaboration = frames.modules.elaboration;
        let added = typed.members().iter().filter_map(|member| match member {
            typed::Member::Added(added) => {
                Some((elaboration.walk_in(added.body(), added.file()), added))
            }
            _ => None,
        });
        Body::of(at, walked, typed, frames, added.collect(), false)
    }

    fn of(
        at: At,
        walked: &'b Walked<'a>,
        typed: &'b TypedBody,
        frames: &'b Frames<'a>,
        added: Vec<(Walked<'a>, &'b TypedBody)>,
        bound: bool,
    ) -> Body<'b, 'a> {
        let instances = typed.members().iter().filter_map(|member| match member {
            typed::Member::Instance(instance) => Some((instance.symbol, instance)),
            _ => None,
        });
        Body {
            at,
            typed,
            walked,
            frames,
            instances: instances.collect(),
            bound_at: (added.iter().enumerate())
                .flat_map(|(place, (_, added))| {
                    let file = added.file();
                    (added.members().iter()).filter_map(move |member| match member {
                        typed::Member::Instance(it) => Some((
                            SymbolRef {
                                file,
                                symbol: it.symbol,
                            },
                            place,
                        )),
                        _ => None,
                    })
                })
                .collect(),
            added,
            bound,
        }
    }

    /// What `bind` adds the instance `symbol` with, as a body of its own,
    /// whose expressions are written in the `bind`'s file: `None` for an
    /// instance written in this one, and for one of a definition no file
    /// declares.
    pub fn added(&self, symbol: SymbolRef) -> Option<Body<'_, 'a>> {
        let (walked, typed) = self.added.get(*self.bound_at.get(&symbol)?)?;
        Some(Body::of(
            self.at,
            walked,
            typed,
            self.frames,
            Vec::new(),
            true,
        ))
    }

    /// Whether the instance `symbol` is written in the body.
    pub fn holds(&self, symbol: SymbolRef) -> bool {
        symbol.file == self.typed.file() && self.instances.contains_key(&symbol.symbol)
    }

    /// What `symbol` connects to `port` of its definition, where it is an
    /// instance this body holds, written in it or added by a `bind`.
    pub fn connected(&self, symbol: SymbolRef, port: SymbolId) -> Option<&'b typed::Connection> {
        let instance = (symbol.file == self.typed.file())
            .then(|| self.instances.get(&symbol.symbol))
            .flatten()?;
        instance.connections.iter().find(|it| it.port == port)
    }
}

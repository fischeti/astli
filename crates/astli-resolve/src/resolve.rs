//! Choosing one version of each package a design needs.
//!
//! PubGrub chooses, over the candidates [`crate::version`] describes: the
//! tagged commits of each repository, and the commits `rev`s name. A
//! package is required from one source by everything that requires it; two
//! sources of one name are two packages, which one design cannot hold.
//!
//! Requirements are strict unless the root pins a package: then its own
//! requirement of it is the only one, what anything else asks is replaced,
//! and each replaced requirement the choice does not meet is reported. A
//! workspace resolves as one, every member a root beside the workspace's,
//! so a pinned package takes what all of them require of it.
//!
//! A package the root patches is read from the directory the patch names,
//! which meets every requirement of it, since a directory has no version to
//! meet one with. Each run says so, as it does a pin's replaced
//! requirements.
//!
//! A [`Lock`] says what the last resolution chose. Its commit for a package
//! is chosen while every requirement still admits it, and a repository
//! whose locked commits are all in its mirror is not fetched. If the lock
//! no longer holds, resolution runs again with every mirror fetched, since
//! what it needs instead may be newer than the mirror.
//!
//! An offline store fetches nothing: resolution runs again over the mirrors
//! as they are, and each locked commit missing from its mirror is named, so
//! that a run that fails or moves the lock says what the cache lacks.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::panic::resume_unwind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use astli_package::mark;
use astli_package::{
    At, BENDER_MANIFEST, Description, MANIFEST, Malformed, Manifest, Package, Patches, Requirement,
    Source, Takes,
};
use astli_text::clean;
use gix::ObjectId;
use pubgrub::{
    DefaultStringReporter, Dependencies, DependencyConstraints, DependencyProvider,
    PackageResolutionStatistics, PubGrubError, Reporter, VersionSet,
};
use semver::Version;

use crate::store::key;
use crate::version::{Candidate, Candidates};
use crate::{Error, Lock, Locked, Mirror, Store, canonical};

/// One version of each package a design needs, and what the choice
/// overrode.
#[derive(Debug, Clone)]
pub struct Resolution {
    /// By name.
    pub packages: Vec<Resolved>,
    /// Each requirement a pin replaced that the chosen version does not
    /// meet, and each patch.
    pub warnings: Vec<Warning>,
    /// Each locked commit an offline store lacks, which kept it from being
    /// chosen, said as a note, [marked](astli_package::mark).
    pub uncached: Vec<String>,
}

impl Resolution {
    /// The package chosen of the name `name`, if any.
    pub fn get(&self, name: &str) -> Option<&Resolved> {
        self.packages.iter().find(|it| it.name == name)
    }

    /// The packages `from`'s design holds, by name: what its requirements,
    /// its dev-dependencies among them, reach.
    pub fn reached<'a>(&'a self, from: &'a Package) -> BTreeSet<&'a str> {
        self.reached_through(from, |_| true)
    }

    /// The packages `from`'s requirements reach through those `through`
    /// admits alone, by name: one it refuses is neither reached nor gone
    /// through.
    pub fn reached_through<'a>(
        &'a self,
        from: &'a Package,
        through: impl Fn(&Resolved) -> bool,
    ) -> BTreeSet<&'a str> {
        let required = (from.manifest.dependencies.keys())
            .chain(from.manifest.dev_dependencies.keys())
            .map(String::as_str);
        let next = |name: &str| {
            let it = self.get(name).filter(|it| through(it))?;
            Some(&it.requires[..])
        };
        reach(required, next).into_iter().collect()
    }
}

/// The names a walk from `from` reaches, in the order reached: `next` gives
/// what each one requires, which the walk goes on to, or `None` for a name
/// it neither reaches nor goes through.
fn reach<'a>(
    from: impl IntoIterator<Item = &'a str>,
    mut next: impl FnMut(&'a str) -> Option<&'a [String]>,
) -> Vec<&'a str> {
    let mut todo: Vec<&str> = from.into_iter().collect();
    let mut seen = HashSet::new();
    let mut reached = Vec::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name) {
            continue;
        }
        let Some(requires) = next(name) else {
            continue;
        };
        reached.push(name);
        todo.extend(requires.iter().map(String::as_str));
    }
    reached
}

/// Something a resolution overrode, said as a warning.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    /// The package whose requirement a pin replaced, by name, so that a
    /// run can tell only those of the packages its design holds. `None`
    /// for a patch, which every design of the workspace reads.
    pub of: Option<String>,
    /// What it says, [marked](astli_package::mark).
    pub message: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// A package the design holds, at the version chosen.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub origin: Origin,
    /// The highest version a tag on its commit gives it, if any.
    pub version: Option<Version>,
    /// The packages it depends on directly, by name.
    pub requires: Vec<String>,
    /// The `rev`s requirements name its commit by, other than the commit's
    /// own id.
    pub revs: Vec<String>,
    /// The submodules its checkout takes, and whether it fetches the files
    /// stored with Git LFS: what every requirement of it asks, together. A
    /// directory of a repository takes what the package at the same commit
    /// of it does.
    pub takes: Takes,
}

/// Where a resolved package's files are.
#[derive(Debug, Clone)]
pub struct Located {
    /// The directory it is read from: a checkout, a directory in one, or a
    /// directory on disk.
    pub dir: PathBuf,
    /// For a checkout, every file it holds, absolute: anything else in it
    /// was put there by hand.
    pub held: Option<BTreeSet<PathBuf>>,
}

impl Resolved {
    /// Where its files are, checked out into `store` first if it comes from
    /// a repository. Resolution checks nothing out, so that a run writes
    /// only the checkouts it reads.
    pub fn checkout(&self, store: &Store) -> Result<Located, Error> {
        let (url, subdir, commit) = match &self.origin {
            Origin::Dir(dir) | Origin::Patched(dir) => {
                return Ok(Located {
                    dir: dir.clone(),
                    held: None,
                });
            }
            Origin::Git { url, commit } => (url, None, *commit),
            Origin::Within {
                url,
                subdir,
                commit,
            } => (url, Some(subdir), *commit),
        };
        let named = Some((self.name.as_str(), self.version.as_ref()));
        let checkout = (store.mirror(&self.name, url)?).checkout(commit, &self.takes, named)?;
        let dir = match subdir {
            Some(subdir) => checkout.dir.join(subdir),
            None => checkout.dir,
        };
        Ok(Located {
            dir,
            held: Some(checkout.files),
        })
    }
}

/// Where a resolved package comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A repository, at the URL first written for it, at the commit chosen.
    Git { url: String, commit: ObjectId },
    /// A directory on disk, absolute.
    Dir(PathBuf),
    /// A directory of a repository, at the commit of the package whose
    /// manifest names it by `path`: the same repository, pinned by that
    /// commit.
    Within {
        url: String,
        subdir: PathBuf,
        commit: ObjectId,
    },
    /// A directory on disk, absolute, that the root patches the package to,
    /// whatever its requirements say.
    Patched(PathBuf),
}

impl Origin {
    /// The commit its files are at, for a package from a repository.
    pub fn commit(&self) -> Option<ObjectId> {
        match self {
            Origin::Git { commit, .. } | Origin::Within { commit, .. } => Some(*commit),
            Origin::Dir(_) | Origin::Patched(_) => None,
        }
    }
}

/// Where a requirement says a package comes from: its [`Origin`] before a
/// commit of it is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Git { url: String },
    Dir(PathBuf),
    Within { url: String, subdir: PathBuf },
    Patched(PathBuf),
}

impl Place {
    /// Whether two requirements name one source, URLs compared as
    /// [`canonical`] makes them.
    fn same(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Git { url: a }, Place::Git { url: b }) => canonical(a) == canonical(b),
            (Place::Dir(a), Place::Dir(b)) | (Place::Patched(a), Place::Patched(b)) => a == b,
            (Place::Within { url: a, subdir: x }, Place::Within { url: b, subdir: y }) => {
                canonical(a) == canonical(b) && x == y
            }
            _ => false,
        }
    }

    /// The origin of the package from here at `candidate`, as chosen.
    fn at(&self, candidate: &Candidate) -> Origin {
        match (self, candidate) {
            (Place::Dir(dir), _) => Origin::Dir(dir.clone()),
            (Place::Patched(dir), _) => Origin::Patched(dir.clone()),
            (Place::Git { url }, Candidate::Commit { id, .. }) => Origin::Git {
                url: url.clone(),
                commit: *id,
            },
            (Place::Within { url, subdir }, Candidate::Commit { id, .. }) => Origin::Within {
                url: url.clone(),
                subdir: subdir.clone(),
                commit: *id,
            },
            // A repository's candidates are its commits alone.
            (Place::Git { .. } | Place::Within { .. }, Candidate::Local) => {
                unreachable!("a repository's package is at a commit")
            }
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Git { url } => write!(f, "{url}"),
            Place::Dir(dir) => write!(f, "{}", dir.display()),
            Place::Patched(dir) => write!(f, "{}, patched", dir.display()),
            Place::Within { url, subdir } => write!(f, "{} in {url}", subdir.display()),
        }
    }
}

/// What a resolution's roots say of how to resolve, beside what they
/// require: the packages they pin, those this machine patches, and what
/// they describe of those without a manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    /// The packages whose roots' requirements are the only ones: what
    /// anything else asks of each is replaced.
    pub pinned: BTreeSet<String>,
    /// The packages read from a directory instead, whatever is asked of
    /// them.
    pub patches: Patches,
    /// What the root says of each package without a manifest, by name:
    /// its features are the package's where it has none.
    pub described: BTreeMap<String, Description>,
}

/// Resolves what each of `roots` depends on, directly or not, over the
/// mirrors in `store`, as `overrides` says, preferring what `lock` holds.
/// Each is a root of the resolution, which requires all its features and
/// its dev-dependencies: the first is the root, and the rest the members
/// of a workspace it is the root of.
///
/// `last` is the lock as the last resolution wrote it, of which `lock` may
/// keep only part, or none when every package resolves again. Nothing of it
/// is preferred, but what it reached is likely to be read again, so those
/// mirrors are opened together before resolution starts, with the roots'
/// own repositories.
pub fn resolve(
    store: &Store,
    roots: &[Package],
    overrides: &Overrides,
    lock: &Lock,
    last: &Lock,
) -> Result<Resolution, Error> {
    let Overrides {
        pinned,
        patches,
        described,
    } = overrides;
    if let Some(name) = pinned.iter().find(|it| {
        !(roots.iter()).any(|root| {
            root.manifest.dependencies.contains_key(*it)
                || root.manifest.dev_dependencies.contains_key(*it)
        })
    }) {
        let which = match roots.len() {
            1 => "the root does not depend on",
            _ => "no package of the workspace depends on",
        };
        return Err(Error::Resolve(format!(
            "{} names {}, which {which}",
            mark::code("[resolve] pinned"),
            mark::name(name)
        )));
    }
    let provider = |fetch_all| Provider {
        store,
        patches,
        roots,
        pinned,
        described,
        lock,
        fetch_all,
        state: RefCell::new(State::default()),
    };
    let trusting = provider(false);
    let reached = reached(roots, patches, last);
    trusting.prefetch(&reached);
    let solved = trusting.solve();
    let state = trusting.state.borrow();
    let stale = !state.trusted.is_empty()
        && (state.missed
            || match &solved {
                Ok(chosen) => trusting.moved(chosen),
                Err(_) => true,
            });
    // What this run read, which the next is likely to read again.
    let read: Vec<(String, String)> = (state.mirrors.values())
        .map(|it| (it.name.clone(), it.url.clone()))
        .chain(reached)
        .collect();
    drop(state);
    if !stale {
        return trusting.ended(solved);
    }
    // Dropped first, since it holds the mirrors' locks.
    drop(trusting);
    let fetching = provider(true);
    fetching.prefetch(&read);
    let solved = fetching.solve();
    fetching.ended(solved)
}

/// What PubGrub chooses a version of: a package, or one of its features.
///
/// A feature is a package of its own at the same versions, which depends
/// on its package at exactly its own version and on what the feature brings
/// in. So choosing a version of a package chooses its features too, and a
/// dependency a feature brings in is resolved only where that feature is
/// enabled. `default` stands for the package's default features.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Node {
    Root,
    Package(String),
    Feature(String, String),
}

/// The feature that stands for a package's default features.
const DEFAULT: &str = "default";

/// What the root is called as an asker.
const ROOT: &str = "the root package";

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Root => write!(f, "{ROOT}"),
            Node::Package(name) => write!(f, "{}", mark::name(name)),
            Node::Feature(name, feature) if feature == DEFAULT => {
                write!(f, "{}'s default features", mark::name(name))
            }
            Node::Feature(name, feature) => {
                write!(f, "{} with {}", mark::name(name), mark::name(feature))
            }
        }
    }
}

/// What a node depends on, each node once with every range asked of it
/// intersected.
type Constraints = HashMap<Node, Candidates>;

/// Adds `range` to what `constraints` asks of `node`.
fn constrain(constraints: &mut Constraints, node: Node, range: Candidates) {
    let range = match constraints.remove(&node) {
        Some(asked) => asked.intersection(&range),
        None => range,
    };
    constraints.insert(node, range);
}

/// Where the paths of a manifest are relative to.
#[derive(Clone)]
enum Base {
    /// A directory on disk, absolute: a root's, or a dependency's read
    /// there.
    Disk(PathBuf),
    /// A directory of a repository at a commit.
    Repo {
        url: String,
        commit: ObjectId,
        subdir: PathBuf,
    },
}

/// A requirement a pin replaced: who asked, of what, how, and from where
/// its paths are read.
struct Replaced {
    asker: String,
    /// The package `asker` says, by name.
    of: String,
    name: String,
    requirement: Requirement,
    base: Base,
}

struct Provider<'a> {
    store: &'a Store,
    /// What the root patches.
    patches: &'a Patches,
    /// Every package resolved as a root, the workspace's first.
    roots: &'a [Package],
    pinned: &'a BTreeSet<String>,
    described: &'a BTreeMap<String, Description>,
    lock: &'a Lock,
    /// Whether a mirror is fetched even when it holds every commit the lock
    /// names of it.
    fetch_all: bool,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// Each repository's mirror, opened and fetched once, by its store key.
    mirrors: HashMap<String, Mirror>,
    /// Each repository's tagged commits, and every version each tag gives
    /// it, by store key.
    tagged: HashMap<String, Vec<(Candidate, Vec<Version>)>>,
    /// Where each package comes from, as first required, and who required
    /// it so.
    places: HashMap<String, (Place, String)>,
    /// What each package at each candidate depends on directly.
    requires: HashMap<(String, Candidate), Vec<String>>,
    /// Each package's manifest at each candidate, and where its paths are
    /// relative to, read once.
    manifests: HashMap<(String, Candidate), (Manifest, Base)>,
    /// The candidate last chosen for each package, which its features take
    /// too.
    decided: HashMap<String, Candidate>,
    replaced: Vec<Replaced>,
    /// Each `rev` other than a commit's id that a requirement of a package
    /// named, and the commit it names, by package.
    revs: HashMap<String, BTreeSet<(String, ObjectId)>>,
    /// The mirrors not fetched, trusting the lock, by store key.
    trusted: HashSet<String>,
    /// Whether a `rev` the lock does not hold was read from such a mirror,
    /// which may know an older commit for it than upstream.
    missed: bool,
    /// Why each mirror opened ahead of resolution could not be, by store
    /// key.
    failed: HashMap<String, Error>,
    /// Each locked package whose commit an offline store lacks, by name,
    /// with its URL and the commit.
    missing: BTreeSet<(String, String, ObjectId)>,
    /// The features the last solution enabled, by package, `default` left
    /// out.
    enabled: HashSet<(String, String)>,
}

impl State {
    /// Keeps a mirror [`opened`] under its store key.
    fn open(&mut self, key: String, opened: Opened) {
        if opened.trusted {
            self.trusted.insert(key.clone());
        }
        self.missing.extend(opened.missing);
        self.mirrors.insert(key, opened.mirror);
    }

    /// What [`missing`](State::missing) holds, said as notes.
    fn uncached(&self) -> Vec<String> {
        (self.missing.iter())
            .map(|(name, url, commit)| {
                format!(
                    "{} is locked at {} of {}, which is not in the cache",
                    mark::name(name),
                    mark::version(commit),
                    mark::path(url)
                )
            })
            .collect()
    }
}

impl Provider<'_> {
    /// One candidate for each package, as PubGrub chooses them.
    fn solve(&self) -> Result<BTreeMap<String, Candidate>, Error> {
        let chosen = match pubgrub::resolve(self, Node::Root, Candidate::Local) {
            Ok(chosen) => chosen,
            Err(PubGrubError::NoSolution(mut tree)) => {
                tree.collapse_no_versions();
                let hint = match self.pinned.is_empty() {
                    true => format!(
                        "\nTo let the root's requirement of a package it depends on decide, \
                         name the package in {}.",
                        mark::code("[resolve] pinned")
                    ),
                    false => String::new(),
                };
                // What is on disk shows as no version, which leaves two
                // spaces where the report puts one around it.
                let report = DefaultStringReporter::report(&tree).replace("  ", " ");
                return Err(Error::Resolve(format!(
                    "no version of each package meets every requirement:\n{report}{hint}"
                )));
            }
            Err(PubGrubError::ErrorRetrievingDependencies { source, .. })
            | Err(PubGrubError::ErrorChoosingVersion { source, .. })
            | Err(PubGrubError::ErrorInShouldCancel(source)) => return Err(source),
        };
        let mut packages = BTreeMap::new();
        let mut enabled = HashSet::new();
        for (node, candidate) in chosen {
            match node {
                Node::Root => {}
                Node::Feature(_, feature) if feature == DEFAULT => {}
                Node::Feature(name, feature) => {
                    enabled.insert((name, feature));
                }
                Node::Package(name) => {
                    packages.insert(name, candidate);
                }
            }
        }
        self.state.borrow_mut().enabled = enabled;
        Ok(packages)
    }

    /// The resolution `solved` chose, or why there is none, with each
    /// locked commit an offline store lacks, which may be why.
    fn ended(
        &self,
        solved: Result<BTreeMap<String, Candidate>, Error>,
    ) -> Result<Resolution, Error> {
        let solved = solved.and_then(|chosen| self.finish(chosen));
        let uncached = self.state.borrow().uncached();
        match solved {
            Err(Error::Git(why) | Error::Resolve(why)) if !uncached.is_empty() => {
                Err(Error::Resolve(format!("{why}\n{}", uncached.join("\n"))))
            }
            solved => solved,
        }
    }

    /// Whether `chosen` moves a package off the commit the lock holds.
    fn moved(&self, chosen: &BTreeMap<String, Candidate>) -> bool {
        let state = self.state.borrow();
        chosen.iter().any(|(name, candidate)| {
            let (Place::Git { url }, Candidate::Commit { id, .. }) =
                (&state.places[name].0, candidate)
            else {
                return false;
            };
            self.locked(name, url).is_some_and(|it| it.commit != *id)
        })
    }

    /// The packages `chosen` holds, checked out, and what the choice
    /// overrode.
    fn finish(&self, chosen: BTreeMap<String, Candidate>) -> Result<Resolution, Error> {
        let state = &mut *self.state.borrow_mut();
        let mut warnings = self.replaced(state, &chosen)?;
        for (name, dir) in &self.patches.0 {
            let message = match chosen.contains_key(name) {
                true => format!(
                    "{} is patched: read from {}, whatever is required of it",
                    mark::name(name),
                    mark::path(dir.display())
                ),
                false => format!(
                    "{} is patched, but the design does not depend on it",
                    mark::name(name)
                ),
            };
            warnings.push(Warning { of: None, message });
        }
        // A dependency no enabled feature brought in is not a need.
        let chosen_names: BTreeSet<String> = chosen.keys().cloned().collect();
        let mut taken = self.taken(state, &chosen)?;
        // A directory of a repository is read from the checkout of the
        // package at that commit, if there is one.
        for (name, candidate) in &chosen {
            let (Place::Within { url, .. }, Candidate::Commit { id, .. }) =
                (&state.places[name].0, candidate)
            else {
                continue;
            };
            let mut united = Takes::default();
            for (other, at) in &chosen {
                if let (Place::Git { url: of }, Candidate::Commit { id: same, .. }) =
                    (&state.places[other].0, at)
                    && canonical(of) == canonical(url)
                    && same == id
                    && let Some(other) = taken.get(other)
                {
                    united.add(other);
                }
            }
            taken.insert(name.clone(), united);
        }
        let mut packages = Vec::new();
        for (name, candidate) in chosen {
            let origin = state.places[&name].0.at(&candidate);
            let commit = origin.commit();
            let version = match &candidate {
                Candidate::Commit { version, .. } => version.clone(),
                Candidate::Local => None,
            };
            let requires = (state
                .requires
                .remove(&(name.clone(), candidate))
                .unwrap_or_default())
            .into_iter()
            .filter(|it| chosen_names.contains(it))
            .collect();
            let revs = (state.revs.remove(&name).unwrap_or_default().into_iter())
                .filter(|(_, id)| Some(*id) == commit)
                .map(|(rev, _)| rev)
                .collect();
            let takes = taken.remove(&name).unwrap_or_default();
            packages.push(Resolved {
                name,
                origin,
                version,
                requires,
                revs,
                takes,
            });
        }
        // A package the design no longer holds leaves the lock whatever
        // the cache has of it.
        state
            .missing
            .retain(|(name, ..)| chosen_names.contains(name));
        let uncached = state.uncached();
        Ok(Resolution {
            packages,
            warnings,
            uncached,
        })
    }

    /// The submodules each package of `chosen` takes, and whether it
    /// fetches LFS files: the union of what every requirement of it asks,
    /// from the roots and from each package of `chosen` where the features
    /// enabled bring it in, as features add up. A requirement of it from
    /// another source asks nothing of the repository chosen.
    fn taken(
        &self,
        state: &mut State,
        chosen: &BTreeMap<String, Candidate>,
    ) -> Result<HashMap<String, Takes>, Error> {
        let mut asked: Vec<(String, Requirement, Base)> = Vec::new();
        for root in self.roots {
            for (name, requirement) in root
                .manifest
                .dependencies
                .iter()
                .chain(&root.manifest.dev_dependencies)
            {
                asked.push((
                    name.clone(),
                    requirement.clone(),
                    Base::Disk(root.root.clone()),
                ));
            }
        }
        for (name, candidate) in chosen {
            let (manifest, base) = self.manifest(state, name, candidate)?;
            let enabled: BTreeSet<String> = (state.enabled.iter())
                .filter(|(of, _)| of == name)
                .map(|(_, feature)| feature.clone())
                .collect();
            for (dependency, requirement) in manifest.required(&enabled) {
                asked.push((dependency.to_string(), requirement.clone(), base.clone()));
            }
        }
        let mut united: HashMap<String, Takes> = HashMap::new();
        for (name, requirement, base) in asked {
            if requirement.takes == Takes::default() || !chosen.contains_key(&name) {
                continue;
            }
            let from = &state.places[&name].0;
            if place(ROOT, &name, &requirement, &base).is_ok_and(|it| it.same(from)) {
                (united.entry(name).or_default()).add(&requirement.takes);
            }
        }
        Ok(united)
    }

    /// What the lock holds of the package `name`, if it locked it from
    /// `url`.
    fn locked(&self, name: &str, url: &str) -> Option<&Locked> {
        (self.lock.get(name)).filter(|it| canonical(&it.source) == canonical(url))
    }

    /// The mirror of `url`, fetched once in this run, for `name`, unless it was cloned
    /// just now or holds every commit the lock names of it.
    fn mirror<'s>(&self, state: &'s mut State, name: &str, url: &str) -> Result<&'s Mirror, Error> {
        let key = key(url)?;
        if let Some(err) = state.failed.remove(&key) {
            return Err(err);
        }
        if !state.mirrors.contains_key(&key) {
            let opened = opened(self.store, self.lock, self.fetch_all, name, url)?;
            state.open(key.clone(), opened);
        }
        Ok(&state.mirrors[&key])
    }

    /// Opens the mirror of each of `wanted`, a package's name and its URL,
    /// [`JOBS`] at a time, so that their waits on the network overlap. A
    /// failure is kept for when resolution asks for that mirror, since it
    /// may not.
    fn prefetch(&self, wanted: &[(String, String)]) {
        let mut keys = HashSet::new();
        let wanted: Vec<(String, &str, &str)> = (wanted.iter())
            .filter_map(|(name, url)| Some((key(url).ok()?, name.as_str(), url.as_str())))
            .filter(|(key, ..)| keys.insert(key.clone()))
            .collect();
        let (store, lock, fetch_all) = (self.store, self.lock, self.fetch_all);
        let next = AtomicUsize::new(0);
        let done: Vec<_> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..JOBS.min(wanted.len()))
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        while let Some((key, name, url)) =
                            wanted.get(next.fetch_add(1, Ordering::Relaxed))
                        {
                            done.push((key.clone(), opened(store, lock, fetch_all, name, url)));
                        }
                        done
                    })
                })
                .collect();
            (workers.into_iter())
                .flat_map(|it| it.join().unwrap_or_else(|panic| resume_unwind(panic)))
                .collect()
        });
        let state = &mut *self.state.borrow_mut();
        for (key, opened) in done {
            match opened {
                Ok(opened) => state.open(key, opened),
                Err(err) => {
                    state.failed.insert(key, err);
                }
            }
        }
    }

    /// The mirror of `url`, to fetch more into.
    fn mirror_mut<'s>(
        &self,
        state: &'s mut State,
        name: &str,
        url: &str,
    ) -> Result<&'s mut Mirror, Error> {
        self.mirror(state, name, url)?;
        Ok(state.mirrors.get_mut(&key(url)?).expect("opened just now"))
    }

    /// The tagged commits of `url`, each with every version its tags give.
    fn tagged<'s>(
        &self,
        state: &'s mut State,
        name: &str,
        url: &str,
    ) -> Result<&'s [(Candidate, Vec<Version>)], Error> {
        let key = key(url)?;
        if !state.tagged.contains_key(&key) {
            let mut by_commit: BTreeMap<ObjectId, Vec<Version>> = BTreeMap::new();
            for (version, id) in self.mirror(state, name, url)?.versions()? {
                by_commit.entry(id).or_default().push(version);
            }
            let tagged = (by_commit.into_iter())
                .map(|(id, versions)| {
                    let version = versions.iter().max().cloned();
                    (Candidate::Commit { version, id }, versions)
                })
                .collect();
            state.tagged.insert(key.clone(), tagged);
        }
        Ok(&state.tagged[&key])
    }

    /// `id` of `url` as a candidate, with the version its tags give it.
    fn at(
        &self,
        state: &mut State,
        name: &str,
        url: &str,
        id: ObjectId,
    ) -> Result<Candidate, Error> {
        let tagged = self.tagged(state, name, url)?;
        let found = tagged.iter().find(
            |(candidate, _)| matches!(candidate, Candidate::Commit { id: at, .. } if *at == id),
        );
        Ok(match found {
            Some((candidate, _)) => candidate.clone(),
            None => Candidate::Commit { version: None, id },
        })
    }

    /// Where `requirement` names `name`, and the candidates it admits.
    fn admitted(
        &self,
        state: &mut State,
        asker: &str,
        name: &str,
        requirement: &Requirement,
        base: &Base,
    ) -> Result<(Place, Candidates), Error> {
        let place = place(asker, name, requirement, base)?;
        let admitted = match (&place, &requirement.source) {
            (Place::Git { url }, Some(Source::Git { at, .. })) => match at {
                At::Version(required) => Candidates::of(
                    (self.tagged(state, name, url)?.iter())
                        .filter(|(_, versions)| versions.iter().any(|it| required.matches(it)))
                        .map(|(candidate, _)| candidate.clone()),
                ),
                At::Rev(rev) => {
                    // A branch moves on upstream, but the commit the lock
                    // holds for it stays chosen.
                    let locked = (self.locked(name, url))
                        .filter(|it| it.revs.contains(rev))
                        .map(|it| it.commit);
                    let mirror = self.mirror(state, name, url)?;
                    let mut found = match locked {
                        Some(id) if mirror.has(id) => Some(id),
                        _ => mirror.rev(rev),
                    };
                    if locked.is_none()
                        && ObjectId::from_hex(rev.as_bytes()).is_err()
                        && state.trusted.contains(&key(url)?)
                    {
                        state.missed = true;
                    }
                    if found.is_none()
                        && !self.store.offline
                        && let Ok(id) = ObjectId::from_hex(rev.as_bytes())
                    {
                        // A commit no branch or tag reaches any more, as
                        // after a force-push, is asked for by its id.
                        self.mirror_mut(state, name, url)?.fetch_commit(id)?;
                        found = self.mirror(state, name, url)?.rev(rev);
                    }
                    let Some(id) = found else {
                        let (which, offline) = match self.store.offline {
                            true => ("the cache of ", ", and an offline run fetches nothing"),
                            false => ("", ""),
                        };
                        return Err(Error::Resolve(format!(
                            "{asker} depends on {} at {}, which {which}{} has no branch, tag \
                             or commit named{offline}",
                            mark::name(name),
                            mark::version(rev),
                            mark::path(url)
                        )));
                    };
                    if ObjectId::from_hex(rev.as_bytes()).is_err() {
                        (state.revs.entry(name.to_string()).or_default()).insert((rev.clone(), id));
                    }
                    Candidates::of([self.at(state, name, url, id)?])
                }
            },
            (Place::Within { .. }, _) => {
                let Base::Repo { commit, .. } = base else {
                    unreachable!("only a repository's manifest names a directory within it");
                };
                Candidates::of([Candidate::Commit {
                    version: None,
                    id: *commit,
                }])
            }
            _ => Candidates::of([Candidate::Local]),
        };
        Ok((place, admitted))
    }

    /// Records that `asker` requires `name` from `place`, refusing a second
    /// source for it.
    fn require_from(
        &self,
        state: &mut State,
        asker: &str,
        name: &str,
        place: Place,
    ) -> Result<(), Error> {
        if let Some((first, by)) = state.places.get(name) {
            if !first.same(&place) {
                let named = mark::name(name);
                return Err(Error::Resolve(format!(
                    "{asker} depends on {named} from {}, but {by} from {}: two packages of one \
                     name, which one design cannot hold. If the root depends on {named}, \
                     naming it in {} lets the root's source decide",
                    mark::path(&place),
                    mark::path(first),
                    mark::code("[resolve] pinned")
                )));
            }
            return Ok(());
        }
        state
            .places
            .insert(name.to_string(), (place, asker.to_string()));
        Ok(())
    }

    /// Gives `manifest`, of the package `name` where it has no
    /// `astli.toml`, the features the root describes, each bringing in
    /// nothing.
    fn describe(&self, name: &str, manifest: &mut Manifest) {
        if let Some(description) = self.described.get(name) {
            manifest.features = description.features.clone();
            manifest.default_features = description.default_features.clone();
        }
    }

    /// The manifest of the package `name` at `candidate`, and where its
    /// paths are relative to.
    fn manifest(
        &self,
        state: &mut State,
        name: &str,
        candidate: &Candidate,
    ) -> Result<(Manifest, Base), Error> {
        let at = (name.to_string(), candidate.clone());
        if let Some(read) = state.manifests.get(&at) {
            return Ok(read.clone());
        }
        let (url, subdir, id) = match state.places[name].0.at(candidate) {
            Origin::Dir(dir) | Origin::Patched(dir) => {
                let package = Package::at(&dir)?;
                let mut manifest = package.manifest;
                if package.manifest_path.is_none() {
                    self.describe(name, &mut manifest);
                }
                let read = (manifest, Base::Disk(dir));
                state.manifests.insert(at, read.clone());
                return Ok(read);
            }
            Origin::Git { url, commit } => (url, PathBuf::new(), commit),
            Origin::Within {
                url,
                subdir,
                commit,
            } => (url, subdir, commit),
        };
        let (astli, bender) = self.mirror(state, name, &url)?.manifests(id, &subdir)?;
        let mut manifest = Manifest::parse(astli.as_deref().unwrap_or_default(), bender.as_deref())
            .map_err(|err| {
                let err = match err {
                    Malformed::Unparsed(err) => {
                        format!("{MANIFEST}: {}", err.to_string().trim_end())
                    }
                    Malformed::Astli(what) => format!("{MANIFEST}: {what}"),
                    Malformed::Bender(what) => format!("{BENDER_MANIFEST}: {what}"),
                };
                Error::Resolve(format!("{} at {candidate}: {err}", mark::name(name)))
            })?;
        if astli.is_none() {
            self.describe(name, &mut manifest);
        }
        let base = Base::Repo {
            url,
            commit: id,
            subdir,
        };
        state.manifests.insert(at, (manifest.clone(), base.clone()));
        Ok((manifest, base))
    }

    /// Adds to `constraints` what `asker` requiring `name` as `requirement`
    /// asks: the package, and the features the requirement enables there,
    /// `also` among them. What a pin replaces asks only for the features,
    /// at whatever version the root's requirement chooses, and what a patch
    /// meets asks for them in its directory.
    #[allow(clippy::too_many_arguments)]
    fn require(
        &self,
        state: &mut State,
        constraints: &mut Constraints,
        asker: &str,
        of: Option<&str>,
        base: &Base,
        name: &str,
        requirement: &Requirement,
        also: Option<&str>,
    ) -> Result<(), Error> {
        let range = if let Some(dir) = self.patches.0.get(name) {
            // Met whatever it asks, so it is not read.
            self.require_from(state, asker, name, Place::Patched(dir.clone()))?;
            let local = Candidates::of([Candidate::Local]);
            constrain(constraints, Node::Package(name.to_string()), local.clone());
            local
        } else if let Some(of) = of.filter(|_| self.pinned.contains(name)) {
            state.replaced.push(Replaced {
                asker: asker.to_string(),
                of: of.to_string(),
                name: name.to_string(),
                requirement: requirement.clone(),
                base: base.clone(),
            });
            Candidates::full()
        } else {
            let (place, admitted) = self.admitted(state, asker, name, requirement, base)?;
            self.require_from(state, asker, name, place)?;
            constrain(
                constraints,
                Node::Package(name.to_string()),
                admitted.clone(),
            );
            admitted
        };
        let features = (requirement.features.iter().map(String::as_str))
            .chain(requirement.default_features.then_some(DEFAULT))
            .chain(also);
        for feature in features {
            let node = Node::Feature(name.to_string(), feature.to_string());
            constrain(constraints, node, range.clone());
        }
        Ok(())
    }

    /// The warnings for the requirements pins replaced that `chosen` does
    /// not meet.
    fn replaced(
        &self,
        state: &mut State,
        chosen: &BTreeMap<String, Candidate>,
    ) -> Result<Vec<Warning>, Error> {
        let mut warnings = Vec::new();
        for replaced in std::mem::take(&mut state.replaced) {
            let Replaced {
                asker,
                of,
                name,
                requirement,
                base,
            } = replaced;
            let (Some(candidate), Some((origin, _))) = (chosen.get(&name), state.places.get(&name))
            else {
                continue;
            };
            let origin = origin.clone();
            // Another source is reported without fetching it, and a
            // requirement that names nothing there does not stop the run.
            let met = match place(&asker, &name, &requirement, &base) {
                Ok(asked) if asked.same(&origin) => {
                    match self.admitted(state, &asker, &name, &requirement, &base) {
                        Ok((_, admitted)) => admitted.contains(candidate),
                        Err(_) => false,
                    }
                }
                _ => false,
            };
            if !met {
                // A member's run reads it too, where "the root" would be
                // the member.
                let root = match self.roots.len() {
                    1 => "the root",
                    _ => "the workspace root",
                };
                warnings.push(Warning {
                    of: Some(of),
                    message: format!(
                        "{asker} depends on {} {}; {root} pins it to {candidate} of {}",
                        mark::name(&name),
                        described(&requirement, &base),
                        mark::path(&origin)
                    ),
                });
            }
        }
        warnings.sort();
        warnings.dedup();
        Ok(warnings)
    }
}

/// How many mirrors are fetched at once. A fetch waits on the network far
/// longer than it computes, so this is not the number of cores.
const JOBS: usize = 8;

/// A mirror opened for resolution.
struct Opened {
    mirror: Mirror,
    /// Whether it was not fetched, since it holds every commit the lock
    /// names of it.
    trusted: bool,
    /// Each locked package of its repository whose commit it lacks, by
    /// name, with the URL and the commit, where the store is offline.
    missing: Vec<(String, String, ObjectId)>,
}

/// The mirror of `url` in `store`, for `name`, fetched unless `fetch_all`
/// is off and it holds every commit `lock` names of it. One cloned just now
/// is not fetched again either, and an offline store fetches none.
fn opened(
    store: &Store,
    lock: &Lock,
    fetch_all: bool,
    name: &str,
    url: &str,
) -> Result<Opened, Error> {
    let mut mirror = store.mirror(name, url)?;
    let locked: Vec<&Locked> = (lock.packages.iter())
        .filter(|it| canonical(&it.source) == canonical(url))
        .collect();
    let trusted = !fetch_all && !locked.is_empty() && locked.iter().all(|it| mirror.has(it.commit));
    if !trusted && !mirror.fresh && !store.offline {
        mirror.fetch()?;
    }
    let mut missing = Vec::new();
    for it in locked {
        // A locked commit no branch or tag reaches any more is asked for by
        // its id. One the forge no longer serves is not chosen, and the
        // package resolves again.
        if mirror.has(it.commit) {
            continue;
        }
        match store.offline {
            true => missing.push((it.name.clone(), it.source.clone(), it.commit)),
            false => {
                let _ = mirror.fetch_commit(it.commit);
            }
        }
    }
    Ok(Opened {
        mirror,
        trusted,
        missing,
    })
}

/// What a root of a workspace is called as an asker.
fn named(root: &Package) -> String {
    match &root.manifest.name {
        Some(name) => mark::name(name),
        None => format!("the package at {}", mark::path(root.root.display())),
    }
}

/// The repositories resolution is likely to read, by package name and
/// URL: each the roots require, and the packages of `lock` they still
/// reach, each one required from the repository the lock holds it from,
/// with what those depended on when locked. A package `patches` names is
/// read from disk instead.
fn reached(roots: &[Package], patches: &Patches, lock: &Lock) -> Vec<(String, String)> {
    let required = || {
        (roots.iter()).flat_map(|it| {
            it.manifest
                .dependencies
                .iter()
                .chain(&it.manifest.dev_dependencies)
        })
    };
    let own = required().filter_map(|(name, requirement)| match &requirement.source {
        Some(Source::Git { url, .. }) if !patches.0.contains_key(name) => {
            Some((name.clone(), url.clone()))
        }
        _ => None,
    });
    let from = required()
        .filter(
            |(name, requirement)| match (&requirement.source, lock.get(name)) {
                (Some(Source::Git { url, .. }), Some(locked)) => {
                    canonical(url) == canonical(&locked.source)
                }
                _ => false,
            },
        )
        .map(|(name, _)| name.as_str());
    let next = |name: &str| match patches.0.contains_key(name) {
        true => None,
        false => lock.get(name).map(|it| &it.dependencies[..]),
    };
    let locked = (reach(from, next).into_iter())
        .filter_map(|name| lock.get(name))
        .map(|it| (it.name.clone(), it.source.clone()));
    own.chain(locked).collect()
}

/// Where `requirement` names `name`, from a manifest whose paths are
/// relative to `base`.
fn place(asker: &str, name: &str, requirement: &Requirement, base: &Base) -> Result<Place, Error> {
    match (&requirement.source, base) {
        (None, _) => Err(Error::Resolve(format!(
            "{asker} depends on {} without saying where it is: give it {} or {}",
            mark::name(name),
            mark::code("git"),
            mark::code("path")
        ))),
        (Some(Source::Git { url, .. }), _) => Ok(Place::Git { url: url.clone() }),
        (Some(Source::Path(path)), Base::Disk(dir)) => Ok(Place::Dir(clean(&dir.join(path)))),
        (Some(Source::Path(path)), Base::Repo { url, subdir, .. }) => {
            match within(&subdir.join(path)) {
                Some(subdir) => Ok(Place::Within {
                    url: url.clone(),
                    subdir,
                }),
                None => Err(Error::Resolve(format!(
                    "{asker} depends on {} at {}, outside its repository",
                    mark::name(name),
                    mark::path(path.display())
                ))),
            }
        }
    }
}

/// What a requirement from a manifest whose paths are relative to `base`
/// asks, said for a warning.
fn described(requirement: &Requirement, base: &Base) -> String {
    match &requirement.source {
        Some(Source::Git {
            url,
            at: At::Version(required),
        }) => format!("{} of {}", mark::version(required), mark::path(url)),
        Some(Source::Git {
            url,
            at: At::Rev(rev),
        }) => format!("at {} of {}", mark::version(rev), mark::path(url)),
        Some(Source::Path(path)) => {
            let path = match base {
                Base::Disk(dir) => clean(&dir.join(path)),
                Base::Repo { .. } => path.clone(),
            };
            format!("at {}", mark::path(path.display()))
        }
        None => "from nowhere said".to_string(),
    }
}

/// `path` as a directory inside the repository it is relative to, or `None`
/// if it leaves it.
fn within(path: &Path) -> Option<PathBuf> {
    let mut kept = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !kept.pop() {
                    return None;
                }
            }
            Component::Normal(part) => kept.push(part),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(kept)
}

impl DependencyProvider for Provider<'_> {
    type P = Node;
    type V = Candidate;
    type VS = Candidates;
    type M = String;
    type Priority = (bool, Reverse<usize>);
    type Err = Error;

    /// Packages before features, so that a feature takes the version its
    /// package has; then the package with the fewest candidates first, where
    /// a conflict shows soonest.
    fn prioritize(
        &self,
        node: &Node,
        range: &Candidates,
        _: &PackageResolutionStatistics,
    ) -> (bool, Reverse<usize>) {
        let package = !matches!(node, Node::Feature(..));
        (package, Reverse(range.len().unwrap_or(usize::MAX)))
    }

    fn choose_version(&self, node: &Node, range: &Candidates) -> Result<Option<Candidate>, Error> {
        let state = &mut *self.state.borrow_mut();
        let name = match node {
            Node::Root => return Ok(Some(Candidate::Local)),
            Node::Package(name) => name,
            Node::Feature(name, _) => {
                if let Some(decided) = state.decided.get(name)
                    && range.contains(decided)
                {
                    return Ok(Some(decided.clone()));
                }
                name
            }
        };
        let chosen = self.chosen(state, name, range)?;
        if let (Node::Package(name), Some(chosen)) = (node, &chosen) {
            state.decided.insert(name.clone(), chosen.clone());
        }
        Ok(chosen)
    }

    fn get_dependencies(
        &self,
        node: &Node,
        candidate: &Candidate,
    ) -> Result<Dependencies<Node, Candidates, String>, Error> {
        let state = &mut *self.state.borrow_mut();
        let mut constraints = Constraints::new();
        match node {
            // Every feature of the root's is on, so that the lock holds what
            // any selection of them needs.
            Node::Root => {
                // Each root's apart, so that two of a workspace that no
                // version meets both of are named.
                let mut first: HashMap<Node, String> = HashMap::new();
                for root in self.roots {
                    let asker = match self.roots.len() {
                        1 => ROOT.to_string(),
                        _ => named(root),
                    };
                    let mut own = Constraints::new();
                    let base = Base::Disk(root.root.clone());
                    let required = root
                        .manifest
                        .dependencies
                        .iter()
                        .chain(&root.manifest.dev_dependencies);
                    for (name, requirement) in required {
                        self.require(
                            state,
                            &mut own,
                            &asker,
                            None,
                            &base,
                            name,
                            requirement,
                            None,
                        )?;
                    }
                    // A dependency's feature its tests enable, of either
                    // table.
                    let tests = (root.manifest.test_features.iter())
                        .filter(|(_, also)| also.is_some())
                        .map(|(name, also)| {
                            let requirement = (root.manifest.dependencies.get(name))
                                .or_else(|| root.manifest.dev_dependencies.get(name))
                                .expect("a test feature's dependency is listed");
                            (name, requirement, also.as_deref())
                        });
                    let brought = (root.manifest.features.values())
                        .flat_map(|feature| &feature.dependencies)
                        .map(|(name, also)| {
                            (name, &root.manifest.dependencies[name], also.as_deref())
                        });
                    for (name, requirement, also) in brought.chain(tests) {
                        self.require(
                            state,
                            &mut own,
                            &asker,
                            None,
                            &base,
                            name,
                            requirement,
                            also,
                        )?;
                    }
                    for (node, range) in own {
                        if let (Node::Package(name), Some(asked)) = (&node, constraints.get(&node))
                            && asked.intersection(&range) == Candidates::empty()
                        {
                            return Err(Error::Resolve(format!(
                                "{} requires {} at versions {asker} rules out, and a \
                                 workspace holds one version of each package",
                                first[&node],
                                mark::name(name)
                            )));
                        }
                        first.entry(node.clone()).or_insert_with(|| asker.clone());
                        constrain(&mut constraints, node, range);
                    }
                }
            }
            Node::Package(name) => {
                let (manifest, base) = self.manifest(state, name, candidate)?;
                let asker = node.to_string();
                // What its features bring in is their nodes'.
                for (dependency, requirement) in manifest.required(&BTreeSet::new()) {
                    self.require(
                        state,
                        &mut constraints,
                        &asker,
                        Some(name),
                        &base,
                        dependency,
                        requirement,
                        None,
                    )?;
                }
                let requires = manifest.dependencies.keys().cloned().collect();
                state
                    .requires
                    .insert((name.clone(), candidate.clone()), requires);
            }
            Node::Feature(name, feature) => {
                let (manifest, base) = self.manifest(state, name, candidate)?;
                let at = Candidates::singleton(candidate.clone());
                constrain(&mut constraints, Node::Package(name.clone()), at.clone());
                if feature == DEFAULT {
                    for feature in &manifest.default_features {
                        let node = Node::Feature(name.clone(), feature.clone());
                        constrain(&mut constraints, node, at.clone());
                    }
                } else {
                    let Some(brought) = manifest.features.get(feature) else {
                        // Its own manifest dropped what the root describes,
                        // which an older commit without one would quietly
                        // give back.
                        let described = self.described.get(name.as_str());
                        if described.is_some_and(|it| it.features.contains_key(feature)) {
                            return Err(Error::Resolve(format!(
                                "{} at {candidate} has an {MANIFEST} of its own, which declares \
                                 no feature {}, though {} does: enable what that manifest \
                                 declares instead, and remove the description",
                                mark::name(name),
                                mark::name(feature),
                                mark::code(format!("[described.{name}]"))
                            )));
                        }
                        return Ok(Dependencies::Unavailable(format!(
                            "it declares no feature {}",
                            mark::name(feature)
                        )));
                    };
                    let asker = mark::name(name);
                    for (dependency, also) in &brought.dependencies {
                        let requirement = &manifest.dependencies[dependency];
                        let also = also.as_deref();
                        self.require(
                            state,
                            &mut constraints,
                            &asker,
                            Some(name),
                            &base,
                            dependency,
                            requirement,
                            also,
                        )?;
                    }
                }
            }
        }
        Ok(Dependencies::Available(DependencyConstraints::from_iter(
            constraints,
        )))
    }
}

impl Provider<'_> {
    /// The candidate to try for the package `name` among `range`: the
    /// locked commit while the range holds it, or else the highest.
    fn chosen(
        &self,
        state: &mut State,
        name: &str,
        range: &Candidates,
    ) -> Result<Option<Candidate>, Error> {
        let origin = state.places[name].0.clone();
        Ok(match origin {
            Place::Dir(_) | Place::Patched(_) => range
                .contains(&Candidate::Local)
                .then_some(Candidate::Local),
            Place::Within { .. } => range.highest([]).cloned(),
            Place::Git { url } => {
                if let Some(locked) = self.locked(name, &url) {
                    let candidate = self.at(state, name, &url, locked.commit)?;
                    if range.contains(&candidate) {
                        return Ok(Some(candidate));
                    }
                }
                let tagged = self.tagged(state, name, &url)?;
                range
                    .highest(tagged.iter().map(|(candidate, _)| candidate))
                    .cloned()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::within;

    #[test]
    fn a_path_stays_inside_its_repository() {
        assert_eq!(within(Path::new("hw/../pd")), Some(PathBuf::from("pd")));
        assert_eq!(
            within(Path::new("./ip/core")),
            Some(PathBuf::from("ip/core"))
        );
        assert_eq!(within(Path::new("../other")), None);
        assert_eq!(within(Path::new("/abs")), None);
    }
}

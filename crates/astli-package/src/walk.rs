//! The files a package holds.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use astli_text::clean;
use globset::{Glob, GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::{DirEntry, WalkBuilder, WalkState};

use crate::{BENDER_MANIFEST, Error, MANIFEST, Package, Patches, Source, mark};

/// The extensions of the files a walk yields: units, and headers written to
/// be included. A header of any other extension is found by being included.
pub const EXTENSIONS: [&str; 4] = ["sv", "svh", "v", "vh"];

/// What a walk of a package reads besides its manifest: what the run
/// decided of the package for the design it walks it for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Walk {
    /// The features enabled: for the root's own runs every one, until a
    /// design selects them, and for a dependency those
    /// [`Dependencies::select`](crate::Dependencies::select) settles.
    pub enabled: BTreeSet<String>,
    /// For a checkout in the shared store, every file its commit holds,
    /// absolute: a walk refuses any other, since it was put there by hand
    /// and would change the package for every design. `None` elsewhere.
    pub held: Option<BTreeSet<PathBuf>>,
    /// The directories the root's patches read dependencies from, which a
    /// walk of the root skips as it does a `path` dependency's.
    pub patched: Vec<PathBuf>,
    /// Whether it also yields every file below the include directories of
    /// the package and of the features enabled, as `sources` would. Only
    /// formatting wants them: a build finds a header by being included, and
    /// a file there nothing includes is no unit of the design.
    pub include_dirs: bool,
}

impl Walk {
    /// The walk of `package` for one of its own runs: every feature
    /// enabled, skipping what `patches` reads from.
    pub fn own(package: &Package, patches: &Patches) -> Walk {
        Walk {
            enabled: package.manifest.features.keys().cloned().collect(),
            held: None,
            patched: patches.0.values().cloned().collect(),
            include_dirs: false,
        }
    }
}

impl Package {
    /// The SystemVerilog files the package holds, absolute and sorted: those
    /// its `sources`, `dev` or a feature's `sources` name, less the files
    /// only disabled features name, what a `.gitignore` or `exclude` names,
    /// and what a package nested in it, one it depends on by `path`, or one
    /// patched to a directory inside it holds. A package nested in it is a
    /// directory below the root with an `astli.toml`, or with a `Bender.yml`
    /// that the fixed part of no pattern is at or inside; inside one that
    /// such a pattern reaches, only those patterns name files.
    ///
    /// Only the `.gitignore` files at or below the root apply, whether or not
    /// the root is in a repository, so that a dependency reads the same from
    /// a shared store as from its own checkout, and a package checked out
    /// where an enclosing repository ignores it is still walked. A global
    /// ignore file and `.git/info/exclude` do not apply, since they differ
    /// between machines. A virtual workspace root has no sources, so holds
    /// none.
    ///
    /// A pattern of `dev` or a feature's `sources` that names none of these
    /// files, whether its feature is enabled or not, is an error: a misspelt
    /// one would otherwise leave a feature empty, or its files in every run.
    pub fn walk(&self, walk: &Walk) -> Result<Vec<PathBuf>, Error> {
        let claims = self.claims();
        let sources =
            (self.manifest.sources.iter()).map(|pattern| ("sources".to_string(), pattern.clone()));
        // Escaped, since a directory is named as it is written, and inside
        // the root, since the manifest is refused otherwise.
        let include_dirs = (self.search_dirs(&walk.enabled).into_iter())
            .filter(|_| walk.include_dirs)
            .filter_map(|dir| {
                let parts = dir.strip_prefix(&self.root).ok()?.components();
                let parts: Option<Vec<&str>> =
                    parts.map(|part| part.as_os_str().to_str()).collect();
                let pattern = (parts?.iter())
                    .map(|part| globset::escape(part))
                    .collect::<Vec<_>>();
                Some(("include-dirs".to_string(), pattern.join("/")))
            });
        let every: Vec<_> = (sources.chain(include_dirs))
            .chain(claims.iter().cloned())
            .collect();
        let prefixes: Vec<PathBuf> = (every.iter())
            .map(|(_, pattern)| clean(&self.root.join(literal(pattern))))
            .collect();
        let filter = Arc::new(Filter {
            root: self.root.clone(),
            reached: reached(&self.root, &prefixes),
            named: claimed(&self.manifest_path, &every)?,
            prefixes,
            exclude: patterns(&self.manifest_path, "exclude", &self.manifest.exclude)?,
            enabled: self.feature_sources(&walk.enabled, true)?,
            disabled: self.feature_sources(&walk.enabled, false)?,
            claimed: claimed(&self.manifest_path, &claims)?,
            dependencies: (self.manifest.dependencies.values())
                .filter_map(|requirement| match &requirement.source {
                    Some(Source::Path(dir)) => Some(clean(&self.root.join(dir))),
                    _ => None,
                })
                .chain(walk.patched.iter().cloned())
                .collect(),
        });
        let entries = Arc::clone(&filter);
        let mut builder = WalkBuilder::new(&self.root);
        builder
            .standard_filters(false)
            .git_ignore(true)
            .require_git(false)
            .filter_entry(move |entry| {
                let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
                entries.keeps(entry.path(), is_dir)
            });

        // On as many threads as rayon's pool, which the caller sizes, since a
        // large package is thousands of directories to read, and sorted
        // after, so that the order is the paths'. Of several problems, the
        // first by its message is told, the same one every run.
        let found = Mutex::new((Vec::new(), Vec::new()));
        builder.threads(rayon::current_num_threads());
        builder.build_parallel().run(|| {
            Box::new(|entry| {
                let kept =
                    (entry.map_err(|err| err.to_string())).and_then(|entry| kept(entry, walk));
                let mut found = found.lock().expect("a walk thread panicked");
                match kept {
                    Ok(Some(path)) => found.0.push(path),
                    Ok(None) => {}
                    Err(problem) => found.1.push(problem),
                }
                WalkState::Continue
            })
        });
        let (mut files, problems) = found.into_inner().expect("a walk thread panicked");
        if let Some(problem) = problems.into_iter().min() {
            return Err(Error::Walk(problem));
        }
        files.sort();

        // Before the disabled features' files go, since a pattern of one
        // still has to name something.
        let mut unclaimed: BTreeSet<usize> = (0..claims.len()).collect();
        for path in &files {
            if unclaimed.is_empty() {
                break;
            }
            for index in matching(&self.root, &filter.claimed, path) {
                unclaimed.remove(&index);
            }
        }
        if let Some(&index) = unclaimed.first() {
            let (key, pattern) = &claims[index];
            return Err(Error::Manifest(
                self.manifest_path.clone().unwrap_or_default(),
                format!(
                    "{}: {} names no SystemVerilog file of the package",
                    mark::code(key),
                    mark::code(pattern)
                ),
            ));
        }
        files.retain(|path| filter.selected(path));
        Ok(files)
    }

    /// Each pattern of a feature's `sources` and of `dev`, with the key it
    /// is written under.
    fn claims(&self) -> Vec<(String, String)> {
        let features = (self.manifest.features.iter()).flat_map(|(name, feature)| {
            let key = format!("features.{name}.sources");
            (feature.sources.iter()).map(move |pattern| (key.clone(), pattern.clone()))
        });
        let dev = (self.manifest.dev.iter()).map(|pattern| ("dev".to_string(), pattern.clone()));
        features.chain(dev).collect()
    }

    /// The `sources` of the features `enabled` names, or of those it does
    /// not.
    fn feature_sources(&self, enabled: &BTreeSet<String>, on: bool) -> Result<GlobSet, Error> {
        let sources: Vec<String> = (self.manifest.features.iter())
            .filter(|(name, _)| enabled.contains(*name) == on)
            .flat_map(|(_, feature)| feature.sources.iter().cloned())
            .collect();
        patterns(&self.manifest_path, "features", &sources)
    }
}

/// The file `entry` is, if the walk yields it: a SystemVerilog file, which
/// the features select later. A problem if it is a file of a checkout no
/// commit holds.
fn kept(entry: DirEntry, walk: &Walk) -> Result<Option<PathBuf>, String> {
    let path = entry.path();
    if let Some(held) = &walk.held
        && entry.file_type().is_some_and(|kind| !kind.is_dir())
        && !held.contains(path)
    {
        return Err(format!(
            "{}: not a file of the commit checked out here, so put there by hand, \
             which changes the package for every design that uses it. Generate \
             into the package that needs the file, and override what it replaces",
            path.display()
        ));
    }
    let wanted = (path.extension())
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension));
    // Follows a link, which the walk itself does not.
    Ok((wanted && path.is_file()).then(|| entry.into_path()))
}

impl Package {
    /// Which of its own patterns name each file, for a manifest that has to
    /// say under which conditions a file is built.
    pub fn naming(&self) -> Result<Naming, Error> {
        let features = (self.manifest.features.iter())
            .map(|(name, feature)| {
                let key = format!("features.{name}.sources");
                Ok((
                    name.clone(),
                    patterns(&self.manifest_path, &key, &feature.sources)?,
                ))
            })
            .collect::<Result<_, Error>>()?;
        Ok(Naming {
            root: self.root.clone(),
            features,
            dev: patterns(&self.manifest_path, "dev", &self.manifest.dev)?,
        })
    }
}

/// Which of a package's patterns name a file: each feature's `sources`, and
/// `dev`.
pub struct Naming {
    root: PathBuf,
    features: Vec<(String, GlobSet)>,
    dev: GlobSet,
}

impl Naming {
    /// The features whose `sources` name `path`, by name, sorted.
    pub fn features(&self, path: &Path) -> Vec<&str> {
        (self.features.iter())
            .filter(|(_, set)| named(&self.root, set, path))
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Whether `dev` names `path`.
    pub fn dev(&self, path: &Path) -> bool {
        named(&self.root, &self.dev, path)
    }
}

/// Whether `set` names `path`, or a directory holding it, relative to `root`.
pub(crate) fn named(root: &Path, set: &GlobSet, path: &Path) -> bool {
    let relative = path.strip_prefix(root).unwrap_or(path);
    (relative.ancestors())
        .take_while(|it| !it.as_os_str().is_empty())
        .any(|it| set.is_match(it))
}

/// The indices of the patterns in `set` that name `path`, or a directory
/// holding it, relative to `root`.
fn matching(root: &Path, set: &GlobSet, path: &Path) -> Vec<usize> {
    let relative = path.strip_prefix(root).unwrap_or(path);
    (relative.ancestors())
        .take_while(|it| !it.as_os_str().is_empty())
        .flat_map(|it| set.matches(it))
        .collect()
}

/// The patterns of `claims` as one set, each refused under its own key.
fn claimed(manifest: &Option<PathBuf>, claims: &[(String, String)]) -> Result<GlobSet, Error> {
    let mut set = GlobSetBuilder::new();
    for (key, pattern) in claims {
        set.add(glob(manifest, key, pattern)?);
    }
    (set.build())
        .map_err(|err| Error::Manifest(manifest.clone().unwrap_or_default(), err.to_string()))
}

/// The part of `pattern` before its first wildcard, relative to the root:
/// the file, or the directory holding every file, it can name.
pub(crate) fn literal(pattern: &str) -> PathBuf {
    (normal(pattern).split('/'))
        .take_while(|part| !part.contains(WILDCARDS))
        .collect()
}

/// The characters that make a part of a pattern a glob rather than a name.
pub(crate) const WILDCARDS: [char; 5] = ['*', '?', '[', '{', '\\'];

/// `pattern` with its fixed part read as a path, so that `./hw/`, `hw/x/..`
/// and `hw` name the same directory; the root, `.`, names every file.
fn normal(pattern: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut fixed = true;
    for part in pattern.split('/') {
        fixed &= !part.contains(WILDCARDS);
        match part {
            "" => {}
            "." if fixed => {}
            ".." if fixed && parts.last().is_some_and(|it| *it != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    match parts.is_empty() {
        true => "**".to_string(),
        false => parts.join("/"),
    }
}

/// The patterns the manifest at `manifest` gives for `key`, matched against
/// a path relative to the root.
pub(crate) fn patterns(
    manifest: &Option<PathBuf>,
    key: &str,
    patterns: &[String],
) -> Result<GlobSet, Error> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        set.add(glob(manifest, key, pattern)?);
    }
    (set.build())
        .map_err(|err| Error::Manifest(manifest.clone().unwrap_or_default(), err.to_string()))
}

/// `pattern`, given for `key` by the manifest at `manifest`.
fn glob(manifest: &Option<PathBuf>, key: &str, pattern: &str) -> Result<Glob, Error> {
    let wrong = |why: String| {
        Error::Manifest(
            manifest.clone().unwrap_or_default(),
            format!("{}: {}: {why}", mark::code(key), mark::code(pattern)),
        )
    };
    // Matched against a path relative to the root, which an absolute
    // pattern never is.
    if pattern.starts_with('/') {
        return Err(wrong("is absolute, not relative to the root".to_string()));
    }
    (GlobBuilder::new(&normal(pattern))
        .literal_separator(true)
        .build())
    .map_err(|err| wrong(err.to_string()))
}

/// What the walk enters or yields, decided before it reads a directory, so
/// that what it leaves out costs nothing.
struct Filter {
    root: PathBuf,
    /// Every pattern of `sources`, a feature's `sources` and `dev`, and the
    /// fixed part of each, absolute and in the same order: the walk enters
    /// only the directories on the way to or below one.
    named: GlobSet,
    prefixes: Vec<PathBuf>,
    exclude: GlobSet,
    /// The sources of the enabled features, and of the others.
    enabled: GlobSet,
    disabled: GlobSet,
    /// Every pattern of a feature's `sources` and of `dev`, in the order
    /// [`Package::claims`] gives them, each of which has to name a file.
    claimed: GlobSet,
    /// The directories of the packages it depends on by `path` or reads
    /// from a patch, absolute.
    dependencies: Vec<PathBuf>,
    /// The directories below the root holding a `Bender.yml` that the fixed
    /// part of a pattern is at or inside, absolute: nested packages the walk
    /// enters anyway.
    reached: Vec<PathBuf>,
}

/// The directories strictly below `root` holding a `Bender.yml` that one of
/// `prefixes` is at or inside.
fn reached(root: &Path, prefixes: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = (prefixes.iter())
        .flat_map(|prefix| prefix.ancestors().take_while(|dir| *dir != root))
        .filter(|dir| dir.starts_with(root) && dir.join(BENDER_MANIFEST).is_file())
        .map(Path::to_path_buf)
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

impl Filter {
    /// Whether a file the walk found is in the features selected: one that
    /// only disabled features name is not. Decided per file rather than per
    /// directory, so that a file two features name is kept when either is
    /// enabled.
    fn selected(&self, path: &Path) -> bool {
        !named(&self.root, &self.disabled, path) || named(&self.root, &self.enabled, path)
    }

    fn keeps(&self, path: &Path, is_dir: bool) -> bool {
        if path == self.root {
            return true;
        }
        if path.file_name().is_some_and(|name| name == ".git") {
            return false;
        }
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        if self.exclude.is_match(relative) {
            return false;
        }
        // Another package, such as vendored IP, which would clash with the
        // dependency it copies.
        if is_dir && path.join(MANIFEST).is_file() {
            return false;
        }
        // Another package too, since most IP marks itself with a
        // `Bender.yml` alone. A bender package may list a nested one's files
        // as its own, so a pattern whose fixed part is at or inside the
        // directory still reaches it: only what a pattern finds by searching
        // the package stops here.
        if is_dir
            && path.join(BENDER_MANIFEST).is_file()
            && !self.reached.iter().any(|dir| dir == path)
        {
            return false;
        }
        // A dependency, which has a manifest only if it was written for
        // astli, holds its own files, as does a clone patched in.
        if is_dir && self.dependencies.iter().any(|dir| dir == path) {
            return false;
        }
        // Inside a nested package a pattern reaches, only the patterns whose
        // fixed part is inside it count, so that one enclosing it does not
        // take the rest.
        let within = (self.reached.iter())
            .filter(|dir| path.starts_with(dir) && path != *dir)
            .max_by_key(|dir| dir.components().count());
        let counts = |index: &usize| {
            let prefix = &self.prefixes[*index];
            within.is_none_or(|dir| prefix.starts_with(dir))
        };
        if is_dir {
            // Below a pattern's fixed part, or on the way to one.
            return (0..self.prefixes.len()).filter(counts).any(|index| {
                let prefix = &self.prefixes[index];
                path.starts_with(prefix) || prefix.starts_with(path)
            });
        }
        matching(&self.root, &self.named, path).iter().any(counts)
    }
}

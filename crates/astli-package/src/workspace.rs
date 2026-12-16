//! The workspace a package is in: the packages of one repository that share
//! a lock.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use globset::{GlobBuilder, GlobSet};
use ignore::{WalkBuilder, WalkState};
use rayon::prelude::*;

use toml::de::DeTable;

use crate::walk::{WILDCARDS, named, patterns};
use crate::{Error, MANIFEST, Package, Patches, Root, mark};

/// A package whose manifest holds `[workspace]`, and every package below it
/// in its repository, which it resolves as one: they share its lock, and
/// what else only a root's manifest says.
#[derive(Debug, Clone)]
pub struct Workspace {
    /// The package holding `[workspace]`.
    pub root: Root,
    /// Every other package in the workspace, sorted by root, each with the
    /// tables of its manifest only the workspace root's are read for as
    /// [`Root::unread`].
    pub members: Vec<Root>,
    /// The dependencies this machine reads from a directory of its own
    /// instead, as `astli patch` wrote them beside the root's manifest:
    /// they count for every package of the workspace, and a member's own
    /// are not read.
    pub patches: Patches,
}

impl Workspace {
    /// The workspace `package` is in, with its members: the nearest
    /// manifest at or above `package`'s root that holds `[workspace]`,
    /// looked for as far as the root of the repository `package` is in.
    /// `None` without one, or if it does not count `package` a member.
    ///
    /// A `[workspace]` above that one, in the same repository, is an error
    /// unless it excludes it or its `members` leave it out: a workspace has
    /// one level. So is a `[workspace]` among the members, and two members
    /// of one name.
    ///
    /// With `[workspace] members`, whether `package` is a member is told
    /// from its path, before anything is read for the rest.
    ///
    /// Each manifest is read once, `package`'s not again.
    pub fn find(package: &Root) -> Result<Option<Workspace>, Error> {
        let dir = &package.package.root;
        let mut roots = workspaces_above(package)?.into_iter();
        let Some(root) = roots.next() else {
            return Ok(None);
        };
        if let Some(outer) = roots.next()
            && holds(&outer, &root.package.root)?
        {
            return Err(nested(&outer, &root));
        }
        if !holds(&root, dir)? {
            return Ok(None);
        }
        let members = match root.workspace.as_ref().and_then(|it| it.members.as_deref()) {
            Some(list) => listed(&root, list, package)?,
            None => {
                let members = members(&root, package)?;
                // A directory the walk does not enter, such as one
                // `.gitignore` names, holds no member.
                if *dir != root.package.root && !members.iter().any(|it| it.package.root == *dir) {
                    return Ok(None);
                }
                members
            }
        };
        Workspace::new(root, members).map(Some)
    }

    /// The workspace of `package` alone, which holds the lock and the rest
    /// a workspace shares for a package in none.
    pub fn alone(package: Root) -> Result<Workspace, Error> {
        Workspace::new(package, Vec::new())
    }

    /// The workspace of `root` and `members`, with the patches beside the
    /// root's manifest.
    fn new(root: Root, members: Vec<Root>) -> Result<Workspace, Error> {
        let patches = Patches::read(&root.package.root)?;
        Ok(Workspace {
            root,
            members,
            patches,
        })
    }

    /// Every package in the workspace, the root first.
    pub fn packages(&self) -> impl Iterator<Item = &Root> {
        std::iter::once(&self.root).chain(&self.members)
    }
}

/// The roots at or above `package`'s whose manifests hold `[workspace]`,
/// nearest first, as far as the root of the repository it is in, which a
/// `.git` marks. Any other manifest is parsed but left unread, so that a
/// package in no workspace is read as it would be without one.
fn workspaces_above(package: &Root) -> Result<Vec<Root>, Error> {
    let mut found = Vec::new();
    for ancestor in package.package.root.ancestors() {
        let manifest = ancestor.join(MANIFEST);
        if package.package.manifest_path.as_ref() == Some(&manifest) {
            if package.workspace.is_some() {
                found.push(package.clone());
            }
        } else if manifest.is_file() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| Error::Io(manifest.clone(), err))?;
            let table = DeTable::parse(&text).map_err(|err| Error::unparsed(&manifest, err))?;
            if (table.get_ref().keys()).any(|key| key.get_ref() == "workspace") {
                found.push(Root::parsed(&manifest, table)?);
            }
        }
        if ancestor.join(".git").exists() {
            break;
        }
    }
    Ok(found)
}

/// Whether the workspace rooted at `root` counts the package at `dir`, at
/// or below its root, a member, as far as its manifest tells: `exclude`
/// does not name it, and `members`, if written, does. Without `members`
/// the walk tells the rest, and `exclude` naming a directory above leaves
/// `dir` out too, since the walk does not go below it; with them, as
/// [`listed`] matches it.
fn holds(root: &Root, dir: &Path) -> Result<bool, Error> {
    if *dir == root.package.root {
        return Ok(true);
    }
    let Some(list) = root.workspace.as_ref().and_then(|it| it.members.as_deref()) else {
        return Ok(!excluded(root, dir)?);
    };
    let relative = dir.strip_prefix(&root.package.root).unwrap_or(dir);
    if exclusions(root)?.is_match(relative) {
        return Ok(false);
    }
    for entry in list {
        if member_pattern(&root.package.manifest_path, entry)?.is_some_and(|it| it.names(relative))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the workspace rooted at `root` excludes the directory `dir`.
fn excluded(root: &Root, dir: &Path) -> Result<bool, Error> {
    Ok(named(&root.package.root, &exclusions(root)?, dir))
}

/// The patterns of `root`'s `[workspace] exclude`.
fn exclusions(root: &Root) -> Result<GlobSet, Error> {
    let exclude = (root.workspace.as_ref()).map_or(&[][..], |it| &it.exclude);
    patterns(&root.package.manifest_path, "workspace.exclude", exclude)
}

/// The members of the workspace rooted at `root`: the package at each
/// directory [`member_dirs`] finds. `own`, the package the workspace was
/// found from, is taken as it was read.
fn members(root: &Root, own: &Root) -> Result<Vec<Root>, Error> {
    read_members(root, &member_dirs(root)?, own)
}

/// The packages at `dirs`, sorted, each holding an `astli.toml`, read in
/// parallel and taken as members of `root`; `own` is taken as it was read.
fn read_members(root: &Root, dirs: &[PathBuf], own: &Root) -> Result<Vec<Root>, Error> {
    let read: Vec<Result<Root, Error>> = (dirs.par_iter())
        .map(|dir| {
            let manifest = dir.join(MANIFEST);
            match own.package.manifest_path.as_ref() == Some(&manifest) {
                true => Ok(own.clone()),
                false => Root::read(&manifest),
            }
        })
        .collect();
    // In the order of the directories, so that of several problems the
    // same one is told every run.
    let mut members = Vec::new();
    for member in read {
        let mut member = member?;
        if member.workspace.is_some() {
            return Err(nested(root, &member));
        }
        member.as_member();
        members.push(member);
    }
    unique(root, &members)?;
    Ok(members)
}

/// Refuses two packages of one name among `root` and `members`.
fn unique(root: &Root, members: &[Root]) -> Result<(), Error> {
    let mut names: BTreeMap<&str, &Path> = BTreeMap::new();
    for package in std::iter::once(&root.package).chain(members.iter().map(|it| &it.package)) {
        let Some(name) = &package.manifest.name else {
            continue;
        };
        if let Some(first) = names.insert(name, &package.root) {
            return Err(Error::Manifest(
                manifest_of(package),
                format!(
                    "{} is also the name of the package at {}, and a workspace holds one \
                     package of a name",
                    mark::name(name),
                    mark::path(first.display())
                ),
            ));
        }
    }
    Ok(())
}

/// The directories below `root`'s holding an `astli.toml`, sorted: each
/// but one that `[workspace] exclude` or a `.gitignore` names, or that
/// holds a `.git` of its own, as a submodule does, and so is another
/// repository, or that is inside one of these. A member may be inside
/// another.
fn member_dirs(root: &Root) -> Result<Vec<PathBuf>, Error> {
    let exclude = exclusions(root)?;
    let top = root.package.root.clone();
    let mut builder = WalkBuilder::new(&top);
    // As the walk for a package's files reads `.gitignore`, which is also
    // what keeps a patched clone in `.astli` and a bender checkout out.
    builder
        .standard_filters(false)
        .git_ignore(true)
        .require_git(false)
        .filter_entry({
            let top = top.clone();
            move |entry| {
                let path = entry.path();
                let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
                let relative = path.strip_prefix(&top).unwrap_or(path);
                path == top
                    || (is_dir
                        && path.file_name().is_none_or(|name| name != ".git")
                        && !path.join(".git").exists()
                        && !exclude.is_match(relative))
            }
        });

    // On as many threads as rayon's pool, as the walk for a package's
    // files, since every command in a workspace walks all of it first, and
    // on a network file system each directory read waits on the server. Of
    // several problems, the first by its message is told, the same one
    // every run.
    let found = Mutex::new((Vec::new(), Vec::new()));
    builder.threads(rayon::current_num_threads());
    builder.build_parallel().run(|| {
        Box::new(|entry| {
            let dir = match entry {
                Ok(entry) if entry.depth() > 0 && entry.path().join(MANIFEST).is_file() => {
                    Ok(Some(entry.into_path()))
                }
                Ok(_) => Ok(None),
                Err(err) => Err(err.to_string()),
            };
            let mut found = found.lock().expect("a walk thread panicked");
            match dir {
                Ok(Some(dir)) => found.0.push(dir),
                Ok(None) => {}
                Err(problem) => found.1.push(problem),
            }
            WalkState::Continue
        })
    });
    let (mut dirs, problems) = found.into_inner().expect("a walk thread panicked");
    if let Some(problem) = problems.into_iter().min() {
        return Err(Error::Walk(problem));
    }
    dirs.sort();
    Ok(dirs)
}

/// Why the workspace rooted at `inner` may not be where it is.
fn nested(outer: &Root, inner: &Root) -> Error {
    Error::Manifest(
        manifest_of(&inner.package),
        format!(
            "{} inside the workspace at {}, which does not exclude it: a workspace \
             holds no other",
            mark::code("[workspace]"),
            mark::path(outer.package.root.display())
        ),
    )
}

/// The manifest of a package found by its manifest.
fn manifest_of(package: &Package) -> PathBuf {
    (package.manifest_path.clone()).unwrap_or_else(|| package.root.join(MANIFEST))
}

/// The members `list`, the root's `[workspace] members`, names: each
/// directory below the root an entry names, as a path or a pattern, but
/// one `exclude` names. `exclude` is matched against the directory itself,
/// as the walk matches each directory it enters, and not against those
/// above it, which the list does not enter: `ip/*` with `ip/common`
/// excluded leaves `ip/common/*` to be named. A `.gitignore`, or a `.git`
/// in it, leaves none out, since the list says what it means. A path
/// naming no directory is an error, and so is a directory named that holds
/// no `astli.toml`, which would otherwise drop out of the workspace unseen;
/// a pattern naming nothing is not, as `ip/*` before the first block is
/// written. `own`, the package the workspace was found from, is taken as
/// it was read.
fn listed(root: &Root, list: &[String], own: &Root) -> Result<Vec<Root>, Error> {
    let top = &root.package.root;
    let exclude = exclusions(root)?;
    let mut dirs = BTreeSet::new();
    for entry in list {
        let Some(pattern) = member_pattern(&root.package.manifest_path, entry)? else {
            continue;
        };
        let mut found = Vec::new();
        pattern.expand(top, top.clone(), 0, &mut found)?;
        if found.is_empty() && pattern.is_path() {
            return Err(wrong_member(root, entry, "names no directory".to_string()));
        }
        for dir in found {
            let relative = dir.strip_prefix(top).unwrap_or(&dir);
            if dir == *top || exclude.is_match(relative) {
                continue;
            }
            if !dir.join(MANIFEST).is_file() {
                return Err(wrong_member(
                    root,
                    entry,
                    format!(
                        "names {}, which holds no {MANIFEST}: write one, or name the directory \
                         in {}",
                        mark::path(relative.display()),
                        mark::code("workspace.exclude")
                    ),
                ));
            }
            dirs.insert(dir);
        }
    }
    let dirs: Vec<PathBuf> = dirs.into_iter().collect();
    read_members(root, &dirs, own)
}

/// What is wrong with `entry` of the `[workspace] members` of `root`.
fn wrong_member(root: &Root, entry: &str, why: String) -> Error {
    Error::Manifest(
        manifest_of(&root.package),
        format!(
            "{}: {}: {why}",
            mark::code("workspace.members"),
            mark::code(entry)
        ),
    )
}

/// The directories no member is in, nor any pattern reads: git's, and
/// astli's own, where a patched clone and a build are kept.
const SKIPPED: [&str; 2] = [".git", ".astli"];

/// An entry of `[workspace] members`, read: its parts, and the pattern
/// they make, matched against a path relative to the root as `exclude`'s
/// are.
pub(crate) struct MemberPattern {
    parts: Vec<String>,
    set: GlobSet,
}

/// `entry` of the `[workspace] members` of the manifest at `manifest`,
/// checked, or `None` if it names the root, which is in the workspace
/// anyway.
pub(crate) fn member_pattern(
    manifest: &Option<PathBuf>,
    entry: &str,
) -> Result<Option<MemberPattern>, Error> {
    const KEY: &str = "workspace.members";
    let wrong = |why: &str| {
        Error::Manifest(
            manifest.clone().unwrap_or_default(),
            format!("{}: {}: {why}", mark::code(KEY), mark::code(entry)),
        )
    };
    // Checked whole, as written, for its syntax and that it is relative.
    patterns(manifest, KEY, &[entry.to_string()])?;
    let parts: Vec<String> = (split(entry).into_iter())
        .filter(|part| !part.is_empty() && *part != ".")
        .map(String::from)
        .collect();
    if parts.iter().any(|part| part == "..") {
        return Err(wrong("leaves the workspace root, and a member is below it"));
    }
    if parts.iter().any(|part| SKIPPED.contains(&part.as_str())) {
        return Err(wrong("is inside `.git` or `.astli`, which hold no member"));
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let set = patterns(manifest, KEY, &[parts.join("/")])?;
    Ok(Some(MemberPattern { parts, set }))
}

/// `entry` split at each `/` outside braces, which may hold one.
fn split(entry: &str) -> Vec<&str> {
    let (mut parts, mut start, mut depth) = (Vec::new(), 0, 0usize);
    for (at, char) in entry.char_indices() {
        match char {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => {
                parts.push(&entry[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&entry[start..]);
    parts
}

impl MemberPattern {
    /// Whether it is a path, with no wildcard.
    fn is_path(&self) -> bool {
        (self.parts.iter()).all(|part| !part.contains(WILDCARDS))
    }

    /// Whether it names the directory at `relative` to the root, told
    /// from the path alone.
    fn names(&self, relative: &Path) -> bool {
        let skipped =
            (relative.components()).any(|part| SKIPPED.iter().any(|it| part.as_os_str() == *it));
        !skipped && self.set.is_match(relative)
    }

    /// Adds to `found` the directories at or below `dir`, which the parts
    /// before `at` name, that the rest names. Only what the parts need is
    /// read: a name is joined, a part with a wildcard reads its one
    /// directory, and `**` walks everything below.
    fn expand(
        &self,
        top: &Path,
        dir: PathBuf,
        at: usize,
        found: &mut Vec<PathBuf>,
    ) -> Result<(), Error> {
        let Some(part) = self.parts.get(at) else {
            found.push(dir);
            return Ok(());
        };
        if !part.contains(WILDCARDS) {
            let next = dir.join(part);
            if next.is_dir() {
                self.expand(top, next, at + 1, found)?;
            }
            return Ok(());
        }
        // A part that does not read as a name alone, such as one holding
        // braces around a `/`, is matched with the rest, as `**` is.
        let alone = (!part.contains("**") && !part.contains('/'))
            .then(|| GlobBuilder::new(part).literal_separator(true).build().ok())
            .flatten();
        let Some(glob) = alone else {
            return self.below(top, &dir, found);
        };
        let matcher = glob.compile_matcher();
        let io = |err| Error::Io(dir.clone(), err);
        let mut children = Vec::new();
        for entry in std::fs::read_dir(&dir).map_err(io)? {
            let path = entry.map_err(io)?.path();
            let name = Path::new(path.file_name().unwrap_or_default());
            if !SKIPPED.iter().any(|it| name == Path::new(it))
                && matcher.is_match(name)
                && path.is_dir()
            {
                children.push(path);
            }
        }
        for child in children {
            self.expand(top, child, at + 1, found)?;
        }
        Ok(())
    }

    /// Adds to `found` every directory at or below `dir` the whole pattern
    /// names.
    fn below(&self, top: &Path, dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), Error> {
        let mut builder = WalkBuilder::new(dir);
        builder.standard_filters(false).filter_entry(|entry| {
            entry.file_type().is_some_and(|kind| kind.is_dir())
                && !SKIPPED.iter().any(|it| entry.file_name() == *it)
        });
        for entry in builder.build() {
            let entry = entry.map_err(|err| Error::Walk(err.to_string()))?;
            let path = entry.path();
            if self.set.is_match(path.strip_prefix(top).unwrap_or(path)) {
                found.push(path.to_path_buf());
            }
        }
        Ok(())
    }
}

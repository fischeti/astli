//! What the root says of a dependency that has no manifest: the files its
//! manifest would select, until it has one of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::features::{self, Feature};
use crate::package::{Unsourced, checked_source, inside, unfetched};
use crate::walk::patterns;
use crate::{Error, Package, mark};

/// A `[described.NAME]` table: what the dependency's own `[package]` and
/// `[features]` would say of its files, relative to the dependency's root,
/// so that it moves there unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    /// `None` when not written, so that the default applies.
    pub sources: Option<Vec<String>>,
    pub include_dirs: Option<Vec<PathBuf>>,
    pub exclude: Vec<String>,
    /// Its features by name, each bringing in no dependency, since choosing
    /// versions stays with the dependency's own requirements.
    pub features: BTreeMap<String, Feature>,
    /// Those of `features` a requirement gets unless it turns them off.
    pub default_features: Vec<String>,
}

/// A `[described.NAME]` table as written.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Written {
    sources: Option<Vec<String>>,
    include_dirs: Option<Vec<PathBuf>>,
    exclude: Vec<String>,
    features: toml::Table,
}

impl Written {
    /// The description of the dependency `name`, or what is wrong with it,
    /// [marked](crate::mark).
    pub(crate) fn read(self, name: &str) -> Result<Description, String> {
        let key = format!("described.{name}.features");
        let (features, default_features) = features::read(&key, self.features)?;
        if let Some((feature, _)) = (features.iter()).find(|(_, it)| !it.dependencies.is_empty()) {
            return Err(format!(
                "{}: a description brings in no dependency, since its versions are the \
                 dependency's own to choose; give the root a feature that requires it",
                mark::code(format!("{key}.{feature}.dependencies")),
            ));
        }
        Ok(Description {
            sources: self.sources,
            include_dirs: self.include_dirs,
            exclude: self.exclude,
            features,
            default_features,
        })
    }
}

impl Package {
    /// The package as `description` describes it, which `manifest`, the
    /// root's, writes as `[described.<name>]`; or why a path in it is not
    /// in the package. Only a package without a manifest of its own is
    /// described, so what the description says replaces the defaults, and
    /// its features are the package's.
    pub fn described(
        mut self,
        name: &str,
        description: &Description,
        manifest: &Path,
    ) -> Result<Package, Error> {
        let checked = |key: &str, written: &Path| -> Result<PathBuf, Error> {
            let full = inside(&self.root, written);
            let why = match &full {
                Some(full) => match unfetched(&self.root, full) {
                    Some(why) => format!("is in {why}"),
                    None if full.exists() => return Ok(full.clone()),
                    None => format!("is not in {}", mark::name(name)),
                },
                None => format!("is not in {}", mark::name(name)),
            };
            Err(Error::Manifest(
                manifest.to_path_buf(),
                format!(
                    "{}: {} {why}",
                    mark::code(format!("described.{name}.{key}")),
                    mark::path(written.display()),
                ),
            ))
        };
        let sourced = |key: &str, sources: &[String]| -> Result<(), Error> {
            let key = format!("described.{name}.{key}");
            patterns(&Some(manifest.to_path_buf()), &key, sources)?;
            for pattern in sources {
                checked_source(&self.root, pattern).map_err(|why| {
                    let why = match why {
                        Unsourced::Unfetched(why) => format!("is in {why}"),
                        Unsourced::Outside | Unsourced::Missing => {
                            format!("is not in {}", mark::name(name))
                        }
                    };
                    Error::Manifest(
                        manifest.to_path_buf(),
                        format!("{}: {} {why}", mark::code(&key), mark::code(pattern)),
                    )
                })?;
            }
            Ok(())
        };
        if let Some(sources) = &description.sources {
            sourced("sources", sources)?;
        }
        for (feature, written) in &description.features {
            sourced(&format!("features.{feature}.sources"), &written.sources)?;
            for dir in &written.include_dirs {
                checked(&format!("features.{feature}.include-dirs"), dir)?;
            }
        }
        if let Some(sources) = &description.sources {
            self.manifest.sources = sources.clone();
        }
        if let Some(dirs) = &description.include_dirs {
            self.include_dirs = (dirs.iter())
                .map(|path| checked("include-dirs", path))
                .collect::<Result<_, _>>()?;
        }
        self.manifest.features = description.features.clone();
        self.manifest.default_features = description.default_features.clone();
        self.manifest
            .exclude
            .extend(description.exclude.iter().cloned());
        Ok(self)
    }
}

impl Description {
    /// Each of its `exclude` patterns that matches none of `held`, the
    /// absolute paths of every file of the package at `root`, nor any
    /// directory holding one: written for a file the package no longer has.
    pub fn unmatched(&self, root: &Path, held: &BTreeSet<PathBuf>) -> Vec<&str> {
        // A walk excludes a directory by its own path, so a pattern naming
        // one matches every file under it.
        let relative: BTreeSet<&Path> = (held.iter())
            .filter_map(|path| path.strip_prefix(root).ok())
            .flat_map(Path::ancestors)
            .filter(|path| !path.as_os_str().is_empty())
            .collect();
        (self.exclude.iter())
            .filter(|pattern| {
                // Checked when the root's manifest was read.
                let Ok(set) = patterns(&None, "", std::slice::from_ref(pattern)) else {
                    return false;
                };
                !relative.iter().any(|path| set.is_match(path))
            })
            .map(String::as_str)
            .collect()
    }
}

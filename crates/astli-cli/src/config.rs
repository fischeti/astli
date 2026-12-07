//! `astli.toml`: the lint levels a project sets, for all of it and per path,
//! the options of its rules, and the layout its formatting takes and the
//! files it leaves alone.
//!
//! The file `--config` names serves a run alone. Without it, the manifest
//! of the package the current directory is in does, over the workspace
//! root's when the package is a member, so that a repository states its
//! style once. Paths in each are relative to it, so it can live at a
//! repository's root and be run from anywhere below. Each `[lint]` may
//! extend a style a team shares, which it then sets over.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use astli_fmt::Options;
use astli_lint::{Config, Group, Level};
use astli_package::{MANIFEST, Package, Root, mark};
use globset::{GlobBuilder, GlobMatcher, GlobSet, GlobSetBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use usage_rs::Args;

use crate::discovery::Plan;
use crate::error::{Error, Result};
use crate::run::Run;
use crate::settle;
use crate::target::{self, Target};
use crate::term;

/// Severity overrides for lint rules and groups.
///
/// Long flags only: `-D` defines a macro, in `lint` as in every other
/// command and every tool a command line is copied from, and `-A` and `-W`
/// without it would leave a set of two.
#[derive(Args, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Levels {
    /// Silence a lint rule or entire rule group (can be repeated)
    #[usage(long, value_name = "RULE")]
    pub allow: Vec<String>,
    /// Set a lint rule or entire rule group to emit warnings (can be repeated)
    #[usage(long, value_name = "RULE")]
    pub warn: Vec<String>,
    /// Set a lint rule or entire rule group to emit fatal errors (can be repeated)
    #[usage(long, value_name = "RULE")]
    pub deny: Vec<String>,
}

impl Levels {
    /// Sets each name in `config`. Groups go first, so a rule named on its
    /// own wins over its group whichever list names it; among lists, the
    /// stricter wins.
    pub fn apply(&self, config: &mut Config) -> std::result::Result<(), astli_lint::UnknownRule> {
        let lists = [
            (&self.allow, Level::Allow),
            (&self.warn, Level::Warn),
            (&self.deny, Level::Deny),
        ];
        let is_group = |name: &&String| Group::named(name).is_some();
        // Groups first, so that a rule named on its own wins over its group.
        for (names, level) in lists {
            for name in names.iter().filter(|name| is_group(name)) {
                config.set(name, level)?;
            }
        }
        for (names, level) in lists {
            for name in names.iter().filter(|name| !is_group(name)) {
                config.set(name, level)?;
            }
        }
        Ok(())
    }
}

/// What a project sets of [`Options`], the rest keeping their defaults,
/// and the files it leaves as they are.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Fmt {
    width: Option<usize>,
    indent: Option<usize>,
    max_pad: Option<usize>,
    comment_regions: Option<bool>,
    exclude: Vec<String>,
}

/// A project's formatting configuration.
pub struct FmtConfig {
    /// The layout, over the defaults.
    pub options: Options,
    /// Each manifest's `exclude`, with the directory it is relative to.
    exclude: Vec<(PathBuf, GlobSet)>,
}

impl FmtConfig {
    /// Reads `explicit`, or the manifest of the package `target` chose,
    /// over the workspace root's. With neither, the defaults, and no file
    /// excluded.
    pub fn load(target: &Target, explicit: Option<&Path>) -> Result<FmtConfig> {
        let mut options = Options::default();
        let mut excludes = Vec::new();
        for read in read(target, explicit)? {
            let Fmt {
                width,
                indent,
                max_pad,
                comment_regions,
                exclude,
            } = read.table("fmt", |package| &package.manifest.fmt)?;
            // Key by key, so that a member changing one keeps the rest of
            // the root's.
            options = Options {
                width: width.unwrap_or(options.width),
                indent: indent.unwrap_or(options.indent),
                max_pad: max_pad.unwrap_or(options.max_pad),
                comment_regions: comment_regions.unwrap_or(options.comment_regions),
            };

            let wrong = |what: String| {
                let key = mark::code("exclude");
                Error::failed(format!("{}: [fmt]: {key}: {what}", read.name))
            };
            let mut set = GlobSetBuilder::new();
            for pattern in &exclude {
                let glob = GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .build()
                    .map_err(|err| wrong(format!("{}: {err}", mark::code(pattern))))?;
                set.add(glob);
            }
            let set = set.build().map_err(|err| wrong(err.to_string()))?;
            excludes.push((read.root().to_path_buf(), set));
        }

        Ok(FmtConfig {
            options,
            exclude: excludes,
        })
    }

    /// Whether an `exclude` names `file` or a directory it is in, by its
    /// path relative to the manifest that wrote it, as a package's
    /// `exclude` does.
    pub fn excludes(&self, file: &Path) -> bool {
        let Ok(absolute) = std::path::absolute(file) else {
            return false;
        };
        self.exclude.iter().any(|(root, exclude)| {
            let Ok(relative) = absolute.strip_prefix(root) else {
                return false;
            };
            (relative.ancestors())
                .take_while(|it| !it.as_os_str().is_empty())
                .any(|it| exclude.is_match(it))
        })
    }
}

/// A manifest a configuration is read from, with what explains it.
struct Read {
    /// The package whose manifest it is.
    package: Root,
    /// What a message about it calls it.
    name: String,
}

/// The manifests the configuration is read from, each over the one before:
/// `explicit` alone, or else the workspace root's, when the package
/// `target` chose is a member of one, and then the package's. With
/// neither, there are none, and every table is empty.
fn read(target: &Target, explicit: Option<&Path>) -> Result<Vec<Read>> {
    if let Some(path) = explicit {
        return Ok(vec![Read::of(Root::read(path)?)]);
    }
    let Some(package) = target.package()? else {
        return Ok(Vec::new());
    };
    let mut read = Vec::new();
    if let Some(workspace) = target.workspace()?
        && workspace.root.package.root != package.package.root
    {
        read.push(Read::of(workspace.root));
    }
    read.push(Read::of(package));
    Ok(read)
}

impl Read {
    /// The manifest of `package`.
    fn of(package: Root) -> Read {
        let name = (package.package.manifest_path.as_deref())
            .unwrap_or(Path::new(MANIFEST))
            .display()
            .to_string();
        Read { package, name }
    }

    /// The manifest's table `key`, which `table` picks, as `T`.
    fn table<T: DeserializeOwned + Default>(
        &self,
        key: &str,
        table: fn(&Package) -> &toml::Table,
    ) -> Result<T> {
        toml::Value::Table(table(&self.package.package).clone())
            .try_into()
            // A TOML error ends in a newline, which a message does not.
            .map_err(|err| {
                let err = err.to_string();
                Error::failed(format!("{}: [{key}]: {}", self.name, err.trim_end()))
            })
    }

    /// The directory paths in the manifest are relative to.
    fn root(&self) -> &Path {
        &self.package.package.root
    }

    /// The `[lint]` of the style `extends` names, and what a message about
    /// it calls it: a dev-dependency's manifest, or a file at a path relative
    /// to this one, or the `astli.toml` in a directory there.
    ///
    /// A style is a dev-dependency since only the root's `[lint]` is read: a
    /// dependent would fetch it for nothing.
    fn style(&self, run: &Run, extends: &str, plan: &Plan) -> Result<(String, Lint)> {
        let root = &self.package;
        let package = &root.package;
        let (name, table) = if package.manifest.dev_dependencies.contains_key(extends) {
            let style = match plan.dependency(&package.root, extends) {
                Some(style) => style.clone(),
                None => {
                    let here = target::Here::of(run, root.clone())?;
                    let loaded = settle::dependencies(run, &here, run.args.locked)?;
                    let found = (loaded.dependencies.packages)
                        .into_iter()
                        .find(|it| it.name == extends);
                    found.expect("a dev-dependency is resolved").package
                }
            };
            let name = match &style.manifest_path {
                Some(manifest) => manifest.display().to_string(),
                None => mark::name(extends),
            };
            (name, style.manifest.lint)
        } else if package.manifest.dependencies.contains_key(extends) {
            let problem = term::error(format!(
                "{}: {} extends {}, a dependency, which every package depending on this one \
                 fetches",
                self.name,
                mark::code("[lint]"),
                mark::name(extends)
            ));
            let help = format!("move it to {}", mark::code("[dev-dependencies]"));
            return Err(problem.help(help).into());
        } else {
            let mut path = package.root.join(extends);
            if path.is_dir() {
                path.push(MANIFEST);
            }
            // A virtual root has no dev-dependencies to name.
            if !path.is_file() && root.is_virtual() {
                return Err(Error::failed(format!(
                    "{}: {} extends {}, which is no file, and a virtual workspace root has no \
                     dev-dependencies",
                    self.name,
                    mark::code("[lint]"),
                    mark::code(extends)
                )));
            }
            if !path.is_file() {
                return Err(Error::failed(format!(
                    "{}: {} extends {}, which is neither a dev-dependency nor a file",
                    self.name,
                    mark::code("[lint]"),
                    mark::code(extends)
                )));
            }
            let text = std::fs::read_to_string(&path).map_err(|err| Error::io(&path, err))?;
            let name = path.display().to_string();
            let mut file: toml::Table = text.parse().map_err(|err: toml::de::Error| {
                Error::failed(format!("{name}: {}", err.to_string().trim_end()))
            })?;
            let table = match file.remove("lint") {
                Some(toml::Value::Table(table)) => table,
                _ => toml::Table::new(),
            };
            (name, table)
        };
        if table.is_empty() {
            return Err(Error::failed(format!(
                "{name}: sets nothing in {}, so it is no style to extend",
                mark::code("[lint]")
            )));
        }
        let lint = toml::Value::Table(table)
            .try_into()
            .map_err(|err: toml::de::Error| {
                Error::failed(format!("{name}: [lint]: {}", err.to_string().trim_end()))
            })?;
        Ok((name, lint))
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Lint {
    /// The style it sets over: a dev-dependency's name, or a path.
    extends: Option<String>,
    // Spelled out rather than a flattened `Levels`: flattening loses where
    // an unknown key is and which keys were expected.
    allow: Vec<String>,
    warn: Vec<String>,
    deny: Vec<String>,
    /// Kept as a table so that the patterns apply in the order written.
    paths: toml::Table,
    /// Each rule's options, by its name, and each option's values by its
    /// key: a list of strings, or a flag.
    rules: BTreeMap<String, BTreeMap<String, Setting>>,
}

/// An option's values as `astli.toml` writes them. A flag is passed on as
/// the one string that spells it, as every option's values are strings.
#[derive(Deserialize)]
#[serde(untagged, expecting = "a list of strings, or `true` or `false`")]
enum Setting {
    Flag(bool),
    Values(Vec<String>),
}

/// Sets each option `rules` holds in `config`, over what it was.
fn set_options(
    rules: &BTreeMap<String, BTreeMap<String, Setting>>,
    config: &mut Config,
) -> std::result::Result<(), String> {
    for (rule, options) in rules {
        for (key, setting) in options {
            let values = match setting {
                Setting::Flag(flag) => &[flag.to_string()][..],
                Setting::Values(values) => values,
            };
            config
                .set_option(rule, key, values)
                .map_err(|err| format!("{}: {err}", mark::code(format!("[lint.rules.{rule}]"))))?;
        }
    }
    Ok(())
}

/// A project's lint configuration, ready to answer for each file.
pub struct LintConfig {
    /// The levels for every file: the file's.
    all: Config,
    /// The command line's, which apply over the patterns.
    flags: Levels,
    /// Each manifest's patterns, with the directory they are relative to,
    /// in order, and each pattern's levels, which apply over `all`.
    paths: Vec<(PathBuf, Vec<(GlobMatcher, Levels)>)>,
}

impl LintConfig {
    /// Reads `explicit`, or the manifest of the package `target` chose,
    /// over the workspace root's, each over the style it extends. `flags`
    /// apply last, over each file's patterns. With no file, they apply
    /// over the defaults.
    ///
    /// A style that is a dev-dependency is found among those `plan`
    /// resolved, or resolved here when the plan's files are named rather
    /// than its package's, or it is the workspace root's.
    pub fn load(
        run: &Run,
        target: &Target,
        explicit: Option<&Path>,
        flags: &Levels,
        plan: &Plan,
    ) -> Result<LintConfig> {
        let mut all = Config::default();
        let mut paths = Vec::new();
        for read in read(target, explicit)? {
            let matchers = read.lint(run, plan, &mut all)?;
            paths.push((read.root().to_path_buf(), matchers));
        }
        // The flags apply per file, over its patterns; here they are only
        // checked, so a name that is no rule fails the run before any file.
        flags.apply(&mut all.clone()).map_err(|err| {
            term::error(err.to_string()).help(format!("{} names every rule", mark::code("--list")))
        })?;

        Ok(LintConfig {
            all,
            flags: flags.clone(),
            paths,
        })
    }

    /// The levels for `file`: every pattern that matches its path relative
    /// to the manifest that wrote it, in order, over those for all files,
    /// then the flags.
    pub fn for_file(&self, file: &Path) -> Config {
        let mut config = self.all.clone();
        if let Ok(absolute) = std::path::absolute(file) {
            for (root, paths) in &self.paths {
                // Outside the manifest's directory, none of its patterns
                // apply.
                let Ok(relative) = absolute.strip_prefix(root) else {
                    continue;
                };
                for (glob, levels) in paths {
                    if glob.is_match(relative) {
                        // Over earlier patterns. Every name was checked
                        // when the file was read.
                        let _ = levels.apply(&mut config);
                    }
                }
            }
        }
        // A flag is the run's own word, so it wins over a pattern: the run
        // that wants to see everything, or to quiet one rule, says so.
        let _ = self.flags.apply(&mut config);
        config
    }
}

impl Read {
    /// Sets the manifest's `[lint]` in `config`, over the style it extends,
    /// and its `[lint.paths]`, checked.
    fn lint(
        &self,
        run: &Run,
        plan: &Plan,
        config: &mut Config,
    ) -> Result<Vec<(GlobMatcher, Levels)>> {
        let name = &self.name;
        let wrong = |what: String| Error::failed(format!("{name}: {what}"));

        let Lint {
            extends,
            allow,
            warn,
            deny,
            paths,
            rules,
        } = self.table("lint", |package| &package.manifest.lint)?;
        // The style's levels and options, over what came before.
        if let Some(extends) = &extends {
            let (style, lint) = self.style(run, extends, plan)?;
            let wrong = |what: String| Error::failed(format!("{style}: {what}"));
            if lint.extends.is_some() {
                return Err(wrong(format!(
                    "{} extends {}, which extends another; a style extends none",
                    mark::path(name),
                    mark::code(extends)
                )));
            }
            if !lint.paths.is_empty() {
                return Err(wrong(format!(
                    "{} would be relative to the style, so a style sets none",
                    mark::code("[lint.paths]")
                )));
            }
            let Lint {
                allow, warn, deny, ..
            } = lint;
            Levels { allow, warn, deny }
                .apply(config)
                .map_err(|err| wrong(err.to_string()))?;
            set_options(&lint.rules, config).map_err(wrong)?;
        }
        // The project's levels and options, over the style's.
        Levels { allow, warn, deny }
            .apply(config)
            .map_err(|err| wrong(err.to_string()))?;
        set_options(&rules, config).map_err(wrong)?;

        let mut matchers = Vec::new();
        for (pattern, levels) in paths {
            let glob = GlobBuilder::new(&pattern)
                .literal_separator(true)
                .build()
                .map_err(|err| wrong(format!("{}: {err}", mark::code(&pattern))))?;
            let levels: Levels = levels
                .try_into()
                .map_err(|err| wrong(format!("{}: {err}", mark::code(&pattern))))?;
            // Checked now, rather than on the first file it matches.
            levels
                .apply(&mut Config::default())
                .map_err(|err| wrong(format!("{}: {err}", mark::code(&pattern))))?;
            matchers.push((glob.compile_matcher(), levels));
        }
        Ok(matchers)
    }
}

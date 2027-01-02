//! How the root builds a top with a simulator: which simulator, and the
//! profiles a build chooses from.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::{self, Deserializer};
use usage_rs::ValueEnum;

/// The simulator a build drives, `[build] simulator`, or `--sim` in its
/// place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Simulator {
    /// Verilator 5 or later
    #[default]
    Verilator,
    /// astli's own, which comes with it (preview)
    Astli,
}

impl Simulator {
    /// As the manifest writes it.
    pub fn name(self) -> &'static str {
        match self {
            Simulator::Verilator => "verilator",
            Simulator::Astli => "astli",
        }
    }
}

/// What a build under one profile asks of the simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Whether the simulation can write waveforms.
    pub trace: bool,
    /// Whether assertions are checked.
    pub assert: bool,
    /// The threads the simulation runs on.
    pub threads: NonZeroU32,
    /// Each simulator's own table, `[profile.NAME.<simulator>]`, where a
    /// manifest writes one.
    pub tools: BTreeMap<Simulator, Tool>,
}

/// A `[profile.NAME.<simulator>]` table, and where it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// The simulator's own flags, `args`, passed after every flag astli
    /// passes.
    pub args: Vec<String>,
    /// What every run of a top the simulator built gets, `run-args`,
    /// before the run's own.
    pub run_args: Vec<String>,
    /// The directory of the manifest that wrote the table, which the
    /// simulator runs in, so that a path in `args` is read from there.
    pub dir: PathBuf,
}

impl Profile {
    /// What a build gets without `--release`: one thread, which a small
    /// model runs fastest on. Nothing is traced, since a waveform is for a
    /// debugging session, not the loop of editing and running again, and
    /// tracing slows every compile and run.
    pub fn dev() -> Profile {
        Profile {
            trace: false,
            assert: true,
            threads: NonZeroU32::MIN,
            tools: BTreeMap::new(),
        }
    }

    /// What a regression or a long simulation is built with: fast to run.
    /// A large model simulates over twice as fast on four threads, which
    /// cost a tenth more to compile. Assertions stay, since they are what a
    /// regression checks.
    pub fn release() -> Profile {
        Profile {
            threads: NonZeroU32::new(4).expect("4 is not zero"),
            ..Profile::dev()
        }
    }

    /// The flags the profile gives `simulator`, none if it gives it none.
    pub fn args_for(&self, simulator: Simulator) -> &[String] {
        self.tools.get(&simulator).map_or(&[], |it| &it.args)
    }

    /// What the profile gives every run of a top `simulator` built.
    pub fn run_args_for(&self, simulator: Simulator) -> &[String] {
        self.tools.get(&simulator).map_or(&[], |it| &it.run_args)
    }

    /// The directory `simulator` runs in, that of the manifest that wrote
    /// its table, if one did.
    pub fn dir_for(&self, simulator: Simulator) -> Option<&Path> {
        self.tools.get(&simulator).map(|it| it.dir.as_path())
    }
}

/// The profiles a build chooses from, as a manifest's `[profile]` writes
/// them. What it does not write is a profile's default, or, read
/// [`over`](Profiles::over) another manifest's, that one's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profiles {
    pub dev: WrittenProfile,
    pub release: WrittenProfile,
}

impl Profiles {
    /// These profiles written over `under`'s: each knob these write, and
    /// each simulator's table whole, so that a table's paths stay relative
    /// to the one manifest that wrote it.
    pub fn over(&self, under: &Profiles) -> Profiles {
        Profiles {
            dev: self.dev.over(&under.dev),
            release: self.release.over(&under.release),
        }
    }

    /// The `dev` profile, its default where nothing is written.
    pub fn dev(&self) -> Profile {
        self.dev.on(Profile::dev())
    }

    /// The `release` profile, its default where nothing is written.
    pub fn release(&self) -> Profile {
        self.release.on(Profile::release())
    }
}

/// A `[profile.NAME]` table: only what it writes, so that the rest is
/// another manifest's, or the profile's default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WrittenProfile {
    pub trace: Option<bool>,
    pub assert: Option<bool>,
    pub threads: Option<NonZeroU32>,
    pub tools: BTreeMap<Simulator, Tool>,
}

impl WrittenProfile {
    fn over(&self, under: &WrittenProfile) -> WrittenProfile {
        let mut tools = under.tools.clone();
        tools.extend(self.tools.clone());
        WrittenProfile {
            trace: self.trace.or(under.trace),
            assert: self.assert.or(under.assert),
            threads: self.threads.or(under.threads),
            tools,
        }
    }

    fn on(&self, default: Profile) -> Profile {
        Profile {
            trace: self.trace.unwrap_or(default.trace),
            assert: self.assert.unwrap_or(default.assert),
            threads: self.threads.unwrap_or(default.threads),
            tools: self.tools.clone(),
        }
    }
}

/// The `[test]` table: what applies to every test of the package. Its
/// `features` are the manifest's
/// [`test_features`](crate::Manifest::test_features), since resolving reads
/// them with the rest of the package's features.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tests {
    /// How long one run of a test may take before it is ended and fails,
    /// written in whole seconds; none by default, since no limit fits every
    /// design.
    pub timeout: Option<Duration>,
    /// How many random seeds each test runs under, in place of the one its
    /// name gives; none by default, so that a rerun is the same run.
    pub seeds: Option<NonZeroU32>,
}

/// The `[test]` table, as written.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TestSection {
    #[serde(deserialize_with = "seconds")]
    pub(crate) timeout: Option<Duration>,
    pub(crate) seeds: Option<NonZeroU32>,
    pub(crate) features: Vec<String>,
}

/// A number of seconds, more than none.
pub(crate) fn seconds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Duration>, D::Error> {
    match u64::deserialize(deserializer)? {
        0 => Err(de::Error::invalid_value(
            de::Unexpected::Unsigned(0),
            &"a number of seconds, more than none",
        )),
        seconds => Ok(Some(Duration::from_secs(seconds))),
    }
}

/// The `[build]` table.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct BuildSection {
    pub(crate) simulator: Simulator,
}

/// The `[profile]` table. Only `dev` and `release` are known, so that a
/// misspelt profile is refused rather than never chosen.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ProfileSection {
    dev: WrittenSection,
    release: WrittenSection,
}

impl ProfileSection {
    /// The profiles of the manifest in `dir`.
    pub(crate) fn read(self, dir: &Path) -> Profiles {
        Profiles {
            dev: self.dev.read(dir),
            release: self.release.read(dir),
        }
    }
}

/// A `[profile.NAME]` table, as written.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct WrittenSection {
    trace: Option<bool>,
    assert: Option<bool>,
    threads: Option<NonZeroU32>,
    verilator: Option<Flags>,
    astli: Option<RunFlags>,
}

impl WrittenSection {
    fn read(self, dir: &Path) -> WrittenProfile {
        let verilator = (self.verilator.into_iter())
            .map(|Flags { args, run_args }| (Simulator::Verilator, args, run_args));
        let astli = (self.astli.into_iter())
            .map(|RunFlags { run_args }| (Simulator::Astli, Vec::new(), run_args));
        let tools = (verilator.chain(astli))
            .map(|(simulator, args, run_args)| {
                let dir = dir.to_path_buf();
                let tool = Tool {
                    args,
                    run_args,
                    dir,
                };
                (simulator, tool)
            })
            .collect();
        WrittenProfile {
            trace: self.trace,
            assert: self.assert,
            threads: self.threads,
            tools,
        }
    }
}

/// A `[profile.NAME.<simulator>]` table.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Flags {
    args: Vec<String>,
    run_args: Vec<String>,
}

/// The table of a simulator that takes no flags of its own.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RunFlags {
    run_args: Vec<String>,
}

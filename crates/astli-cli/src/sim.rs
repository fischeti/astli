//! The simulator a build drives, behind one type: each step of a build or a
//! run that differs between simulators is a `match` here, so that another
//! is a variant the compiler points at each of them for. Supervising a
//! simulation once it is built is the same for every one, and is here too.

use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use astli_package::{Profile, Simulator, mark};
use astli_sim::LeftOut;

use crate::cmd::build::Listed;
use crate::cmd::simulate;
use crate::error::{Error, Result};
use crate::render::plural;
use crate::run::Run;
use crate::term;
use crate::verilator::{self, Verilator};

/// The jobs a run's builds share: a pool of tokens, which a build takes one
/// of for its whole length and the simulator's `make` joins for the rest,
/// as a jobserver. A job a finished build frees goes to one still
/// compiling, where a fixed share for each would leave it idle.
pub(crate) struct Jobs {
    client: jobserver::Client,
    count: usize,
}

impl Jobs {
    /// A pool of `jobs`, or of one for each core for 0.
    pub(crate) fn new(jobs: usize) -> Result<Jobs> {
        let count = match jobs {
            0 => std::thread::available_parallelism().map_or(1, |it| it.get()),
            jobs => jobs,
        };
        let client = (jobserver::Client::new(count))
            .map_err(|err| Error::failed(format!("cannot make a pool of jobs: {err}")))?;
        Ok(Jobs { client, count })
    }

    /// How many jobs the pool holds, the most one build can run on.
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// Waits for a job, the one a build runs on without asking, given back
    /// when it is dropped.
    pub(crate) fn take(&self) -> Result<jobserver::Acquired> {
        (self.client.acquire())
            .map_err(|err| Error::failed(format!("cannot take a job from the pool: {err}")))
    }

    /// Has `command`, and the `make` it runs, ask the pool for every job
    /// beyond the first, through `MAKEFLAGS`.
    pub(crate) fn lend(&self, command: &mut Command) {
        self.client.configure_make(command);
    }
}

/// How long a run goes before it is said to be still running.
pub(crate) const SLOW: Duration = Duration::from_secs(60);

/// What the help and the run say of astli's own simulator.
const PREVIEW: &str = "astli's own simulator is a preview: what it runs, and what it \
                       writes, may change in any release";

/// A simulator found on this machine.
#[derive(Clone)]
pub(crate) enum Backend {
    Verilator(Verilator),
    /// astli's own, which this program holds.
    Astli,
}

/// A top that is built: how a run of it is started.
pub(crate) struct Simulation {
    executable: PathBuf,
    /// What the executable is given before the arguments of the run.
    args: Vec<OsString>,
    /// Where it was built, which holds what its runs write too.
    pub(crate) dir: PathBuf,
    /// What of the top is not run.
    left_out: LeftOut,
}

impl Simulation {
    /// What a run is shown to start.
    pub(crate) fn shown(&self) -> &Path {
        match self.args.is_empty() {
            true => &self.executable,
            false => &self.dir,
        }
    }

    /// Whether its executable is there.
    pub(crate) fn is_there(&self) -> bool {
        self.executable.is_file()
    }

    /// Runs it with `args` where astli runs, and waits until it ends.
    pub(crate) fn run(&self, args: &[OsString]) -> Result<ExitStatus> {
        (self.command(args).status()).map_err(|err| Error::io(&self.executable, err))
    }

    /// The command that runs it with `args`.
    fn command(&self, args: &[OsString]) -> Command {
        let mut command = Command::new(&self.executable);
        command.args(&self.args).args(args);
        command
    }

    /// Warns of what of the top `name` is not run.
    pub(crate) fn warn(&self, name: &str, run: &Run) {
        let LeftOut { assertions, bound } = self.left_out;
        let parts: Vec<String> = [(assertions, "clocked assertion"), (bound, "bound checker")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, what)| plural(count, what))
            .collect();
        if !parts.is_empty() {
            let what = parts.join(" and ");
            term::warning(format!("{} runs without {what}", mark::name(name)))
                .note("astli's own simulator does not run them yet")
                .report(run);
        }
    }
}

impl Backend {
    /// Finds `simulator`, refusing a version too old to build with.
    pub(crate) fn find(simulator: Simulator, run: &Run) -> Result<Backend> {
        match simulator {
            Simulator::Verilator => Verilator::find().map(Backend::Verilator),
            Simulator::Astli => {
                term::note(PREVIEW).report(run);
                Ok(Backend::Astli)
            }
        }
    }

    /// Which simulator this is.
    pub(crate) fn simulator(&self) -> Simulator {
        match self {
            Backend::Verilator(_) => Simulator::Verilator,
            Backend::Astli => Simulator::Astli,
        }
    }

    /// Whether it can write waveforms.
    pub(crate) fn traces(&self) -> bool {
        match self {
            Backend::Verilator(_) => true,
            Backend::Astli => false,
        }
    }

    /// The simulator's name, as its makers write it.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Backend::Verilator(_) => "Verilator",
            Backend::Astli => "astli",
        }
    }

    /// The simulator's version, as it prints it.
    pub(crate) fn version(&self) -> &str {
        match self {
            Backend::Verilator(verilator) => &verilator.version,
            Backend::Astli => env!("CARGO_PKG_VERSION"),
        }
    }

    /// What the simulator is given to build the top `listed` lists into
    /// `dir`, as `profile` asks: everything that decides what it builds, so
    /// the jobs it builds on are not among them.
    pub(crate) fn args(&self, listed: &Listed, dir: &Path, profile: &Profile) -> Vec<OsString> {
        match self {
            Backend::Verilator(verilator) => {
                let top = &listed.elaborated;
                verilator.args(&list(dir), dir, &top.top.module, &top.settings(), profile)
            }
            // A run reads the list again, so these are its arguments.
            Backend::Astli => {
                let top = &listed.elaborated;
                let mut args: Vec<OsString> = vec!["simulate".into(), "-F".into()];
                args.extend([list(dir).into(), "--top".into(), (&top.top.module).into()]);
                args.extend(settings(listed).map(|it| format!("-G{it}").into()));
                args.extend((!profile.assert).then(|| "--no-assert".into()));
                args.extend([format!("--threads={}", profile.threads).into()]);
                args.push("--".into());
                args
            }
        }
    }

    /// Builds the top `listed` lists into `dir` with `args`, from the
    /// directory `at`, on the jobs of `jobs` the caller holds one of. The
    /// file list is written first, into `dir`, where it is kept.
    pub(crate) fn build(
        &self,
        listed: &Listed,
        dir: &Path,
        args: &[OsString],
        at: &Path,
        jobs: &Jobs,
        run: &Run,
    ) -> Result {
        let list = list(dir);
        match self {
            Backend::Verilator(verilator) => {
                // Before anything of this build is written, which would be
                // newest.
                verilator::after_last_build(dir);
                std::fs::write(&list, &listed.text).map_err(|err| Error::io(&list, err))?;
                verilator.build(args, dir, at, &listed.elaborated.top.name, jobs)
            }
            // Machine code is made as fast as it would be read, so none is
            // kept: a build only finds what cannot be run.
            Backend::Astli => {
                std::fs::write(&list, &listed.text).map_err(|err| Error::io(&list, err))?;
                let std = simulate::std(&list);
                std::fs::write(&std, astli_sim::STD).map_err(|err| Error::io(&std, err))?;
                let params: Vec<String> = settings(listed).collect();
                let top = &listed.elaborated.top;
                let LeftOut { assertions, bound } =
                    simulate::check(&list, &top.module, &params, run)?;
                let file = dir.join(LEFT_OUT);
                std::fs::write(&file, format!("{assertions} {bound}\n"))
                    .map_err(|err| Error::io(&file, err))
            }
        }
    }

    /// How a run of the module `top` is started, which was built into `dir`
    /// with `args`.
    pub(crate) fn built(&self, dir: PathBuf, top: &str, args: Vec<OsString>) -> Result<Simulation> {
        let (executable, args, left_out) = match self {
            Backend::Verilator(_) => (
                verilator::executable(&dir, top),
                Vec::new(),
                LeftOut::default(),
            ),
            Backend::Astli => {
                let this = std::env::current_exe()
                    .map_err(|err| Error::failed(format!("cannot find astli itself: {err}")))?;
                let counts = std::fs::read_to_string(dir.join(LEFT_OUT)).unwrap_or_default();
                let mut counts = counts.split_whitespace().map(|it| it.parse().unwrap_or(0));
                let left_out = LeftOut {
                    assertions: counts.next().unwrap_or(0),
                    bound: counts.next().unwrap_or(0),
                };
                (this, args, left_out)
            }
        };
        Ok(Simulation {
            executable,
            args,
            dir,
            left_out,
        })
    }

    /// What a run of a test of the package rooted at `root` is given first,
    /// to run under `seed`: where its package is, and the seed.
    pub(crate) fn run_args(&self, root: &Path, seed: u32) -> Vec<OsString> {
        let root = OsString::from(format!("+astli_root={}", root.display()));
        match self {
            Backend::Verilator(_) => vec![root, format!("+verilator+seed+{seed}").into()],
            Backend::Astli => vec![root, format!("{}{seed}", simulate::SEED).into()],
        }
    }

    /// The largest seed a run takes: one less than a power of two, so that
    /// a seed drawn from a hash is masked to it.
    pub(crate) fn max_seed(&self) -> u32 {
        match self {
            Backend::Verilator(_) => verilator::MAX_SEED,
            // It takes any, but a test then has the same seed in both.
            Backend::Astli => verilator::MAX_SEED,
        }
    }
}

/// The file in the directory of a build by astli that says how much of the top
/// is not run.
const LEFT_OUT: &str = "left-out";

/// The parameters that the top `listed` lists is built with, as `NAME=VALUE`.
fn settings(listed: &Listed) -> impl Iterator<Item = String> {
    (listed.elaborated.settings().into_iter()).map(|(name, value)| format!("{name}={value}"))
}

/// Where a build into `dir` keeps the file list it reads.
fn list(dir: &Path) -> PathBuf {
    dir.join("files.f")
}

/// How a run ended.
pub(crate) enum Ended {
    Status(ExitStatus),
    /// It ran for so long and was killed.
    TimedOut(Duration),
}

/// Runs `simulation` in `dir`, emptied first, with its output in `log`,
/// given `args`, and killed past `timeout`; `slow` is called once it has run
/// for longer than [`SLOW`].
pub(crate) fn simulated(
    simulation: &Simulation,
    dir: &Path,
    log: &Path,
    args: &[OsString],
    timeout: Option<Duration>,
    slow: impl Fn(),
) -> Result<Ended> {
    match std::fs::remove_dir_all(dir) {
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(Error::io(dir, err)),
        _ => {}
    }
    std::fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
    let file = File::create(log).map_err(|err| Error::io(log, err))?;
    let copy = file.try_clone().map_err(|err| Error::io(log, err))?;
    let executable = &simulation.executable;
    let mut child = (simulation.command(args))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(copy)
        .stderr(file)
        .spawn()
        .map_err(|err| Error::io(executable, err))?;
    let started = Instant::now();
    let mut told = false;
    loop {
        if let Some(status) = child.try_wait().map_err(|err| Error::io(executable, err))? {
            return Ok(Ended::Status(status));
        }
        let elapsed = started.elapsed();
        if let Some(timeout) = timeout.filter(|it| elapsed >= *it) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Ended::TimedOut(timeout));
        }
        if !told && elapsed >= SLOW {
            told = true;
            slow();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Why a simulation that ended with `status` failed.
pub(crate) fn ended_by(status: ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("the simulation exited with status {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("the simulation was ended by signal {signal}");
        }
    }
    format!("the simulation ended without a status: {status}")
}

/// How a run ends whose simulation a signal ended: with the status a shell
/// gives it, 128 and the signal, and only a note, since Verilator before
/// 5.040 ends a `$fatal` or a `$stop` by aborting, after saying why.
#[cfg(unix)]
pub(crate) fn signalled(run: &Run, status: ExitStatus) -> Error {
    use std::os::unix::process::ExitStatusExt;

    let signal = status.signal().unwrap_or(0);
    term::note(format!("the simulation was ended by signal {signal}")).report(run);
    Error::Exited(u8::try_from(128 + signal).unwrap_or(u8::MAX))
}

/// Every process on Windows ends with a status.
#[cfg(not(unix))]
pub(crate) fn signalled(_: &Run, status: ExitStatus) -> Error {
    Error::failed(format!("the simulation ended without a status: {status}"))
}

/// Writes a run's output to stdout, where a simulation's goes, in one
/// piece, so that runs in parallel do not interleave.
pub(crate) fn shown_output(output: &[u8]) {
    term::suspend(|| {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(output);
        // What follows, a status or the steps drawn again, starts a line.
        if output.last().is_some_and(|last| *last != b'\n') {
            let _ = stdout.write_all(b"\n");
        }
        let _ = stdout.flush();
    });
}

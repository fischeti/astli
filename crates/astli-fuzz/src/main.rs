//! Fuzzes astli, or shrinks one failing file.
//!
//! ```text
//! cargo run --release -p astli-fuzz -- random SECONDS [SEED]
//! cargo run --release -p astli-fuzz -- files
//! cargo run --release -p astli-fuzz -- shrink FILE
//! ```
//!
//! `random` makes inputs until its time is up, and `files` takes those that
//! `scripts/fetch-corpus.sh` fetched, as they are. Each failure is shrunk and
//! printed, and the run then ends with a failure. `random` only counts one
//! that is in `known/`, and `files` reports it too, as that is code people
//! wrote.
//!
//! Each thread's input is in `target/fuzz/` while it runs. So one that
//! overflows the stack, which ends the run, is still there, and so is one that
//! never ends, whose thread is given up.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use astli_fuzz::generate::from_files;
use astli_fuzz::{check, known, shrink};
use astli_testing::corpus::listed;

/// How long an input may take. The largest file, of 4 MB, needs a fifth.
const PATIENCE: Duration = Duration::from_secs(60);

/// How long is spent on making one failure smaller.
const SHRINKING: Duration = Duration::from_secs(20);

/// The largest file inputs are made from: a longer one takes the time of many
/// and is no likelier to fail.
const LARGE: usize = 20_000;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["random", seconds] => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            random(seconds, now.expect("it is past 1970").as_secs())
        }
        ["random", seconds, seed] => random(seconds, seed.parse().expect("a number")),
        ["files"] => {
            let files = fetched();
            run(&HashSet::new(), |at| {
                let path = files.get(at as usize)?;
                // One that is not UTF-8 is not astli's to read.
                Some(std::fs::read_to_string(path).unwrap_or_default())
            })
        }
        ["shrink", file] => {
            let text = std::fs::read_to_string(file).expect("a readable file");
            match alone(|| check(&text)) {
                Ok(()) => println!("nothing is wrong with it"),
                Err(failure) => println!("{}", report(&failure.what, &text)),
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: astli-fuzz random SECONDS [SEED] | files | shrink FILE");
            ExitCode::from(2)
        }
    }
}

fn random(seconds: &str, seed: u64) -> ! {
    // The cases of the crates' own tests are small and dense in constructs, so
    // each counts for as many as make half of what is picked.
    let mut files = read(fetched());
    let cases = read(listed(&root().join("crates"), &["sv"]));
    for _ in 0..(files.len() / cases.len()).max(1) {
        files.extend_from_slice(&cases);
    }
    println!("seed {seed}");
    let end = Instant::now() + Duration::from_secs(seconds.parse().expect("a number"));
    let known = alone(known).into_iter().filter_map(|(_, what)| what);
    run(&known.collect(), |at| {
        let seed = seed.wrapping_mul(1 << 32).wrapping_add(at);
        (Instant::now() < end).then(|| from_files(&files, seed))
    })
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every source and header `scripts/fetch-corpus.sh` fetched.
fn fetched() -> Vec<PathBuf> {
    (["corpus", "rtl-bench", "sv-tests"].iter())
        .flat_map(|dir| listed(&root().join(dir), &["sv", "svh", "v", "vh"]))
        .collect()
}

/// The text of each of `paths` that inputs are made from.
fn read(paths: Vec<PathBuf>) -> Vec<String> {
    (paths.iter())
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter(|text| !text.is_empty() && text.len() < LARGE)
        .collect()
}

/// Runs `job` on a thread that is a pool of its own, so that all it does in
/// parallel stays there: a panic is then in the thread that catches it.
fn alone<T: Send>(job: impl FnOnce() -> T + Send) -> T {
    (rayon::ThreadPoolBuilder::new().num_threads(1).build())
        .expect("a thread")
        .install(job)
}

/// Checks each input that `make` makes of 0, 1 and so on, until it makes none,
/// says which failed other than in the ways `known`, and exits.
fn run(known: &HashSet<String>, make: impl Fn(u64) -> Option<String> + Sync) -> ! {
    let running = root().join("target/fuzz");
    let _ = std::fs::remove_dir_all(&running);
    std::fs::create_dir_all(&running).expect("a directory to write to");

    let next = AtomicU64::new(0);
    // The smallest input that failed each way, and how many did.
    let found: Mutex<BTreeMap<String, (String, u64)>> = Mutex::default();
    let work = |input: &Path, since: &Mutex<Option<Instant>>| {
        while let Some(text) = make(next.fetch_add(1, Relaxed)) {
            std::fs::write(input, &text).expect("a written input");
            *since.lock().unwrap() = Some(Instant::now());
            if let Err(failure) = check(&text) {
                let mut found = found.lock().unwrap();
                let of = found.entry(failure.what);
                let (smallest, count) = of.or_insert_with(|| (text.clone(), 0));
                *count += 1;
                if text.len() < smallest.len() {
                    *smallest = text;
                }
            }
            *since.lock().unwrap() = None;
        }
        // There is none if the others took all.
        let _ = std::fs::remove_file(input);
    };
    let threads = std::thread::available_parallelism().map_or(4, |it| it.get());
    // Since when each thread is at its input.
    let since: Vec<Mutex<Option<Instant>>> = (0..threads).map(|_| Mutex::default()).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (since.iter().enumerate())
            .map(|(at, since)| {
                let input = running.join(format!("{at}.sv"));
                scope.spawn(move || alone(|| work(&input, since)))
            })
            .collect();
        let slow = |since: &Mutex<Option<Instant>>| {
            (since.lock().unwrap()).is_some_and(|since| since.elapsed() > PATIENCE)
        };
        while (workers.iter().zip(&since)).any(|(it, since)| !it.is_finished() && !slow(since)) {
            std::thread::sleep(Duration::from_millis(100));
        }
        for worker in workers.into_iter().filter(|it| it.is_finished()) {
            worker.join().expect("a thread ends with no input left");
        }
        println!("{} inputs", next.load(Relaxed) - threads as u64);
        let failed = reported(found.lock().unwrap().clone(), known);
        let mut endless = false;
        for at in (0..threads).filter(|&at| slow(&since[at])) {
            endless = true;
            println!("\ntarget/fuzz/{at}.sv takes more than {PATIENCE:?}");
        }
        // Not a return, which would wait for the threads given up.
        std::process::exit(i32::from(failed || endless))
    })
}

/// Reports each of `found` that is not `known`, and whether there is one.
fn reported(found: BTreeMap<String, (String, u64)>, known: &HashSet<String>) -> bool {
    let (known, new): (Vec<_>, Vec<_>) =
        (found.into_iter()).partition(|(what, _)| known.contains(what));
    for (what, (_, count)) in known {
        println!("{count} times, known: {what}");
    }
    std::thread::scope(|scope| {
        let reports: Vec<_> = (new.iter())
            .map(|(what, (text, count))| (count, scope.spawn(|| report(what, text))))
            .collect();
        for (count, report) in reports {
            println!("\n{count} times: {}", report.join().expect("a report"));
        }
    });
    !new.is_empty()
}

/// What went wrong, the smallest part of `text` it does with, and how it
/// shows there.
fn report(what: &str, text: &str) -> String {
    let fails = |text: &str| check(text).is_err_and(|it| it.what == what);
    let smaller = alone(|| shrink(text, Instant::now() + SHRINKING, fails));
    let detail = alone(|| check(&smaller)).map_or_else(|it| it.detail, |()| String::new());
    format!("{what}\n----\n{smaller}\n----\n{detail}")
}

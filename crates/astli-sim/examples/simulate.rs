//! Runs the design of a filelist, and says how long it took to start and how
//! fast it runs: with random inputs, or a program that is loaded through the
//! ports that the benches of `scripts/sim-bench/` have.
//!
//! ```text
//! cargo run --release -p astli-sim --example simulate -- \
//!     <filelist> <top> <clock> [--cycles N | --program FILE] [--runs N] \
//!     [--c DIR] [--no-pgo] [--threads N]
//! ```
//!
//! With `--runs` it does all of it so many times, one after another, and with
//! `--threads` on at most so many threads. With `--c` it then does it once more
//! as C, compiled in that directory. A long run is recorded for a while and
//! compiled again by that, and so is the C, but not with `--no-pgo`.
//!
//! Without a clock `top` is a testbench, which runs until it ends:
//!
//! ```text
//! cargo run --release -p astli-sim --example simulate -- \
//!     <filelist> <testbench> [--seed N] [--until SECONDS]
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use astli_ir::Modules;
use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Bits, Built, Design, Elaboration, FileId, lower};
use astli_sim::{End, LeftOut, Simulator, Testbench};
use astli_text::{Origins, Span};
use rayon::prelude::*;

/// How many cycles are recorded for the C. CVA6 and CV32E40P run `CoreMark` as
/// fast after them as after all of it.
const RECORDED: u32 = 50_000;

/// For how many cycles a design with random inputs is in reset.
const RESET: u32 = 20;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.len();
    args.retain(|it| it != "--no-pgo");
    let is_profiled = args.len() == all;
    let mut option = |name: &str| {
        let at = args.iter().position(|it| it == name)?;
        Some(
            args.drain(at..at + 2)
                .nth(1)
                .expect("an option has a value"),
        )
    };
    let mut number =
        |name: &str, or: u32| option(name).map_or(or, |it| it.parse().expect("a number"));
    let cycles = number("--cycles", 10_000);
    let runs = number("--runs", 1);
    let threads = number("--threads", 1) as usize;
    let program = option("--program").map(|it| std::fs::read(it).expect("the program is there"));
    let through_c = option("--c").map(PathBuf::from);
    let seed = option("--seed").map_or(0, |it| it.parse().expect("a number"));
    let until = option("--until").map(|it| it.parse().expect("a number"));
    let (filelist, top, clock) = match &args[..] {
        [filelist, top] => (filelist, top, None),
        [filelist, top, clock] => (filelist, top, Some(clock)),
        _ => {
            eprintln!(
                "usage: simulate <filelist> <top> <clock> \
             [--cycles N | --program FILE] [--runs N] [--c DIR] [--no-pgo]\n\
             or:    simulate <filelist> <testbench> [--seed N] [--until SECONDS]"
            );
            return ExitCode::FAILURE;
        }
    };

    let begun = Instant::now();
    let (elaboration, origins) = read(Path::new(filelist));
    let Some(body) = elaboration.top(top) else {
        eprintln!("no file declares `{top}`");
        return ExitCode::FAILURE;
    };
    let built = Built::new(&elaboration, &[body]);
    let modules = Modules::new(&elaboration, &built);
    let id = modules.of_body(body).expect("a top is a module");
    let lowered = modules.each(|module| module);
    let place = |file: FileId, span: Span| {
        let origins = &origins[file.index()];
        let span = origins.reported_at(span);
        let line = origins.line_col(span.src_id, span.start).line;
        let path = origins.path(span.src_id).unwrap_or(Path::new("?"));
        format!("{}:{line}", path.display())
    };
    let Some(clock) = clock else {
        let bench = match Testbench::new(&elaboration, &modules, &lowered, id, seed) {
            Ok(bench) => bench,
            Err(refused) => {
                for refused in refused {
                    let at = refused.source.map(|it| place(it.file, it.span));
                    eprintln!("{}: {refused}", at.unwrap_or_default());
                }
                return ExitCode::FAILURE;
            }
        };
        println!("ready after {:.2} s", begun.elapsed().as_secs_f64());
        let LeftOut { assertions, bound } = bench.left_out();
        if assertions + bound > 0 {
            println!("left out: {assertions} clocked assertions, {bound} bound instances");
        }
        let begun = Instant::now();
        let verdict = (bench.run(until, &mut std::io::stdout())).expect("stdout is there");
        if let End::Failed { why, file, span } = &verdict.end {
            eprintln!("{}: {why}", place(*file, *span));
        }
        println!(
            "{:?} at {:e} s with {} errors, ran for {:.2} s",
            verdict.end,
            verdict.time,
            verdict.errors,
            begun.elapsed().as_secs_f64()
        );
        return match verdict.is_good() {
            true => ExitCode::SUCCESS,
            false => ExitCode::FAILURE,
        };
    };
    let mut simulator = match Simulator::new(&lowered, id, Some(clock)) {
        Ok(simulator) => simulator,
        Err(refused) => {
            for refused in refused {
                eprintln!("{refused}");
            }
            return ExitCode::FAILURE;
        }
    };
    println!("ready after {:.2} s", begun.elapsed().as_secs_f64());

    let run = |simulator: &mut Simulator, most: u32| {
        simulator.start(0);
        match &program {
            Some(program) => run_program(simulator, program, most),
            None => run_random(simulator, cycles.min(most)),
        }
    };
    simulator.profile(is_profiled);
    simulator.threads(threads);
    for _ in 0..runs {
        run(&mut simulator, u32::MAX);
    }
    if let Some(dir) = through_c {
        if is_profiled {
            simulator.record();
            run(&mut simulator, RECORDED);
        }
        let begun = Instant::now();
        if let Err(error) = simulator.optimize(Some(&dir)) {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
        println!("compiled in {:.2} s", begun.elapsed().as_secs_f64());
        run(&mut simulator, u32::MAX);
    }
    ExitCode::SUCCESS
}

fn run_random(simulator: &mut Simulator, cycles: u32) {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let ports = simulator.ports().to_vec();
    let begun = Instant::now();
    for cycle in 0..cycles {
        for (at, port) in ports.iter().enumerate().filter(|(_, it)| it.input) {
            if port.width == 1 && port.name.contains("rst") {
                let is_high = port.name.contains('n') == (cycle >= RESET);
                simulator.set(at, &Bits::from_u64(1, false, is_high.into()));
                continue;
            }
            let words: Vec<u64> = (0..port.width).step_by(64).map(|_| next()).collect();
            simulator.set(at, &Bits::from_words(port.width, &words));
        }
        simulator.clock();
    }
    let speed = f64::from(cycles) / begun.elapsed().as_secs_f64() / 1e3;
    println!("{cycles} cycles, {speed:.1} kHz");
}

/// Loads a program, 64 bits a cycle, and lets go of the reset until the
/// program says it is done, or for `most` cycles.
fn run_program(simulator: &mut Simulator, program: &[u8], most: u32) {
    let port = |name: &str| {
        let mut ports = simulator.ports().iter();
        (ports.position(|it| it.name == name)).expect("a bench has this port")
    };
    let [reset, enable, address, data] =
        ["rst_ni", "load_en_i", "load_addr_i", "load_data_i"].map(port);
    let [done, sum] = ["done_o", "sum_o"].map(port);
    let set = |simulator: &mut Simulator, port: usize, value: u64| {
        let width = simulator.ports()[port].width;
        simulator.set(port, &Bits::from_u64(width, false, value));
    };
    set(simulator, reset, 0);
    simulator.clock();
    set(simulator, enable, 1);
    for (at, bytes) in program.chunks(8).enumerate() {
        let mut word = [0; 8];
        word[..bytes.len()].copy_from_slice(bytes);
        set(simulator, address, at as u64 * 8);
        set(simulator, data, u64::from_le_bytes(word));
        simulator.clock();
    }
    set(simulator, enable, 0);
    simulator.clock();
    set(simulator, reset, 1);
    let begun = Instant::now();
    let mut cycles = 0;
    while cycles < most && simulator.words(done) == [0] {
        simulator.clock();
        cycles += 1;
    }
    let speed = f64::from(cycles) / begun.elapsed().as_secs_f64() / 1e3;
    let sum = simulator.words(sum)[0];
    println!("{cycles} cycles, sum {sum:08x}, {speed:.1} kHz");
}

/// The design of a filelist: files, `+incdir+` and `+define+`, a line each,
/// and where the text of each file comes from.
fn read(filelist: &Path) -> (Elaboration, Vec<Origins>) {
    let dir = filelist.parent().expect("a file is in a directory");
    let text = std::fs::read_to_string(filelist).expect("the filelist is there");
    let (mut build, mut files) = (Build::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if let Some(path) = line.strip_prefix("+incdir+") {
            build = build.include_dir(dir.join(path));
        } else if let Some(define) = line.strip_prefix("+define+") {
            let (name, body) = define.split_once('=').unwrap_or((define, "1"));
            build = build.define(name, body);
        } else if !line.is_empty() {
            files.push(dir.join(line));
        }
    }
    let files = files.iter().map(|it| Some(&**it)).chain([None]);
    let hirs = (files.collect::<Vec<Option<&Path>>>().into_par_iter()).map(|path| {
        let mut session = Session::new().building(build.clone());
        let file = match path {
            Some(path) => session.open(path).expect("a file of the filelist is there"),
            None => session.add("std.sv", astli_sim::STD.into()),
        };
        let expanded = session.expand(file);
        let hir = Arc::new(lower(&parse_expanded(&session, &expanded.tokens)));
        (hir, session.into_origins())
    });
    let (hirs, origins) = hirs.unzip::<_, _, Vec<_>, Vec<_>>();
    (Elaboration::new(Arc::new(Design::new(hirs))), origins)
}

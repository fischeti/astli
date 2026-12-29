//! Runs the design of a filelist with random inputs, and says how long it
//! took to start and how fast it runs.
//!
//! ```text
//! cargo run --release -p astli-sim --example simulate -- <filelist> <top> <clock> [cycles]
//! ```

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use astli_ir::Modules;
use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Bits, Built, Design, Elaboration, lower};
use astli_sim::Simulator;
use rayon::prelude::*;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [filelist, top, clock, cycles @ ..] = &args[..] else {
        eprintln!("usage: simulate <filelist> <top> <clock> [cycles]");
        return ExitCode::FAILURE;
    };
    let cycles = cycles
        .first()
        .map_or(10_000, |it| it.parse().expect("a number"));

    let begun = Instant::now();
    let elaboration = read(Path::new(filelist));
    let Some(body) = elaboration.top(top) else {
        eprintln!("no file declares `{top}`");
        return ExitCode::FAILURE;
    };
    let built = Built::new(&elaboration, &[body]);
    let modules = Modules::new(&elaboration, &built);
    let id = modules.of_body(body).expect("a top is a module");
    let lowered = modules.each(|module| module);
    let read = begun.elapsed();
    let mut simulator = match Simulator::new(&lowered, id, Some(clock)) {
        Ok(simulator) => simulator,
        Err(refused) => {
            for refused in refused {
                eprintln!("{refused}");
            }
            return ExitCode::FAILURE;
        }
    };
    println!("read in {read:.2?}, ready after {:.2?}", begun.elapsed());

    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let ports = simulator.ports().to_vec();
    let begun = Instant::now();
    for _ in 0..cycles {
        for (at, port) in ports.iter().enumerate().filter(|(_, it)| it.input) {
            let words: Vec<u64> = (0..port.width).step_by(64).map(|_| next()).collect();
            simulator.set(at, &Bits::from_words(port.width, &words));
        }
        simulator.clock();
    }
    let took = begun.elapsed();
    let speed = f64::from(cycles) / took.as_secs_f64() / 1e3;
    println!("{cycles} cycles in {took:.2?}, {speed:.1} kHz");
    ExitCode::SUCCESS
}

/// The design of a filelist: files, `+incdir+` and `+define+`, a line each.
fn read(filelist: &Path) -> Elaboration {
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
    let hirs = files.par_iter().map(|path| {
        let mut session = Session::new().building(build.clone());
        let file = session.open(path).expect("a file of the filelist is there");
        let expanded = session.expand(file);
        Arc::new(lower(&parse_expanded(&session, &expanded.tokens)))
    });
    Elaboration::new(Arc::new(Design::new(hirs.collect())))
}

//! Holds the simulator to Verilator: both run a module on the same random
//! inputs, and what its outputs hold in each cycle is compared.
//!
//! Verilator reads the module as [`Printer`] writes it, which the tests of
//! `astli-ir` hold to its source. What the source does not define is printed
//! as `x`, and each run of either gives it other values. Every register is
//! 0 at first in some runs, 1 in others and anything in the rest. A bit that
//! is not the same in all runs of one of them depends on one of these, and is
//! not compared. One that differs is run many times more before it counts, as
//! a bit may seldom depend on an `x`.

use std::fmt::Write;
use std::path::Path;
use std::process::Command;

use astli_ir::{Direction, Module, NodeKind, Of, Printer};
use astli_preproc::Build;
use astli_sema::{Bit, Bits};
use astli_sim::Simulator;
use astli_testing::benchmarks::variants;
use astli_testing::{Fixture, snapshots};

use crate::{Case, Random};

const CYCLES: usize = 400;
/// The cycles in which a run goes on with other code.
const RECORDS: usize = 61;
const OPTIMIZES: usize = 250;
const THROUGH_C: usize = 333;
/// How many runs of the simulator and of the model are compared, and how many
/// of the model a difference has to outlast.
const OWN_RUNS: u64 = 8;
const RUNS: usize = 12;
const CONFIRM: usize = 192;

/// The most a module compared may compute with everything below it, in words
/// of 64 bits, so that a design takes no hours. The top may be larger, as only
/// there does all of it run together, but Verilator needs 8 GB for RedMulE's.
const LARGE: u64 = 5_000;
const LARGE_TOP: u64 = 1_000_000;
/// And to be compiled as C too.
const LARGE_C: u64 = 100_000;

/// A module that both run.
struct Bench {
    /// Its number, which starts each line the model prints of it.
    at: usize,
    path: String,
    /// What the outputs hold in each cycle of each run of the simulator, as
    /// [`digits`] of all of them side by side.
    given: Vec<Vec<Vec<u8>>>,
    /// How many bits that is.
    width: u32,
}

/// The simulator of `module`, and its clock if all of its registers load at
/// that one's rising edge.
fn simulated(modules: &[Module], module: &Module) -> Result<(Simulator, Option<String>), String> {
    let new = |clock: Option<&str>| {
        let made = Simulator::new(modules, module.id, clock);
        made.map_err(|refused| refused[0].to_string())
    };
    if holds_state(modules, module) {
        for port in &module.ports {
            let signal = &module[port.signal];
            let is_one = port.direction == Direction::Input && signal.width() == Some(1);
            if is_one && is_clock(&signal.name) {
                let simulator = new(Some(&signal.name))?;
                if simulator.by_cycles() {
                    return Ok((simulator, Some(signal.name.to_string())));
                }
            }
        }
    }
    Ok((new(None)?, None))
}

/// By its name.
fn is_clock(port: &str) -> bool {
    let name = port.to_lowercase();
    ["clk", "clock", "ck"].iter().any(|it| name.contains(it))
}

fn holds_state(modules: &[Module], module: &Module) -> bool {
    let is_state = |kind: &NodeKind| matches!(kind, NodeKind::Reg { .. } | NodeKind::Latch { .. });
    (module.nodes.iter()).any(|it| is_state(&it.kind))
        || module.instances.iter().any(|instance| match instance.of {
            Of::Module(id) => holds_state(modules, &modules[id.index()]),
            _ => false,
        })
}

/// What the outputs of `module` hold where `given` are its other inputs, and
/// `clock` is one too, that rises and falls after each of them. All that is
/// there more than once shares its code.
fn looked_at(
    modules: &[Module],
    module: &Module,
    clock: &str,
    given: &[Vec<Bits>],
) -> Vec<Vec<u8>> {
    let mut simulator = Simulator::sharing(modules, module.id, None, 0).expect("it is simulated");
    simulator.fill(Bit::Zero);
    let ports: Vec<_> = simulator.ports().iter().cloned().enumerate().collect();
    let clock_at = ports.iter().position(|(_, it)| it.name == clock);
    let clock_at = clock_at.expect("the clock is a port");
    let others: Vec<_> = ports.into_iter().filter(|it| it.0 != clock_at).collect();
    let outputs: Vec<usize> = (others.iter())
        .filter(|(_, it)| !it.input)
        .map(|it| it.0)
        .collect();
    (given.iter())
        .map(|given| {
            for ((at, port), value) in others.iter().zip(given) {
                if port.input {
                    simulator.set(*at, value);
                }
            }
            let made = joined(&mut simulator, &outputs);
            for level in [1, 0] {
                simulator.set(clock_at, &Bits::from_u64(1, false, level));
                simulator.clock();
            }
            digits(&hex(&made))
        })
        .collect()
}

/// How many words the values of `module` and of what is below it have, those
/// of a module once for each instance.
fn size(modules: &[Module], module: &Module) -> u64 {
    let own = module.values.iter().map(|value| value.width.div_ceil(64));
    let below = module.instances.iter().map(|instance| match instance.of {
        Of::Module(id) => size(modules, &modules[id.index()]),
        _ => 0,
    });
    own.chain(below).sum()
}

fn mark(modules: &[Module], module: &Module, used: &mut [bool]) {
    if std::mem::replace(&mut used[module.id.index()], true) {
        return;
    }
    for instance in &module.instances {
        if let Of::Module(id) = instance.of {
            mark(modules, &modules[id.index()], used);
        }
    }
}

/// The bits of `ports` side by side, the last the most significant.
fn joined(simulator: &mut Simulator, ports: &[usize]) -> Bits {
    let held: Vec<Bits> = ports.iter().rev().map(|&it| simulator.get(it)).collect();
    Bits::concat(&held)
}

fn hex(of: &Bits) -> String {
    let digits = (0..of.width().div_ceil(4)).rev();
    let digit = |at: u32| of.resize(of.width() + 4).slice((at * 4).into(), 4).to_u64();
    digits
        .map(|at| format!("{:x}", digit(at).expect("a known digit")))
        .collect()
}

/// Runs each module of `case`, with everything below it, in both, and gives
/// how many bits were compared, of how many.
fn agrees(name: &str, case: &Case) -> (u64, u64) {
    let graph = case.modules();
    let modules = graph.each(|module| module);
    let printer = Printer::new(&graph);
    let fixture = Fixture::new(&format!("sim-{}", name.replace('/', "-")));
    let mut used = vec![false; modules.len()];
    let mut text = String::new();
    let mut benches = Vec::new();
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for (at, module) in modules.iter().enumerate() {
        let path = graph.path(module.id).to_string();
        let mut below = vec![false; modules.len()];
        mark(&modules, module, &mut below);
        let printed =
            (modules.iter().zip(&below)).all(|(it, &is)| !is || printer.print(it).is_ok());
        let made = match () {
            _ if size(&modules, module) > if at == 0 { LARGE_TOP } else { LARGE } => {
                Err("it is too large".to_string())
            }
            _ if !printed => Err("it is not lowered whole".to_string()),
            _ => simulated(&modules, module),
        };
        let (mut simulator, clock) = match made {
            Ok(made) => made,
            Err(why) => {
                println!("{name}: {path} is not compared: {why}");
                continue;
            }
        };
        let of = |input: bool| -> Vec<usize> {
            let ports = simulator.ports().iter().enumerate();
            let ports = ports.filter(|(_, it)| it.input == input);
            ports.map(|(at, _)| at).collect()
        };
        let (inputs, outputs) = (of(true), of(false));
        if outputs.is_empty() {
            continue;
        }

        // Each keeps its value for a while, some for long: one may be a reset
        // or an enable, and what does not change is not computed again. Where
        // there is no one clock, those there are change after the others do,
        // as what a register loads of an input that changes with its clock is
        // either value.
        let clocks: Vec<bool> = (simulator.ports().iter())
            .map(|it| clock.is_none() && is_clock(&it.name))
            .collect();
        let widths: Vec<u32> = simulator.ports().iter().map(|it| it.width).collect();
        let mut held: Vec<Bits> = widths.iter().map(|&it| random.bits(it)).collect();
        let mut given = Vec::new();
        for cycle in 0..CYCLES {
            for &port in &inputs {
                let mut seldom = [1, 1, 3, 15][(cycle / 50 * 7 + port) % 4];
                if clocks.contains(&true) {
                    if clocks[port] != (cycle % 2 == 1) {
                        continue;
                    }
                    seldom >>= 1;
                }
                if random.next() >> 20 & seldom == seldom {
                    held[port] = random.bits(widths[port]);
                }
            }
            given.push(held.clone());
        }
        // `between` is done in each cycle, once its inputs have changed.
        let run_with = |simulator: &mut Simulator,
                        seed,
                        between: &dyn Fn(&mut Simulator, usize)|
         -> Vec<Vec<u8>> {
            simulator.start(seed);
            match seed {
                0 => simulator.fill(Bit::Zero),
                1 => simulator.fill(Bit::One),
                _ => {}
            }
            (given.iter().enumerate())
                .map(|(cycle, given)| {
                    inputs.iter().for_each(|&it| simulator.set(it, &given[it]));
                    between(simulator, cycle);
                    let made = joined(simulator, &outputs);
                    simulator.clock();
                    digits(&hex(&made))
                })
                .collect()
        };
        let run = |simulator: &mut Simulator, seed| run_with(simulator, seed, &|_, _| {});
        let runs: Vec<_> = (0..OWN_RUNS).map(|it| run(&mut simulator, it)).collect();
        // As if all that is there more than once were large enough to share
        // its code, and as if the clock were an input like others. What is
        // not defined is not the same then.
        if size(&modules, module) <= LARGE_C {
            let shared = Simulator::sharing(&modules, module.id, clock.as_deref(), 0);
            let mut simulator = shared.expect("it is simulated");
            let seeds = [0, OWN_RUNS - 1];
            let [shared, drawn] = seeds.map(|seed| run(&mut simulator, seed));
            simulator.shuffle(3, random.next() | 1);
            let threaded = run(&mut simulator, OWN_RUNS - 1);
            assert!(threaded == drawn, "{name}: {path} differs on threads");
            // It goes on with other code from where it is, in any cycle.
            let dir = fixture.dir(&format!("c_{at}"));
            let changed = run_with(
                &mut simulator,
                OWN_RUNS - 1,
                &|simulator, cycle| match cycle {
                    RECORDS => simulator.record(),
                    OPTIMIZES => simulator.optimize(None).expect("no file is written"),
                    THROUGH_C if cfg!(unix) => {
                        (simulator.optimize(Some(&dir))).expect("C that compiles");
                    }
                    _ => {}
                },
            );
            assert!(changed == drawn, "{name}: {path} differs as its code does");
            if cfg!(unix) {
                // In the other order, as a run leaves nothing to the next.
                for (seed, before) in seeds.into_iter().zip([&shared, &drawn]).rev() {
                    let is_same = run(&mut simulator, seed) == *before;
                    assert!(is_same, "{name}: {path} differs through C, seed {seed}");
                }
            }
            let looked = (clock.as_ref()).map(|it| looked_at(&modules, module, it, &given));
            let is_defined = |cycle: usize, at: usize| {
                let mut of = runs.iter().map(|run| run[cycle][at]);
                let first = of.next();
                of.all(|it| Some(it) == first)
            };
            let others = [("shared", Some(shared)), ("without its clock", looked)];
            for (how, seen) in others {
                for (cycle, seen) in seen.iter().flatten().enumerate() {
                    let same = (0..seen.len())
                        .all(|at| !is_defined(cycle, at) || seen[at] == runs[0][cycle][at]);
                    assert!(same, "{name}: {path} differs {how}, cycle {cycle}");
                }
            }
        }

        // The inputs and the outputs, side by side as `joined` has them.
        let total = |ports: &[usize]| ports.iter().map(|&it| widths[it]).sum::<u32>();
        let (input, output) = (total(&inputs).max(1), total(&outputs));
        let vectors: String = (given.iter())
            .map(|given| {
                let given: Vec<Bits> = inputs.iter().rev().map(|&it| given[it].clone()).collect();
                match given.is_empty() {
                    true => "0\n".to_string(),
                    false => hex(&Bits::concat(&given)) + "\n",
                }
            })
            .collect();
        fixture.file(&format!("inputs_{at}.hex"), &vectors);
        let (mut from, mut to) = (0, 0);
        let mut connections = Vec::new();
        for (port, printed) in module.ports.iter().zip(printer.ports(module.id)) {
            let signal = &module[port.signal];
            if clock.as_deref() == Some(&*signal.name) {
                connections.push(format!(".{printed}(clk)"));
                continue;
            }
            let width = signal.width().expect("it is simulated");
            let (vector, low) = match port.direction {
                Direction::Input => ("in", &mut from),
                _ => ("out", &mut to),
            };
            connections.push(format!(".{printed}({vector}[{low} +: {width}])"));
            *low += width;
        }
        // An older Verilator prints no more than 8192 bits at once.
        let parts: Vec<String> = (0..output.div_ceil(4096))
            .rev()
            .map(|at| format!("out[{}:{}]", output.min((at + 1) * 4096) - 1, at * 4096))
            .collect();
        writeln!(
            text,
            "module bench_{at};
  logic clk = 0;
  logic [{0}:0] in, inputs [{CYCLES}];
  wire [{1}:0] out;
  {2} u_dut ({3});
  initial begin
    $readmemh(\"inputs_{at}.hex\", inputs);
    for (int i = 0; i < {CYCLES}; i++) begin
      in = inputs[i];
      #1 $display(\"={at} {4}\", {5});
      clk = 1;
      #1 clk = 0;
      #1;
    end
  end
endmodule",
            input - 1,
            output - 1,
            printer.name(module.id),
            connections.join(", "),
            "%h".repeat(parts.len()),
            parts.join(", "),
        )
        .unwrap();
        mark(&modules, module, &mut used);
        benches.push(Bench {
            at,
            path,
            given: runs,
            width: output,
        });
    }
    if benches.is_empty() {
        return (0, 0);
    }
    text += "module compare;\n";
    for bench in &benches {
        writeln!(text, "  bench_{0} u_{0} ();", bench.at).unwrap();
    }
    text += "endmodule\n";
    let printed: String = (modules.iter().zip(&used))
        .filter(|&(_, &used)| used)
        .map(|(module, _)| printer.print(module).expect("it printed before").text)
        .collect();
    fixture.file("bench.sv", &text);
    fixture.file("printed.v", &printed);
    build(fixture.path());

    let mut lines = vec![Vec::new(); benches.len()];
    let mut runs = 0;
    loop {
        let more = if runs == 0 { RUNS } else { runs };
        for model in run(fixture.path(), runs + 1..runs + more + 1) {
            for (at, bench) in benches.iter().enumerate() {
                let start = format!("={} ", bench.at);
                let of_run = model.lines().filter_map(|it| it.strip_prefix(&start));
                lines[at].push(of_run.map(str::to_string).collect::<Vec<_>>());
            }
        }
        runs += more;
        let (mut compared, mut all, mut differs) = (0, 0, None);
        for (bench, runs) in benches.iter().zip(&lines) {
            for cycle in 0..CYCLES {
                let given = &bench.given[0][cycle];
                let first = digits(&runs[0][cycle]);
                let mut unlike = vec![0; first.len()];
                let mut note = |of: &[u8], from: &[u8]| {
                    for (unlike, (a, b)) in unlike.iter_mut().zip(of.iter().zip(from)) {
                        *unlike |= a ^ b;
                    }
                };
                for run in runs[1..].iter().filter(|it| it[cycle] != runs[0][cycle]) {
                    note(&digits(&run[cycle]), &first);
                }
                bench.given[1..]
                    .iter()
                    .for_each(|it| note(&it[cycle], given));
                let ones: u32 = unlike.iter().map(|it| it.count_ones()).sum();
                all += u64::from(bench.width);
                compared += u64::from(bench.width - ones);
                let wrong = (first.iter().zip(given).zip(&unlike))
                    .position(|((a, b), unlike)| (a ^ b) & !unlike != 0);
                if let Some(digit) = wrong
                    && differs.is_none()
                {
                    let (bits, path) = (digit * 4, &bench.path);
                    differs = Some(format!(
                        "{name}: {path}: bits {bits} to {} in cycle {cycle}: Verilator has {:x}, \
                         the simulator {:x}, and {:x} are not defined",
                        bits + 3,
                        first[digit],
                        given[digit],
                        unlike[digit],
                    ));
                }
            }
        }
        match differs {
            Some(differs) => assert!(runs < CONFIRM, "{differs}"),
            None => return (compared, all),
        }
    }
}

/// The digits of a hexadecimal number, the least significant first.
fn digits(of: &str) -> Vec<u8> {
    let digit = |it: u8| (it as char).to_digit(16).expect("a digit") as u8;
    of.bytes().rev().map(digit).collect()
}

fn build(dir: &Path) {
    let output = Command::new("verilator")
        .current_dir(dir)
        // As the tests of `astli-ir` say of each that is unusual.
        .args(["--binary", "--build-jobs", "2", "--timescale", "1ns/1ns"])
        .args(["--x-assign", "unique", "--x-initial", "unique"])
        .args(["-Wno-fatal", "-fno-dfg", "-fno-gate"])
        .args(["--output-split", "20000", "-CFLAGS", "-O0"])
        .args(["--top-module", "compare", "-o", "compare"])
        .args(["+1364-2005ext+v", "printed.v", "bench.sv"])
        .output()
        .expect("Verilator is on the PATH");
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
}

/// What the model prints with each of `seeds`, four at a time.
fn run(dir: &Path, seeds: std::ops::Range<usize>) -> Vec<String> {
    let one = |seed: usize| {
        let output = Command::new(dir.join("obj_dir/compare"))
            .current_dir(dir)
            // Every register 0, every one 1, or anything.
            .arg(format!("+verilator+rand+reset+{}", seed % 3))
            .arg(format!("+verilator+seed+{seed}"))
            .output()
            .expect("the model runs");
        assert!(output.status.success(), "{}", output.status);
        String::from_utf8(output.stdout).expect("hexadecimal")
    };
    let seeds: Vec<usize> = seeds.collect();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (seeds.chunks(seeds.len().div_ceil(4)))
            .map(|seeds| scope.spawn(move || seeds.iter().map(|&it| one(it)).collect::<Vec<_>>()))
            .collect();
        (threads.into_iter())
            .flat_map(|it| it.join().expect("the model runs"))
            .collect()
    })
}

/// The cases of the word IR, which hold each construct it lowers.
#[test]
fn verilator_cases_agree() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../astli-ir/tests/data/ir");
    snapshots::cases(&cases, &["ir", "v"]).run("not a case or one's snapshot", |found| {
        let (compared, all) = agrees(&found.name, &Case::of_text(&found.text()));
        println!("{}: {compared} of {all} bits compared", found.name);
    });
}

/// Each kind of clock there is, and latches.
#[test]
fn verilator_clocks_agree() {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/clocks.sv"));
    let (compared, all) = agrees("clocks", &Case::of_text(&text.expect("it is there")));
    println!("clocks: {compared} of {all} bits compared");
    assert!(compared > all * 4 / 5, "clocks: {compared} of {all} bits");
}

fn benchmark_agrees(target: &str) {
    let Some((root, variants)) = variants() else {
        return;
    };
    let variant = (variants.iter().find(|it| it.id == target)).expect("the package has it");
    let listed = variant.listed(&root);
    let mut build = Build::new();
    for dir in listed.include_dirs {
        build = build.include_dir(dir);
    }
    for (name, body) in listed.defines {
        build = build.define(name, body);
    }
    let case = Case::of_files(&listed.files, &build, &variant.top);
    let (compared, all) = agrees(target, &case);
    println!("{target}: {compared} of {all} bits compared");
    assert!(compared > all / 2, "{target}: {compared} of {all} bits");
}

#[test]
fn verilator_ara_agrees() {
    benchmark_agrees("ara.default");
}

#[test]
fn verilator_cv32e40p_agrees() {
    benchmark_agrees("cv32e40p.default");
}

#[test]
fn verilator_cva6_agrees() {
    benchmark_agrees("cva6.default");
}

#[test]
fn verilator_cvfpu_agrees() {
    benchmark_agrees("cvfpu.full");
}

#[test]
fn verilator_ita_agrees() {
    benchmark_agrees("ita.default");
}

#[test]
fn verilator_opope_agrees() {
    benchmark_agrees("opope.default");
}

#[test]
fn verilator_redmule_agrees() {
    benchmark_agrees("redmule.default");
}

#[test]
fn verilator_serial_link_agrees() {
    benchmark_agrees("serial_link.default");
}

#[test]
fn verilator_spi_host_agrees() {
    benchmark_agrees("spi_host.default");
}

//! Holds the Verilog a [`Printer`] writes to its source: Verilator runs
//! both on the same random inputs, and their outputs are compared.
//!
//! The graph has values the source does not define, printed as `x`, and
//! registers that hold anything until they are written. Verilator gives each
//! a value at the start of a run, so the model runs many times, with other
//! values each. A bit of an output of the printed module that is not the
//! same in every run depends on one of them and is not compared. One that
//! differs is run many times more before it counts.
//!
//! Any other must be what the source gives. A source whose registers hold
//! at first what no run of the printed module had could still differ there,
//! by a comparison with a constant that seldom holds. So the source is read
//! in the runs that start both with every register 0, or every one 1, where
//! the two must stay together. What it gives itself may depend on an `x`, as
//! what an index out of range selects is, and a bit that differs between
//! runs that start alike is not compared either.

use std::collections::HashMap;
use std::fmt::Write;
use std::ops::RangeInclusive;
use std::process::Command;

use astli_ir::{Direction, Module, Modules, Of, Printer};
use astli_sema::{BodyId, Hierarchy, Packed, ParameterValue, Shape, SymbolKind, SymbolRef, Ty};
use astli_syntax::spelled_name;
use astli_testing::Fixture;

use crate::Case;

/// What a register holds at first in a run, `+verilator+rand+reset`'s
/// value: 0, 1 or, for 2, anything. There are [`SEEDS`] runs of each, and
/// every `x` the text writes follows the run's seed alone, so no two runs
/// have the same.
const FILLS: [usize; 3] = [0, 1, 2];
const SEEDS: usize = 8;
/// The runs the source is read in, the first, whose fills are 0 and 1.
const READ: usize = 2 * SEEDS;
/// How many runs a difference has to outlast: a bit that seldom depends on
/// an `x` may be the same in the first few.
const CONFIRM: usize = 384;

/// The most a module compared may compute with everything below it, in words
/// of 64 bits. The largest take Verilator gigabytes and many minutes, and what
/// is in them is compared by itself.
const LARGE: u64 = 5_000;

/// Definitions that show what Verilator takes wrong. An array of packed
/// structs is given 1 in each member by `'{default: 1'b1}`, but it sets the
/// lowest bit of each struct alone. And what is past the end of a two-state
/// array is 0, but it gives anything, which a comparison may hide.
const MISREAD: [&str; 3] = [
    "fpnew_fma_multi",
    "fpnew_mxdotp_classifier",
    "fpnew_mxdotp_rounder",
];

/// What the comparison of one output found.
#[derive(Debug)]
pub struct Output {
    pub name: String,
    /// How many of its bits, over all samples, were the same in every run,
    /// and so compared, and how many were not.
    pub compared: u64,
    pub undefined: u64,
    /// The first sample in which it is not what the source gives.
    pub difference: Option<String>,
}

/// A signal of the module's boundary, as the testbench holds it.
struct Pin {
    /// Its name in the original, `bus.valid`, which through an interface is
    /// also where it is found.
    name: String,
    /// Its name in the module printed.
    printed: String,
    width: u64,
    ty: Ty,
    input: bool,
}

/// The testbench comparing `module` with what `printer` made of it, called
/// `name`, and the module's outputs with their widths; or why there is none.
fn testbench(
    case: &Case,
    modules: &Modules,
    printer: &Printer,
    module: &Module,
    name: &str,
) -> Result<(String, Vec<(String, u64)>), String> {
    let body = case.built.frames()[module.frame].body;
    let mut pins = Vec::new();
    for (port, printed) in module.ports.iter().zip(printer.ports(module.id)) {
        let signal = &module[port.signal];
        pins.push(Pin {
            name: signal.name.to_string(),
            printed,
            width: signal.width().ok_or("a port has no fixed size")?,
            ty: signal.ty.clone(),
            input: match port.direction {
                Direction::Input => true,
                Direction::Output => false,
                _ => return Err(format!("`{}` goes both ways", signal.name)),
            },
        });
    }
    if pins.iter().all(|pin| pin.input) {
        return Err("it has no output".to_string());
    }

    let mut text = format!("module {name};\n");
    let total = |input: bool| -> u64 {
        let widths = pins.iter().filter(|pin| pin.input == input);
        widths.map(|pin| pin.width).sum()
    };
    let (inputs, outputs) = (total(true).max(1), total(false));
    writeln!(text, "  logic [{}:0] bench_in = '0;", inputs - 1).unwrap();
    writeln!(text, "  wire [{}:0] source, printed;", outputs - 1).unwrap();

    // The original, its interfaces instantiated beside it.
    let definition = modules.definition(module.id);
    let hir = &case.elaboration.design()[definition.file];
    let SymbolKind::Definition { ports, .. } = &hir[definition.symbol].kind else {
        unreachable!("a module is a definition");
    };
    let mut connections = Vec::new();
    for &symbol in ports {
        let port = spelled_name(&hir[symbol].name.text).into_owned();
        let ty = &case.elaboration.type_of(body, symbol);
        let at = SymbolRef {
            file: definition.file,
            symbol,
        };
        if case.elaboration.interface_port(at).is_some() {
            let (dims, interface) = match ty {
                Ty::Interface(interface) => (String::new(), interface),
                Ty::Array(array) => match &array.element {
                    Ty::Interface(interface) => {
                        (format!(" [{}:{}]", array.left, array.right), interface)
                    }
                    _ => return Err(format!("`{port}` is an array of arrays")),
                },
                _ => return Err(format!("the interface of `{port}` is not known")),
            };
            let given = parameters(case, interface.body, &mut text)?;
            let of = &case.elaboration.design().symbol(interface.definition).name;
            writeln!(text, "  {} {given}{port}{dims} ();", of.text).unwrap();
            connections.push(format!(".{port}({port})"));
            continue;
        }
        let (element, dims) = unpacked(ty).ok_or_else(|| format!("`{port}` is a struct"))?;
        writeln!(text, "  {element} {port}{dims};").unwrap();
        connections.push(format!(".{port}({port})"));
    }
    let given = parameters(case, body, &mut text)?;
    let of = spelled_name(&hir[definition.symbol].name.text);
    let connections = connections.join(", ");
    writeln!(text, "  {of} {given}u_source ({connections});").unwrap();

    // The module printed, and the bits each pin has of `in` and the rest.
    let mut connections = Vec::new();
    let (mut from, mut to) = (0, 0);
    let mut single = vec!['0'; inputs as usize];
    for pin in &pins {
        let low = if pin.input { &mut from } else { &mut to };
        let bits = |low: u64, width: u64| format!("[{low} +: {width}]");
        let whole = bits(*low, pin.width);
        let mut leaves = Vec::new();
        leaves_of(&pin.name, &pin.ty, *low, &mut leaves)
            .ok_or_else(|| format!("`{}` has a type with no fixed layout", pin.name))?;
        for (path, low, width) in leaves {
            match pin.input {
                true => writeln!(text, "  assign {path} = bench_in{};", bits(low, width)),
                false => writeln!(text, "  assign source{} = {path};", bits(low, width)),
            }
            .unwrap();
        }
        let vector = if pin.input { "bench_in" } else { "printed" };
        connections.push(format!(".{}({vector}{whole})", pin.printed));
        if pin.input && pin.width == 1 {
            single[(inputs - 1 - *low) as usize] = '1';
        }
        *low += pin.width;
    }
    let (of, connections) = (printer.name(module.id), connections.join(", "));
    writeln!(text, "  {of} u_printed ({connections});").unwrap();

    // Every input of one bit may be a clock or a reset, so each changes on
    // its own, some often and some seldom, chosen anew for each phase. A
    // sample waits for longer than the delay an assignment has, which the
    // graph ignores. The generator is written out, as `$urandom` would
    // follow the run's seed.
    let single: String = single.into_iter().collect();
    // An older Verilator prints no more than 8192 bits at once.
    let parts = |of: &str, width: u64| -> Vec<String> {
        (0..width.div_ceil(4096).max(1))
            .rev()
            .map(|at| format!("{of}[{}:{}]", width.min((at + 1) * 4096) - 1, at * 4096))
            .collect()
    };
    let shown = [
        ("bench_in", inputs),
        ("source", outputs),
        ("printed", outputs),
    ]
    .map(|(of, width)| parts(of, width));
    let format = shown
        .each_ref()
        .map(|parts| "%h".repeat(parts.len()))
        .join(" ");
    let shown = shown.concat().join(", ");
    write!(
        text,
        "  localparam logic [{top}:0] SINGLE = {inputs}'b{single};
  logic [63:0] state = 64'h9e3779b97f4a7c15;
  function automatic logic [63:0] next();
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    return state;
  endfunction
  task sample();
    #8 $display(\"{name} {format}\", {shown});
  endtask
  int seldom [{inputs}];
  logic [{top}:0] noise;
  logic [63:0] bench_word;
  initial begin
    sample();
    for (int phase = 0; phase < 24; phase++) begin
      for (int i = 0; i < {inputs}; i++)
        if (SINGLE[i]) begin
          bench_word = next();
          case (bench_word[9:8])
            0, 1: seldom[i] = 1;
            2: seldom[i] = 3;
            default: seldom[i] = 7;
          endcase
        end
      for (int step = 0; step < 24; step++) begin
        for (int i = 0; i < {inputs}; i += 32) begin
          bench_word = next();
          case (bench_word[63:61])
            0: bench_word[31:0] = '0;
            1: bench_word[31:0] = '1;
            2: bench_word[31:0] &= bench_word[60:29];
            default: ;
          endcase
          for (int j = i; j < i + 32 && j < {inputs}; j++) noise[j] = bench_word[j - i];
        end
        bench_in = (bench_in & SINGLE) | (noise & ~SINGLE);
        sample();
        for (int i = 0; i < {inputs}; i++)
          if (SINGLE[i]) begin
            bench_word = next();
            if (((bench_word >> 20) & ((64'd1 << seldom[i]) - 1)) == 0) begin
              bench_in[i] = ~bench_in[i];
              sample();
            end
          end
      end
    end
  end
endmodule
",
        top = inputs - 1,
    )
    .unwrap();
    let outputs = (pins.iter().filter(|pin| !pin.input))
        .map(|pin| (pin.name.clone(), pin.width))
        .collect();
    Ok((text, outputs))
}

/// The parameters `body` gives its definition, `#(.W(8)) `, the types they
/// need declared in `text`.
fn parameters(case: &Case, body: BodyId, text: &mut String) -> Result<String, String> {
    let hierarchy = Hierarchy::new(&case.elaboration, &[body]);
    let definition = hierarchy.bodies[0].definition.as_ref();
    let definition = definition.expect("a body is a definition's");
    let mut given = Vec::new();
    for parameter in (definition.parameters.iter()).filter(|it| !it.local && !it.default) {
        let value = match &parameter.value {
            ParameterValue::Value { value, .. } if value.reason().is_none() => value.to_string(),
            ParameterValue::Type(ty) => match ty.packed().and_then(|ty| spelled(ty, text)) {
                Some(ty) => ty,
                None => return Err(format!("`{}` is no packed type", parameter.name)),
            },
            _ => return Err(format!("`{}` has no value", parameter.name)),
        };
        given.push(format!(".{}({value})", parameter.name));
    }
    match given.is_empty() {
        true => Ok(String::new()),
        false => Ok(format!("#({}) ", given.join(", "))),
    }
}

/// `ty` written out with the members and dimensions a source selects by, a
/// struct declared in `text`: Verilator reads none where it is a parameter.
fn spelled(ty: &Packed, text: &mut String) -> Option<String> {
    let vector = |ty: &Packed| {
        let state = if ty.four_state { "logic" } else { "bit" };
        let sign = if ty.signed { " signed" } else { "" };
        format!("{state}{sign}")
    };
    let mut dims = String::new();
    let mut inner = ty;
    while let Shape::Array {
        left,
        right,
        element,
    } = &inner.shape
    {
        write!(dims, " [{left}:{right}]").unwrap();
        inner = element;
    }
    let base = match &inner.shape {
        Shape::Struct(of) => {
            let kind = if of.union { "union" } else { "struct" };
            let sign = if inner.signed { " signed" } else { "" };
            let members = (of.members.iter())
                .map(|it| Some(format!("{} {};", spelled(it.ty.packed()?, text)?, it.name)))
                .collect::<Option<String>>()?;
            let name = format!("bench_type_{}", text.len());
            writeln!(text, "  typedef {kind} packed{sign} {{{members}}} {name};").unwrap();
            name
        }
        Shape::Scalar => vector(inner),
        Shape::Vector { left, right } => {
            write!(dims, " [{left}:{right}]").unwrap();
            vector(inner)
        }
        _ => {
            write!(dims, " [{}:0]", inner.width - 1).unwrap();
            vector(inner)
        }
    };
    Some(base + &dims)
}

/// `ty` as a vector of the same bits with its unpacked dimensions apart,
/// which is all a port asks of what connects to it; `None` for a struct or
/// for what has no fixed size.
fn unpacked(ty: &Ty) -> Option<(String, String)> {
    match ty {
        Ty::Packed(packed) => {
            let state = if packed.four_state { "logic" } else { "bit" };
            let sign = if packed.signed { " signed" } else { "" };
            Some((
                format!("{state}{sign} [{}:0]", packed.width - 1),
                String::new(),
            ))
        }
        Ty::Array(array) => {
            let (element, dims) = unpacked(&array.element)?;
            let dims = format!(" [{}:{}]{dims}", array.left, array.right);
            Some((element, dims))
        }
        _ => None,
    }
}

/// Each packed part of `path`, of type `ty`, with its lowest bit and its
/// width, counted from `low` as the graph numbers a signal's bits.
fn leaves_of(path: &str, ty: &Ty, low: u64, into: &mut Vec<(String, u64, u64)>) -> Option<()> {
    match ty {
        Ty::Packed(packed) => into.push((path.to_string(), low, u64::from(packed.width))),
        Ty::Array(array) => {
            let width = array.element.bits()?;
            let step = if array.left <= array.right { 1 } else { -1 };
            for place in 0..=array.left.abs_diff(array.right) {
                let index = array.left + step * place as i64;
                let path = format!("{path}[{index}]");
                leaves_of(&path, &array.element, low + place * width, into)?;
            }
        }
        Ty::Struct(ty) if !ty.union => {
            let mut low = low;
            for member in &ty.members {
                leaves_of(&format!("{path}.{}", member.name), &member.ty, low, into)?;
                low += member.ty.bits()?;
            }
        }
        _ => return None,
    }
    Some(())
}

/// The text of `module` and of every module below it, unless one of them
/// cannot be printed or is `extern`, with nothing to run.
fn whole(modules: &[Module], printer: &Printer, module: &Module) -> Option<String> {
    let mut texts = String::new();
    let mut seen = vec![module.id];
    let mut next = 0;
    while let Some(&id) = seen.get(next) {
        next += 1;
        let module = &modules[id.index()];
        if module.prototype {
            return None;
        }
        texts += &printer.print(module).ok()?.text;
        for instance in &module.instances {
            if let Of::Module(id) = instance.of
                && !seen.contains(&id)
            {
                seen.push(id);
            }
        }
    }
    Some(texts)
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

/// Compares each of `modules`, which are all of `graph`'s in their order,
/// that prints whole, with everything below it, and says why any other was
/// not.
pub fn compare(
    case: &Case,
    graph: &Modules,
    modules: &[Module],
) -> Vec<(String, Result<Vec<Output>, String>)> {
    let printer = Printer::with_prefix(graph, "printed_");
    let fixture = Fixture::new(&format!("simulate-{}", case.name.replace('/', "-")));
    let mut printed: Vec<bool> = vec![false; modules.len()];
    let mut tops = String::from("module compare_all;\n");
    let (mut benches, mut found, mut built) = (String::new(), Vec::new(), Vec::new());
    let misread = |module: &Module| {
        let mut below = vec![false; modules.len()];
        mark(modules, module, &mut below);
        (modules.iter().zip(below)).any(|(module, is_below)| {
            let definition = graph.definition(module.id);
            let name = &case.elaboration.design().symbol(definition).name.text;
            is_below && MISREAD.contains(&name.as_ref())
        })
    };
    for (at, module) in modules.iter().enumerate() {
        let bench = format!("compare_{at}");
        let made = match whole(modules, &printer, module) {
            _ if size(modules, module) > LARGE => {
                Err("it is too large, and compared in parts".to_string())
            }
            _ if misread(module) => Err("Verilator misreads it".to_string()),
            None => Err("it, or a module below it, is not lowered".to_string()),
            Some(_) => testbench(case, graph, &printer, module, &bench),
        };
        let path = graph.path(module.id).to_string();
        match made {
            Err(why) => found.push((path, Err(why))),
            Ok((text, outputs)) => {
                mark(modules, module, &mut printed);
                benches += &text;
                writeln!(tops, "  {bench} u_{bench} ();").unwrap();
                built.push((found.len(), bench, outputs));
                found.push((path, Ok(Vec::new())));
            }
        }
    }
    if built.is_empty() {
        return found;
    }
    let texts: String = (modules.iter().zip(&printed))
        .filter(|&(_, &printed)| printed)
        .map(|(module, _)| printer.print(module).expect("it printed before").text)
        .collect();
    fixture.file("source.sv", &case.text);
    fixture.file("printed.v", &texts);
    fixture.file("bench.sv", &format!("{benches}{tops}endmodule\n"));

    let output = Command::new("verilator")
        .current_dir(fixture.path())
        // Not `-j`, which has Verilator itself use threads as well: those of
        // 5.032 change a map without a lock, and now and then crash.
        .args(["--binary", "--build-jobs", "2", "--timescale", "1ns/1ns"])
        .args(["--x-assign", "unique", "--x-initial", "unique"])
        // One that fails, as on random inputs it may, ends the run.
        .arg("--no-assert")
        .args([
            "-Wno-fatal",
            "-Wno-ENUMVALUE",
            // An older one refuses an array of which some elements are written
            // blocking and others nonblocking, which it simulates all the same.
            "-Wno-BLKANDNBLK",
            // It loses changes in logic that feeds itself through other bits
            // of one word, which is no loop.
            "-fno-dfg",
            "--top-module",
            "compare_all",
            "-o",
            "compare",
        ])
        // Compiling a large design as one file takes gigabytes.
        .args(["--output-split", "20000"])
        // The models are small, and compiling them is what takes time.
        .args(["-CFLAGS", "-O0"])
        // What is printed is read as Verilog, whose keywords are fewer.
        .arg("+1364-2005ext+v")
        .args(&case.given)
        .args(["source.sv", "printed.v", "bench.sv"])
        .output()
        .expect("Verilator is on the PATH");
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {log}\n{texts}", case.name);
    // Every width is written out, so Verilator has none to adjust but an
    // index's, which may be past the word.
    let adjusted: Vec<&str> = (log.lines())
        .filter(|line| line.starts_with("%Warning-WIDTH") && line.contains(" printed.v:"))
        .filter(|line| !line.contains("Bit extraction"))
        .collect();
    assert!(adjusted.is_empty(), "{}: {adjusted:#?}\n{texts}", case.name);

    let (model, name) = (fixture.path().join("obj_dir/compare"), &case.name);
    let first = FILLS.len() * SEEDS;
    let run = |seed: usize| {
        let fill = match seed <= first {
            true => FILLS[(seed - 1) / SEEDS],
            false => FILLS[seed % FILLS.len()],
        };
        let output = Command::new(&model)
            .arg(format!("+verilator+rand+reset+{fill}"))
            .arg(format!("+verilator+seed+{seed}"))
            .output()
            .expect("the model runs");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {}: {said}", output.status);
        String::from_utf8(output.stdout).expect("hexadecimal")
    };
    // What `keep` leaves of the run with each of `seeds`, four at a time.
    let run_all = |seeds: RangeInclusive<usize>, keep: &(dyn Fn(&str) -> String + Sync)| {
        let (run, seeds) = (&run, seeds.collect::<Vec<_>>());
        std::thread::scope(|scope| {
            let threads: Vec<_> = (seeds.chunks(seeds.len().div_ceil(4)))
                .map(|seeds| {
                    let of = move |&seed: &usize| keep(&run(seed));
                    scope.spawn(move || seeds.iter().map(of).collect::<Vec<_>>())
                })
                .collect();
            (threads.into_iter())
                .flat_map(|thread| thread.join().expect("the model runs"))
                .collect::<Vec<_>>()
        })
    };
    let mut runs = run_all(1..=first, &str::to_string);
    let mut differ = Vec::new();
    let of_bench = samples(&runs);
    for (at, bench, outputs) in built {
        let outputs_found = compared(&of_bench[bench.as_str()], &outputs);
        if outputs_found.iter().any(|it| it.difference.is_some()) {
            differ.push((at, bench, outputs));
        }
        found[at].1 = Ok(outputs_found);
    }
    // As many runs again each time, until each difference is gone.
    while !differ.is_empty() && runs.len() < CONFIRM {
        // Only what these modules say is kept, as all of it is large.
        let keep = |run: &str| -> String {
            (run.split_inclusive('\n'))
                .filter(|line| {
                    (differ.iter()).any(|(_, bench, _)| line.split(' ').next() == Some(bench))
                })
                .collect()
        };
        let mut more: Vec<String> = runs.iter().map(|run| keep(run)).collect();
        more.extend(run_all(runs.len() + 1..=2 * runs.len(), &keep));
        runs = more;
        let of_bench = samples(&runs);
        differ.retain(|(at, bench, outputs)| {
            let outputs = compared(&of_bench[bench.as_str()], outputs);
            let differs = outputs.iter().any(|it| it.difference.is_some());
            found[*at].1 = Ok(outputs);
            differs
        });
    }
    found
}

/// The samples of each bench in each of `runs`, which name it first. All are
/// found in one pass, as a run may say 100 megabytes for hundreds of benches.
fn samples(runs: &[String]) -> HashMap<&str, Vec<Vec<[&str; 3]>>> {
    let mut found = HashMap::new();
    for (at, run) in runs.iter().enumerate() {
        // A source may print lines of its own.
        for line in run.lines().filter(|line| line.starts_with("compare_")) {
            let mut words = line.split(' ');
            let bench = words.next().expect("a line has a word");
            let of_runs = (found.entry(bench)).or_insert_with(|| vec![Vec::new(); runs.len()]);
            of_runs[at].push(std::array::from_fn(|_| words.next().expect("three words")));
        }
    }
    found
}

/// Marks `module` and every module below it.
fn mark(modules: &[Module], module: &Module, printed: &mut [bool]) {
    if std::mem::replace(&mut printed[module.id.index()], true) {
        return;
    }
    for instance in &module.instances {
        if let Of::Module(id) = instance.of {
            mark(modules, &modules[id.index()], printed);
        }
    }
}

/// Compares the samples of each run, each what the inputs, the source's
/// outputs and the printed module's are, in hexadecimal.
fn compared(runs: &[Vec<[&str; 3]>], outputs: &[(String, u64)]) -> Vec<Output> {
    let length = runs[0].len();
    assert!(length > 0 && runs.iter().all(|run| run.len() == length));
    let mut found: Vec<Output> = (outputs.iter())
        .map(|(name, _)| Output {
            name: name.clone(),
            compared: 0,
            undefined: 0,
            difference: None,
        })
        .collect();
    // The output each bit is of, and its place there.
    let bits: Vec<(usize, u64)> = (outputs.iter().enumerate())
        .flat_map(|(output, (_, width))| (0..*width).map(move |bit| (output, bit)))
        .collect();
    // The word's bits four at a time, the least significant first.
    let digits = |word: &str| -> Vec<u8> {
        (word.bytes().rev())
            .map(|digit| (digit as char).to_digit(16).expect("a digit") as u8)
            .collect()
    };
    for sample in 0..length {
        // Most samples are the same text in every run, and comparing that is
        // much faster than its bits, above all in a debug build.
        let text = runs[0][sample][2];
        if runs.iter().all(|run| run[sample][2] == text)
            && runs[..READ].iter().all(|run| run[sample][1] == text)
        {
            for (output, (_, width)) in found.iter_mut().zip(outputs) {
                output.compared += width;
            }
            continue;
        }
        let printed = digits(text);
        let mut undefined = vec![0; printed.len()];
        for run in runs[1..].iter().filter(|run| run[sample][2] != text) {
            for (at, digit) in digits(run[sample][2]).into_iter().enumerate() {
                undefined[at] |= digit ^ printed[at];
            }
        }
        let mut wrong = vec![0; printed.len()];
        // What the source has from an `x` of its own.
        for alike in runs[..READ].chunks(SEEDS) {
            let first = digits(alike[0][sample][1]);
            for run in (alike[1..].iter()).filter(|run| run[sample][1] != alike[0][sample][1]) {
                for (at, digit) in digits(run[sample][1]).into_iter().enumerate() {
                    undefined[at] |= digit ^ first[at];
                }
            }
        }
        for run in runs[..READ].iter().filter(|run| run[sample][1] != text) {
            for (at, digit) in digits(run[sample][1]).into_iter().enumerate() {
                wrong[at] |= (digit ^ printed[at]) & !undefined[at];
            }
        }
        for (at, &(output, bit)) in bits.iter().enumerate() {
            let is_set = |digits: &[u8]| digits[at / 4] >> (at % 4) & 1 == 1;
            let output = &mut found[output];
            match is_set(&undefined) {
                true => output.undefined += 1,
                false => output.compared += 1,
            }
            if is_set(&wrong) && output.difference.is_none() {
                output.difference = Some(format!(
                    "bit {bit} of `{}` is {} in sample {sample}, and not in the source; \
                     the inputs, from the last to the first, are {}",
                    output.name,
                    u8::from(is_set(&printed)),
                    runs[0][sample][0]
                ));
            }
        }
    }
    found
}

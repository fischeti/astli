//! A random generator, and random synthesizable modules made with it.
//!
//! What a tool makes of a module is compared with what a simulator does, so
//! every module here is one they have to agree on: nothing feeds itself but
//! through a register, no select is out of range, and nothing is divided by
//! zero. Beyond that, whatever may be written in a place is, above all
//! operands of other widths and signs than what they are used with.

use std::fmt::Write;

/// xorshift64*, so that a seed names what is made, and a failure repeats.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // Seeds next to each other start far apart, and not at zero, the one
        // state this generator cannot leave.
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa076_1d64_78bd_642f | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    pub fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }

    /// True once in `times`.
    fn once_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }
}

pub struct Module {
    pub name: String,
    pub text: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
}

/// `count` modules, `m0` and up. A later one may have an instance of an
/// earlier.
pub fn modules(seed: u64, count: usize) -> Vec<Module> {
    let mut rng = Rng::new(seed);
    let mut made = Vec::new();
    for at in 0..count {
        made.push(Maker::new(&mut rng).module(&format!("m{at}"), &made));
    }
    made
}

/// A variable that may be read or written.
#[derive(Clone)]
struct Variable {
    name: String,
    /// What selects a part of it, `[7:4]`, `.b`, or `[%3]` for an index of
    /// three bits.
    parts: Vec<String>,
    /// Its width if it is one vector that ends at bit 0.
    plain: Option<u32>,
}

/// Widths a simulator holds differently, and those next to them.
const WIDTHS: [u32; 14] = [1, 1, 2, 3, 4, 7, 8, 9, 16, 31, 32, 33, 64, 70];

struct Maker<'r> {
    rng: &'r mut Rng,
    text: String,
    /// What an expression may read.
    readable: Vec<Variable>,
    functions: Vec<(String, usize)>,
    names: usize,
}

impl<'r> Maker<'r> {
    fn new(rng: &'r mut Rng) -> Maker<'r> {
        Maker {
            rng,
            text: String::new(),
            readable: Vec::new(),
            functions: Vec::new(),
            names: 0,
        }
    }

    fn module(mut self, name: &str, made: &[Module]) -> Module {
        let (mut ports, mut inputs) = (Vec::new(), Vec::new());
        for _ in 0..2 + self.rng.below(3) {
            let (ty, variable) = self.variable("i");
            ports.push(format!("input {ty} {}", variable.name));
            inputs.push(variable.name.clone());
            self.readable.push(variable);
        }
        if self.rng.once_in(3) {
            self.function();
        }
        let mut driven = Vec::new();
        for _ in 0..1 + self.rng.below(3) {
            let new = match self.rng.below(8) {
                0..3 => self.assign(),
                3..5 => self.combinational(),
                5 | 6 => self.registers(),
                _ if self.rng.once_in(2) && !made.is_empty() => {
                    let of = &made[self.rng.below(made.len())];
                    self.instance(of)
                }
                _ => self.memory(),
            };
            driven.extend(new);
        }
        let mut outputs = Vec::new();
        for (at, variable) in driven.iter().enumerate() {
            let width = self.rng.pick(&WIDTHS);
            // As wide as the variable where that is known, so that no bit of
            // it is lost.
            let width = variable.plain.unwrap_or(width.max(32));
            ports.push(format!("output logic [{}:0] o{at}", width - 1));
            writeln!(self.text, "  assign o{at} = {};", variable.name).unwrap();
            outputs.push(format!("o{at}"));
        }
        let ports = ports.join(",\n  ");
        Module {
            name: name.to_string(),
            text: format!(
                "module {name} (\n  input logic clk, rst_n,\n  {ports}\n);\n{}endmodule\n\n",
                self.text
            ),
            inputs,
            outputs,
        }
    }

    fn name(&mut self, prefix: &str) -> String {
        self.names += 1;
        format!("{prefix}{}", self.names)
    }

    /// A new variable of a random type, and that type.
    fn variable(&mut self, prefix: &str) -> (String, Variable) {
        let name = self.name(prefix);
        let width = self.rng.pick(&WIDTHS);
        let sign = if self.rng.once_in(2) { " signed" } else { "" };
        // A register of a two-state type starts at 0, which hardware does not.
        let state = match prefix != "r" && self.rng.once_in(6) {
            true => "bit",
            false => "logic",
        };
        let mut parts = Vec::new();
        let mut plain = None;
        let ty = match self.rng.below(8) {
            // An array of packed words, as many as an index can name. Not
            // signed, which Verilator does not always see.
            0 => {
                let (bits, width) = (1 + self.rng.below(3) as u32, width.min(16));
                parts.push(format!("[%{bits}]"));
                parts.extend(["[1]", "[1:0]"].map(String::from));
                format!("{state} [{}:0][{}:0]", (1 << bits) - 1, width - 1)
            }
            1 => {
                let other = self.rng.pick(&WIDTHS);
                parts.extend([".a", ".b"].map(String::from));
                format!(
                    "struct packed{sign} {{ logic [{}:0] a; logic signed [{}:0] b; }}",
                    width - 1,
                    other - 1
                )
            }
            // One that does not end at 0, or counts up.
            2 => {
                let low = 1 + self.rng.below(5) as u32;
                let high = low + width - 1;
                let from = low + self.rng.below(width as usize) as u32;
                let up = self.rng.once_in(2);
                parts.push(match up {
                    true => format!("[{from}:{high}]"),
                    false => format!("[{high}:{from}]"),
                });
                parts.push(format!("[{from}]"));
                match up {
                    true => format!("{state}{sign} [{low}:{high}]"),
                    false => format!("{state}{sign} [{high}:{low}]"),
                }
            }
            _ => {
                plain = Some(width);
                let low = self.rng.below(width as usize) as u32;
                let high = low + self.rng.below((width - low) as usize) as u32;
                parts.push(format!("[{high}:{low}]"));
                parts.push(format!("[{low}]"));
                // An index that names no bit past the end.
                let bits = width.ilog2();
                if bits > 0 {
                    parts.push(format!("[%{bits}]"));
                    let part = 1 + self.rng.below((width - (1 << bits) + 1) as usize) as u32;
                    parts.push(format!("[%{bits} +: {part}]"));
                }
                format!("{state}{sign} [{}:0]", width - 1)
            }
        };
        (ty, Variable { name, parts, plain })
    }

    /// A new variable, declared in the module.
    fn declared(&mut self, prefix: &str) -> Variable {
        let (ty, variable) = self.variable(prefix);
        writeln!(self.text, "  {ty} {};", variable.name).unwrap();
        variable
    }

    fn assign(&mut self) -> Vec<Variable> {
        let variable = self.declared("w");
        let value = self.expr(4);
        writeln!(self.text, "  assign {} = {value};", variable.name).unwrap();
        self.readable.push(variable.clone());
        vec![variable]
    }

    fn combinational(&mut self) -> Vec<Variable> {
        let targets: Vec<Variable> = (0..1 + self.rng.below(2))
            .map(|_| self.declared("c"))
            .collect();
        self.text += "  always_comb begin\n";
        for target in &targets {
            let value = self.expr(2);
            writeln!(self.text, "    {} = {value};", target.name).unwrap();
        }
        // Each holds a value now, so what follows may read it.
        self.readable.extend(targets.iter().cloned());
        for _ in 0..1 + self.rng.below(3) {
            self.statement(&targets, "=", 2);
        }
        self.text += "  end\n";
        targets
    }

    fn registers(&mut self) -> Vec<Variable> {
        let targets: Vec<Variable> = (0..1 + self.rng.below(2))
            .map(|_| self.declared("r"))
            .collect();
        self.readable.extend(targets.iter().cloned());
        let kind = self.rng.below(3);
        self.text += match kind {
            0 => "  always_ff @(posedge clk or negedge rst_n) begin\n",
            _ => "  always_ff @(posedge clk) begin\n",
        };
        if kind < 2 {
            self.text += "    if (!rst_n) begin\n";
            for target in &targets {
                let value = self.literal();
                writeln!(self.text, "    {} <= {value};", target.name).unwrap();
            }
            self.text += "    end else\n";
        }
        self.text += "    begin\n";
        if kind == 2 {
            // Bits nothing writes hold what the source and the IR need not
            // agree on.
            for target in &targets {
                let value = self.expr(2);
                writeln!(self.text, "    {} <= {value};", target.name).unwrap();
            }
        }
        for _ in 0..1 + self.rng.below(3) {
            self.statement(&targets, "<=", 2);
        }
        self.text += "    end\n  end\n";
        targets
    }

    fn memory(&mut self) -> Vec<Variable> {
        let (name, bits) = (self.name("mem"), 1 + self.rng.below(3) as u32);
        let width = self.rng.pick(&WIDTHS);
        let (enable, at, value) = (self.expr(1), self.index(bits), self.expr(2));
        let read = self.index(bits);
        let variable = self.declared("q");
        writeln!(
            self.text,
            "  logic [{}:0] {name} [{}];
  always_ff @(posedge clk) if ({enable}) {name}[{at}] <= {value};
  assign {} = {name}[{read}];",
            width - 1,
            1 << bits,
            variable.name,
        )
        .unwrap();
        self.readable.push(variable.clone());
        vec![variable]
    }

    fn instance(&mut self, of: &Module) -> Vec<Variable> {
        let mut connections = String::new();
        for input in &of.inputs {
            let value = self.expr(2);
            write!(connections, ", .{input}({value})").unwrap();
        }
        let mut outputs = Vec::new();
        for output in &of.outputs {
            if outputs.is_empty() || !self.rng.once_in(4) {
                let variable = self.declared("s");
                write!(connections, ", .{output}({})", variable.name).unwrap();
                outputs.push(variable);
            }
        }
        let name = self.name("u");
        writeln!(
            self.text,
            "  {} {name} (.clk, .rst_n{connections});",
            of.name
        )
        .unwrap();
        self.readable.extend(outputs.iter().cloned());
        outputs
    }

    /// Declares a function that reads its arguments alone.
    fn function(&mut self) {
        let name = self.name("f");
        let outer = std::mem::take(&mut self.readable);
        let (mut arguments, mut readable) = (Vec::new(), Vec::new());
        for _ in 0..1 + self.rng.below(3) {
            let (ty, variable) = self.variable("a");
            arguments.push(format!("input {ty} {}", variable.name));
            readable.push(variable);
        }
        self.readable = readable;
        let (ty, local) = self.variable("v");
        let (width, arguments) = (self.rng.pick(&WIDTHS) - 1, arguments.join(", "));
        let first = self.expr(2);
        writeln!(
            self.text,
            "  function automatic logic [{width}:0] {name}({arguments});
    {ty} {};
    {} = {first};",
            local.name, local.name
        )
        .unwrap();
        let count = self.readable.len();
        self.readable.push(local.clone());
        self.statement(&[local], "=", 2);
        if self.rng.once_in(2) {
            let (condition, value) = (self.expr(1), self.expr(2));
            writeln!(self.text, "    if ({condition}) return {value};").unwrap();
        }
        let value = self.expr(2);
        writeln!(self.text, "    return {value};\n  endfunction").unwrap();
        self.readable = outer;
        self.functions.push((name, count));
    }

    /// A statement that writes some of `targets` with `op`.
    fn statement(&mut self, targets: &[Variable], op: &str, depth: usize) {
        let kind = if depth == 0 { 0 } else { self.rng.below(8) };
        match kind {
            3 | 4 => {
                let condition = self.expr(2);
                writeln!(self.text, "    if ({condition}) begin").unwrap();
                self.statement(targets, op, depth - 1);
                if self.rng.once_in(2) {
                    self.text += "    end else begin\n";
                    self.statement(targets, op, depth - 1);
                }
                self.text += "    end\n";
            }
            5 | 6 => {
                let bits = 1 + self.rng.below(3) as u32;
                let (keyword, selector) = (self.rng.pick(&["case", "casez"]), self.index(bits));
                writeln!(self.text, "    {keyword} ({selector})").unwrap();
                for at in 0..1 + self.rng.below(1 << bits) {
                    let mut label = format!("{bits}'b{at:0width$b}", width = bits as usize);
                    if keyword == "casez" && self.rng.once_in(3) {
                        label.pop();
                        label.push('?');
                    }
                    writeln!(self.text, "    {label}: begin").unwrap();
                    self.statement(targets, op, depth - 1);
                    self.text += "    end\n";
                }
                if self.rng.once_in(2) {
                    self.text += "    default: begin\n";
                    self.statement(targets, op, depth - 1);
                    self.text += "    end\n";
                }
                self.text += "    endcase\n";
            }
            7 => {
                let target = self.rng.pick(targets);
                let Some(width) = target.plain else {
                    return self.statement(targets, op, 0);
                };
                let (index, value) = (self.name("k"), self.expr(1));
                writeln!(
                    self.text,
                    "    for (int {index} = 0; {index} < {}; {index}++) begin",
                    width.min(9)
                )
                .unwrap();
                if self.rng.once_in(3) {
                    let leave = self.rng.pick(&["break", "continue"]);
                    let condition = self.expr(1);
                    writeln!(self.text, "    if ({index} > 2 && {condition}) {leave};").unwrap();
                }
                writeln!(
                    self.text,
                    "    {}[{index}] {op} ({value}) >> {index};\n    end",
                    target.name
                )
                .unwrap();
            }
            _ => {
                let target = self.rng.pick(targets);
                let target = match self.rng.once_in(2) {
                    true => self.part(&target, true),
                    false => target.name,
                };
                let compound = ["+=", "-=", "^=", "|=", "&=", "<<=", ">>="];
                let op = match op == "=" && self.rng.once_in(4) {
                    true => self.rng.pick(&compound),
                    false => op,
                };
                let value = match op {
                    "<<=" | ">>=" => self.index(3),
                    _ => self.expr(3),
                };
                writeln!(self.text, "    {target} {op} {value};").unwrap();
            }
        }
    }

    /// A part of `of`, or of what is `written`.
    fn part(&mut self, of: &Variable, written: bool) -> String {
        let part = self.rng.pick(&of.parts);
        let part = match part.split_once('%') {
            None => part,
            Some((before, after)) => {
                let bits = after[..1].parse().expect("the index's width");
                // Verilator does not end where such an index is written with
                // operators and turns out to be always 0.
                let index = match written {
                    true => format!("$unsigned({bits}'({}))", self.rng.pick(&self.readable).name),
                    false => self.index(bits),
                };
                format!("{before}{index}{}", &after[1..])
            }
        };
        format!("{}{part}", of.name)
    }

    /// An expression of `bits` bits that is not signed, as a cast to a width
    /// alone may be, so that it selects nothing below bit 0.
    fn index(&mut self, bits: u32) -> String {
        format!("$unsigned({})", self.cast(bits, 1))
    }

    /// A cast without what Verilator is known to take wrong in one: it may
    /// drop the bits above `bits` before it shifts right, not after, and
    /// extends `'1` past `bits`.
    fn cast(&mut self, bits: u32, depth: usize) -> String {
        loop {
            let value = self.expr(depth);
            if !value.contains(">>") && !value.contains("'1") {
                return format!("{bits}'({value})");
            }
        }
    }

    fn literal(&mut self) -> String {
        let width = self.rng.pick(&WIDTHS);
        let value = match self.rng.below(4) {
            0 => u64::MAX,
            1 => self.rng.next() % 4,
            _ => self.rng.next(),
        };
        let value = match width < 64 {
            true => value & ((1 << width) - 1),
            false => value,
        };
        match self.rng.below(8) {
            0 => self.rng.pick(&["'0", "'1"]).to_string(),
            1 => (self.rng.below(200)).to_string(),
            2..5 => format!("{width}'sh{value:x}"),
            _ => format!("{width}'h{value:x}"),
        }
    }

    /// One that has a width of its own, as an operand of a concatenation must.
    fn sized(&mut self, depth: usize) -> String {
        let width = self.rng.pick(&WIDTHS);
        self.cast(width, depth)
    }

    fn expr(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.once_in(5) {
            let of = self.rng.pick(&self.readable);
            return match self.rng.below(5) {
                0 => self.literal(),
                1 | 2 => self.part(&of, false),
                _ => of.name,
            };
        }
        let depth = depth - 1;
        match self.rng.below(16) {
            0 | 1 => {
                let op = self
                    .rng
                    .pick(&["~", "-", "!", "&", "|", "^", "~&", "~|", "~^"]);
                format!("({op}{})", self.expr(depth))
            }
            2..7 => {
                let ops = ["+", "-", "*", "&", "|", "^", "~^", "&&", "||"];
                let op = self.rng.pick(&ops);
                format!("({} {op} {})", self.expr(depth), self.expr(depth))
            }
            7 | 8 => {
                let op = self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                format!("({} {op} {})", self.expr(depth), self.expr(depth))
            }
            9 => {
                let op = self.rng.pick(&["<<", ">>", "<<<", ">>>"]);
                let by = self.index(4);
                format!("({} {op} {by})", self.expr(depth))
            }
            10 => {
                let op = self.rng.pick(&["/", "%"]);
                let by = 1 + self.rng.below(100);
                let sign = self.rng.pick(&["", "s"]);
                format!("({} {op} 8'{sign}d{by})", self.expr(depth))
            }
            11 => {
                let condition = self.expr(depth);
                format!(
                    "({condition} ? {} : {})",
                    self.expr(depth),
                    self.expr(depth)
                )
            }
            12 => format!("{{{}, {}}}", self.sized(depth), self.sized(depth)),
            13 => {
                let times = 1 + self.rng.below(3);
                format!("{{{times}{{{}}}}}", self.sized(depth))
            }
            14 => {
                let to = self
                    .rng
                    .pick(&["signed'", "unsigned'", "$signed", "$unsigned"]);
                format!("{to}({})", self.sized(depth))
            }
            _ => match self.functions.is_empty() {
                true => self.sized(depth),
                false => {
                    let (name, count) = self.rng.pick(&self.functions);
                    let arguments: Vec<_> = (0..count).map(|_| self.expr(depth)).collect();
                    format!("{name}({})", arguments.join(", "))
                }
            },
        }
    }
}

//! What the simulator gives for every operation is held to the constant that
//! the word IR folds it to, and for whole modules, by the tests whose names
//! begin with `verilator_`, to Verilator.

mod bench;
mod operations;
mod verilator;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Bit, Bits, Built, Design, Elaboration, lower};
use astli_sim::Simulator;
use astli_testing::Fixture;

/// A design elaborated from its top.
struct Case {
    elaboration: Elaboration,
    built: Built,
}

impl Case {
    fn of_text(text: &str) -> Case {
        Case::of_texts(&[text])
    }

    fn of_texts(texts: &[&str]) -> Case {
        let hirs = texts.iter().map(|&text| {
            let mut session = Session::new();
            let file = session.add("top.sv", text.into());
            let expanded = session.expand(file);
            let parsed = parse_expanded(&session, &expanded.tokens);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            Arc::new(lower(&parsed))
        });
        Case::new(hirs.collect(), "top")
    }

    fn of_files(files: &[PathBuf], build: &Build, top: &str) -> Case {
        let hirs = files.iter().map(|path| {
            let mut session = Session::new().building(build.clone());
            let file = session.open(path).expect("a filelist's file is there");
            let expanded = session.expand(file);
            Arc::new(lower(&parse_expanded(&session, &expanded.tokens)))
        });
        Case::new(hirs.collect(), top)
    }

    fn new(hirs: Vec<Arc<astli_sema::Hir>>, top: &str) -> Case {
        let elaboration = Elaboration::new(Arc::new(Design::new(hirs)));
        let top = elaboration.top(top).expect("a case has its top");
        let built = Built::new(&elaboration, &[top]);
        Case { elaboration, built }
    }

    fn modules(&self) -> astli_ir::Modules<'_> {
        astli_ir::Modules::new(&self.elaboration, &self.built)
    }
}

/// Xorshift: the same numbers in every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// `width` bits, often all 0, all 1 or a small number.
    fn bits(&mut self, width: u32) -> Bits {
        match self.next() % 8 {
            0 => Bits::from_u64(width, false, 0),
            1 => Bits::from_u64(width, false, 0).not(),
            2 => Bits::from_u64(width, false, self.next() % 256),
            _ => {
                let words: Vec<u64> = (0..width).step_by(64).map(|_| self.next()).collect();
                Bits::from_words(width, &words)
            }
        }
    }
}

/// A register that resets another takes hold of it at once, not at the next
/// edge, and the one it resets does not load at the edge that lets go of it.
#[test]
fn a_register_resets_another() {
    let case = Case::of_text(
        "module top (input logic clk_i, clear_i, output logic [7:0] count_o);\n  \
         logic clear;\n  always_ff @(posedge clk_i) clear <= clear_i;\n  \
         always_ff @(posedge clk_i or posedge clear)\n    \
         if (clear) count_o <= '0; else count_o <= count_o + 1'b1;\nendmodule\n",
    );
    let modules = case.modules().each(|it| it);
    let simulator = Simulator::new(&modules, modules[0].id, Some("clk_i")).expect("one clock");
    let [clear, count] = ["clear_i", "count_o"].map(|it| port(&simulator, it));
    both("resets", simulator, |simulator| {
        let mut seen = Vec::new();
        for bit in [1, 0, 0, 0, 1, 1, 0, 0] {
            simulator.set(clear, &Bits::from_u64(1, false, bit));
            simulator.clock();
            seen.push(simulator.get(count).to_u64().expect("a number"));
        }
        assert_eq!(seen, [0, 0, 1, 2, 0, 0, 0, 1]);
    });
}

/// Where two values feed each other, each is made after what it is made of,
/// whichever of them is read first.
#[test]
fn a_loop_is_computed_in_order() {
    for read in ["low - high", "high - low"] {
        let case = Case::of_text(&format!(
            "module top (input logic up_i, input logic [7:0] a_i, output logic [7:0] y_o);\n  \
             logic [7:0] low, high;\n  \
             assign low = up_i ? a_i : high + 8'd1;\n  \
             assign high = up_i ? low + 8'd2 : a_i;\n  \
             assign y_o = {read};\nendmodule\n",
        ));
        let modules = case.modules().each(|it| it);
        let simulator = Simulator::new(&modules, modules[0].id, None).expect("it settles");
        let [up, a, y] = ["up_i", "a_i", "y_o"].map(|it| port(&simulator, it));
        both("loop", simulator, |simulator| {
            for (is_up, given) in [(0, 4), (1, 4), (1, 9), (0, 9), (0, 2), (1, 6)] {
                simulator.set(up, &Bits::from_u64(1, false, is_up));
                simulator.set(a, &Bits::from_u64(8, false, given));
                // Each way the one is that much more than the other.
                let more = match (is_up, read) {
                    (1, "high - low") => 2,
                    (1, _) => 0xfe,
                    (_, "low - high") => 1,
                    _ => 0xff,
                };
                assert_eq!(simulator.get(y).to_u64(), Some(more), "{read}, {given}");
            }
        });
    }
}

/// A divided clock's registers load after those of the clock that makes it,
/// so that they see what those hold then, and one of the falling edge half a
/// cycle later.
#[test]
fn a_register_is_a_clock() {
    let case = Case::of_text(
        "module top (input logic clk_i, rst_ni, output logic [3:0] count_o, slow_o, late_o);\n  \
         always_ff @(posedge clk_i or negedge rst_ni)\n    \
         if (!rst_ni) count_o <= '0; else count_o <= count_o + 1'b1;\n  \
         always_ff @(posedge count_o[1]) slow_o <= count_o;\n  \
         always_ff @(negedge clk_i) late_o <= count_o;\nendmodule\n",
    );
    let modules = case.modules().each(|it| it);
    let simulator = Simulator::new(&modules, modules[0].id, Some("clk_i")).expect("no gap");
    assert!(!simulator.by_cycles());
    let [reset, count, slow, late] =
        ["rst_ni", "count_o", "slow_o", "late_o"].map(|it| port(&simulator, it));
    both("divided", simulator, |simulator| {
        let mut seen = Vec::new();
        for cycle in 0..8 {
            simulator.set(reset, &Bits::from_u64(1, false, u64::from(cycle > 0)));
            simulator.clock();
            seen.push([count, slow, late].map(|it| simulator.get(it).to_u64().expect("a number")));
        }
        assert_eq!(seen[2..6], [[2, 2, 2], [3, 2, 3], [4, 2, 4], [5, 2, 5]]);
        assert_eq!(seen[6..], [[6, 6, 6], [7, 6, 7]]);
    });
}

/// Instances that share their code do what a copy each does: `stage`s that are
/// given another constant, that a value passes through in one cycle in either
/// direction, or whose clock is gated, `turn`s that each give the other what it
/// is made of, though never both at once, and `keep`s that are reset to another
/// constant, by a register of what they are in.
#[test]
fn instances_share_their_code() {
    let case = Case::of_text(
        "module stage (input logic clk_i, rst_ni, input logic [7:0] id_i, up_i, down_i,\n  \
         output logic [7:0] up_o, down_o, held_o);\n  \
         always_ff @(posedge clk_i or negedge rst_ni)\n    \
         if (!rst_ni) held_o <= '0; else held_o <= up_i ^ down_i;\n  \
         assign up_o = up_i + id_i;\n  assign down_o = down_i + held_o;\nendmodule\n\
         module turn (input logic clk_i, on_i, input logic [7:0] d_i, output logic [7:0] q_o, last_o);\n  \
         assign q_o = on_i ? d_i + 8'd3 : 8'd1;\n  always_ff @(posedge clk_i) last_o <= d_i;\n\
         endmodule\n\
         module keep (input logic clk_i, rst_i, input logic [7:0] id_i, d_i, output logic [7:0] q_o);\n  \
         always_ff @(posedge clk_i or posedge rst_i) if (rst_i) q_o <= id_i; else q_o <= d_i;\n\
         endmodule\n\
         module top (input logic clk_i, rst_ni, en_i, input logic [7:0] a_i, b_i,\n  \
         output logic [7:0] up_o, down_o, output logic [3:0][7:0] held_o, output logic [1:0][7:0] q_o,\n  \
         output logic [7:0] turn_o, last_o);\n  \
         logic [1:0][7:0] turned, last;\n  \
         turn u_there (.clk_i, .on_i(en_i), .d_i(turned[1]), .q_o(turned[0]), .last_o(last[0]));\n  \
         turn u_back (.clk_i, .on_i(!en_i), .d_i(turned[0]), .q_o(turned[1]), .last_o(last[1]));\n  \
         assign turn_o = turned[0] - turned[1];\n  assign last_o = last[0] + last[1];\n  \
         logic [4:0][7:0] up, down;\n  logic gated, open, clear;\n  \
         always_latch if (!clk_i) open = en_i;\n  assign gated = clk_i & open;\n  \
         always_ff @(posedge clk_i) clear <= a_i[0];\n  \
         assign up[0] = a_i;\n  assign down[4] = b_i;\n  \
         assign up_o = up[4];\n  assign down_o = down[0];\n  \
         for (genvar i = 0; i < 4; i++) begin : gen_stage\n    \
         stage u_stage (.clk_i(i[0] ? gated : clk_i), .rst_ni, .id_i(8'(i / 2)), .up_i(up[i]),\n      \
         .down_i(down[i+1]), .up_o(up[i+1]), .down_o(down[i]), .held_o(held_o[i]));\n  end\n  \
         for (genvar i = 0; i < 2; i++) begin : gen_keep\n    \
         keep u_keep (.clk_i, .rst_i(clear), .id_i(8'(i + 5)), .d_i(up[i+2]), .q_o(q_o[i]));\n  \
         end\nendmodule\n",
    );
    let modules = case.modules().each(|it| it);
    let top = modules.iter().find(|it| !it.instances.is_empty());
    let top = top.expect("the top").id;
    let made = |least| Simulator::sharing(&modules, top, Some("clk_i"), least).expect("one clock");
    let run = |simulator: &mut Simulator| -> Vec<Vec<Bits>> {
        simulator.fill(Bit::Zero);
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let ports = simulator.ports().to_vec();
        let mut seen = Vec::new();
        for _ in 0..200 {
            for (at, port) in ports.iter().enumerate().filter(|(_, it)| it.input) {
                // Its reset is seldom active.
                let is_reset = port.name == "rst_ni" && random.next() % 8 > 0;
                let value = match is_reset {
                    true => Bits::from_u64(1, false, 1),
                    false => random.bits(port.width),
                };
                simulator.set(at, &value);
            }
            let outputs = (0..ports.len()).filter(|&at| !ports[at].input);
            seen.push(outputs.map(|at| simulator.get(at)).collect());
            simulator.clock();
        }
        seen
    };
    let copies = run(&mut made(u64::MAX));
    both("shared", made(0), |simulator| {
        assert_eq!(run(simulator), copies)
    });
}

/// A long run goes on with faster code of its own accord, unless it is told not
/// to, and computes the same all the while: with one clock, and with one that
/// a register makes.
#[test]
fn a_long_run_makes_itself_faster() {
    for slow in ["clk_i", "state[3]"] {
        let case = Case::of_text(&format!(
            "module top (input logic clk_i, input logic [31:0] d_i, output logic [31:0] q_o);\n  \
             logic [31:0] state, other;\n  \
             always_ff @(posedge clk_i) state <= {{state[30:0], ^(state & 32'h80200003)}} ^ d_i;\n  \
             always_ff @(posedge {slow}) other <= other * 5 + state;\n  \
             assign q_o = state ^ other;\nendmodule\n"
        ));
        let modules = case.modules().each(|it| it);
        let made = || Simulator::new(&modules, modules[0].id, Some("clk_i")).expect("no gap");
        let (mut simulator, mut plain) = (made(), made());
        plain.profile(false);
        let [d, q] = ["d_i", "q_o"].map(|it| port(&simulator, it));
        let begun = Instant::now();
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut left = 1000;
        while left > 0 {
            let given = random.bits(32);
            for simulator in [&mut simulator, &mut plain] {
                simulator.set(d, &given);
                simulator.clock();
            }
            assert_eq!(simulator.words(q), plain.words(q), "{slow}");
            left -= u32::from(simulator.is_profiled());
            assert!(begun.elapsed().as_secs() < 60, "{slow}: it is as it was");
        }
        assert!(!plain.is_profiled());
    }
}

/// Gives `check` the simulator as it is, on several threads, as it records, and
/// then through C, but on Windows, whose compiler takes other arguments. `name` is that of the
/// test.
fn both(name: &str, mut simulator: Simulator, mut check: impl FnMut(&mut Simulator)) {
    check(&mut simulator);
    for seed in 1..=4 {
        simulator.shuffle(3, seed);
        check(&mut simulator);
    }
    simulator.record();
    check(&mut simulator);
    if cfg!(unix) {
        let dir = Fixture::new(&format!("sim-{name}"));
        simulator
            .optimize(Some(dir.path()))
            .expect("C that compiles");
        check(&mut simulator);
    }
}

/// The place of the port `name`.
fn port(simulator: &Simulator, name: &str) -> usize {
    let mut ports = simulator.ports().iter();
    ports.position(|it| it.name == name).expect("a port")
}

/// Why the simulator refuses each of these.
#[test]
fn refuses_what_it_would_get_wrong() {
    let refused = |clock: Option<&str>, body: &str| -> String {
        let text = format!(
            "package p; int seen; endpackage\n\
             module top (input logic clk_i, rst_i, input logic [3:0] d_i, output logic [3:0] q_o);\n\
             {body}\nendmodule\n"
        );
        let case = Case::of_text(&text);
        let modules = case.modules().each(|it| it);
        let refused = match Simulator::new(&modules, modules[0].id, clock) {
            Ok(_) => return "nothing".to_string(),
            Err(refused) => refused,
        };
        let said: Vec<String> = refused.iter().map(|it| it.to_string()).collect();
        said.join("; ")
    };
    let clk = Some("clk_i");
    for (clock, body, why) in [
        (Some("clk"), "", "it has no input `clk` of one bit"),
        (
            clk,
            "always_ff @(posedge clk_i or posedge rst_i) if (rst_i) q_o <= d_i; else q_o <= '0;",
            "an asynchronous reset to a value that is no constant",
        ),
        (clk, "buf (q_o[0], d_i[0]);", "astli does not lower a gate"),
        (
            clk,
            "assign q_o = d_i;\nassign q_o[0] = rst_i;",
            "more than one thing drives `q_o`",
        ),
        (
            clk,
            "below u_below (.d_i, .q_o);",
            "nothing declares the module `below`",
        ),
        (
            clk,
            "always @(posedge clk_i) p::seen = $urandom;",
            "a call only simulation runs is no hardware",
        ),
        // It changes nothing, whatever it says.
        (
            clk,
            "int n;\nalways @(posedge clk_i) begin n = $urandom; if (p::seen > n) $display(n); end",
            "nothing",
        ),
    ] {
        assert_eq!(refused(clock, body), why, "{body}");
    }
}

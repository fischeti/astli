//! What the simulator gives for every operation is held to the constant that
//! the word IR folds it to, and for whole modules, by the tests whose names
//! begin with `verilator_`, to Verilator.

mod operations;
mod verilator;

use std::path::PathBuf;
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::{Build, Session};
use astli_sema::{Bits, Built, Design, Elaboration, lower};
use astli_sim::Simulator;

/// A design elaborated from its top.
struct Case {
    elaboration: Elaboration,
    built: Built,
}

impl Case {
    fn of_text(text: &str) -> Case {
        let mut session = Session::new();
        let file = session.add("top.sv", text.into());
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        Case::new(vec![Arc::new(lower(&parsed))], "top")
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
    let mut simulator = Simulator::new(&modules, modules[0].id, Some("clk_i")).expect("one clock");
    let [clear, count] = ["clear_i", "count_o"].map(|it| port(&simulator, it));
    let mut seen = Vec::new();
    for bit in [1, 0, 0, 0, 1, 1, 0, 0] {
        simulator.set(clear, &Bits::from_u64(1, false, bit));
        simulator.clock();
        seen.push(simulator.get(count).to_u64().expect("a number"));
    }
    assert_eq!(seen, [0, 0, 1, 2, 0, 0, 0, 1]);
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
            "module top (input logic clk_i, rst_i, input logic [3:0] d_i, output logic [3:0] q_o);\n\
             {body}\nendmodule\n"
        );
        let case = Case::of_text(&text);
        let modules = case.modules().each(|it| it);
        let refused = match Simulator::new(&modules, modules[0].id, clock) {
            Ok(_) => panic!("it is simulated: {body}"),
            Err(refused) => refused,
        };
        let said: Vec<String> = refused.iter().map(|it| it.to_string()).collect();
        said.join("; ")
    };
    let clk = Some("clk_i");
    for (clock, body, why) in [
        (Some("clk"), "", "it has no input `clk` of one bit"),
        (
            None,
            "always_ff @(posedge clk_i) q_o <= d_i;",
            "a register is not clocked by the rising edge of the clock",
        ),
        (
            clk,
            "always_ff @(negedge clk_i) q_o <= d_i;",
            "a register is not clocked by the rising edge of the clock",
        ),
        (
            clk,
            "always_ff @(posedge rst_i) q_o <= d_i;",
            "a register is not clocked by the rising edge of the clock",
        ),
        (
            clk,
            "always_latch if (rst_i) q_o = d_i;",
            "a latch that is not open whenever the clock is low",
        ),
        // The enable rises after the clock has.
        (
            clk,
            "logic on;\nalways_ff @(posedge clk_i) on <= rst_i;\n\
             wire gated = clk_i & on;\nalways_ff @(posedge gated) q_o <= d_i;",
            "a register's clock is gated by what may change while the clock is high",
        ),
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
    ] {
        assert_eq!(refused(clock, body), why, "{body}");
    }
}

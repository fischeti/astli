//! Clocks and resets followed through a hierarchy. Assignments and
//! instances are lowered, and each process is replaced by the register or
//! the latch it says, made by hand.

use astli_ir::{Bits, Domains, Edge, Module, NodeKind, Op, Reset, Source, Value, ValueId};
use expect_test::{Expect, expect};

use crate::Case;

/// A register or a latch, by the names of the signals it takes and drives.
struct Made {
    /// The definition it stands in.
    of: &'static str,
    drives: &'static str,
    /// A register's clock and its edge, or a latch's enable.
    clock: (&'static str, Option<Edge>),
    data: &'static str,
    enable: Option<&'static str>,
    /// Its asynchronous reset, whose value is this in each bit.
    reset: Option<(&'static str, Edge, bool)>,
}

fn reg(of: &'static str, drives: &'static str, clock: &'static str, data: &'static str) -> Made {
    Made {
        of,
        drives,
        clock: (clock, Some(Edge::Pos)),
        data,
        enable: None,
        reset: None,
    }
}

fn latch(of: &'static str, drives: &'static str, enable: &'static str, data: &'static str) -> Made {
    Made {
        clock: (enable, None),
        ..reg(of, drives, enable, data)
    }
}

impl Made {
    /// Reset to 0 while `signal` is low.
    fn reset(self, signal: &'static str) -> Made {
        Made {
            reset: Some((signal, Edge::Neg, false)),
            ..self
        }
    }
}

fn value(module: &mut Module, width: u64, op: Op, source: Source) -> ValueId {
    module.values.push(Value { op, width, source });
    ValueId::new(module.values.len() - 1)
}

fn read(module: &mut Module, name: &str, source: Source) -> ValueId {
    let signal = crate::by_hand::signal(module, name);
    let width = module[signal].width().expect("a width");
    value(module, width, Op::Read { signal, low: 0 }, source)
}

/// Puts `made` in place of the process that drives what it does.
fn replace(module: &mut Module, made: &Made) {
    let signal = crate::by_hand::signal(module, made.drives);
    let place = (module.nodes.iter())
        .position(|node| {
            matches!(node.kind, NodeKind::Opaque(_))
                && matches!(&node.uses.writes[..], [part] if part.signal == signal)
        })
        .unwrap_or_else(|| panic!("a process drives {} alone", made.drives));
    let source = module.nodes[place].source;
    let clock = read(module, made.clock.0, source);
    let data = read(module, made.data, source);
    let enable = made.enable.map(|name| read(module, name, source));
    let reset = made.reset.map(|(name, edge, bit)| Reset {
        signal: read(module, name, source),
        edge,
        value: {
            let width = module[data].width;
            let bits = astli_sema::Bits::filled(width as u32, false, bit.into());
            value(module, width, Op::Constant(bits), source)
        },
    });
    module.nodes[place].kind = match made.clock.1 {
        None => NodeKind::Latch {
            enable: clock,
            data,
        },
        Some(edge) => NodeKind::Reg {
            clock,
            edge,
            enable,
            data,
            reset,
        },
    };
    module.nodes[place].uses.writes[0].bits = Bits::All;
}

fn check(text: &str, made: &[Made], expected: Expect) {
    let case = Case::new("domains.sv", text.to_string());
    let modules = case.modules();
    let domains = Domains::of(&modules, |id| {
        let mut module = modules.lower(id);
        let design = case.elaboration.design();
        let name = &design.symbol(module.definition).name.text;
        for made in made.iter().filter(|made| *made.of == **name) {
            replace(&mut module, made);
        }
        module
    });
    expected.assert_eq(&domains.dump(&modules, &|source| case.place(source.span)));
}

/// A clock through a gate, a divider, an inverter and a mux, each a module
/// of its own, to registers in the module that instantiates them.
#[test]
fn clocks_are_followed_through_cells() {
    let text = "
module gate (input logic clk_i, en_i, test_i, output logic clk_o);
  logic en_q, open, en;
  assign open = ~clk_i;
  assign en = en_i | test_i;
  always_latch if (open) en_q = en;
  assign clk_o = clk_i & en_q;
endmodule
module divide (input logic clk_i, rst_ni, output logic clk_o);
  logic next;
  assign next = ~clk_o;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) clk_o <= '0; else clk_o <= next;
endmodule
module invert (input logic clk_i, output logic clk_o);
  assign clk_o = !clk_i;
endmodule
module mux (input logic clk0_i, clk1_i, sel_i, output logic clk_o);
  assign clk_o = sel_i ? clk1_i : clk0_i;
endmodule
module top (
  input logic clk_i, ext_i, rst_ni, en_i, test_i, sel_i, d_i,
  output logic plain_o, gated_o, slow_o, late_o, either_o
);
  logic en_q, gated, slow, inverted, chosen;
  gate u_gate (.clk_i, .en_i(en_q), .test_i, .clk_o(gated));
  divide u_divide (.clk_i, .rst_ni, .clk_o(slow));
  invert u_invert (.clk_i(gated), .clk_o(inverted));
  mux u_mux (.clk0_i(clk_i), .clk1_i(ext_i), .sel_i, .clk_o(chosen));
  always_ff @(posedge clk_i) en_q <= en_i;
  always_ff @(posedge clk_i) plain_o <= d_i;
  always_ff @(posedge gated) gated_o <= plain_o;
  always_ff @(posedge slow) slow_o <= gated_o;
  always_ff @(posedge inverted) late_o <= slow_o;
  always_ff @(posedge chosen) either_o <= late_o;
endmodule
";
    let made = [
        latch("gate", "en_q", "open", "en"),
        reg("divide", "clk_o", "clk_i", "next").reset("rst_ni"),
        reg("top", "en_q", "clk_i", "en_i"),
        reg("top", "plain_o", "clk_i", "d_i"),
        reg("top", "gated_o", "gated", "plain_o"),
        reg("top", "slow_o", "slow", "gated_o"),
        reg("top", "late_o", "inverted", "slow_o"),
        reg("top", "either_o", "chosen", "late_o"),
    ];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_i, ext_i, sel_i
          resets rst_ni
        module gate at top.u_gate
          clocks clk_i
        module divide at top.u_divide
          clocks clk_i
          resets rst_ni
        module invert at top.u_invert
        module mux at top.u_mux
        reg en_q at 30:3
          clock posedge clk_i
          from en_i
        reg plain_o at 31:3
          clock posedge clk_i
          from d_i
        reg gated_o at 32:3
          clock posedge clk_i (logic, state)
          from plain_o on posedge clk_i
        reg slow_o at 33:3
          clock edge clk_i (state)
          from gated_o on posedge clk_i (logic, state)
        reg late_o at 34:3
          clock negedge clk_i (logic, state)
          from slow_o on edge clk_i (state)
        reg either_o at 35:3
          clock posedge clk_i (mux), posedge ext_i (mux), edge sel_i (mux, selects)
          from late_o on negedge clk_i (logic, state)
        latch u_gate.en_q at 6:3
          clock negedge clk_i
          from en_q, logic on posedge clk_i
          from test_i, logic
        reg u_divide.clk_o at 12:3
          clock posedge clk_i
          reset negedge rst_ni
          from u_divide.clk_o on posedge clk_i
    "#]],
    );
}

/// A reset through a synchronizer and one gated by software, beside the pin
/// itself, each in a module that only passes it on.
#[test]
fn resets_are_followed_to_what_asserts_them() {
    let text = "
module synchronize (input logic clk_i, rst_ni, output logic rst_no);
  logic [1:0] stages, next;
  assign next = {stages[0], 1'b1};
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) stages <= '0; else stages <= next;
  assign rst_no = stages[1];
endmodule
module unit (input logic clk_i, rst_ni, d_i, output logic q_o);
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) q_o <= '0; else q_o <= d_i;
endmodule
module top (input logic clk_i, rst_ni, d_i, hold_i, output logic [2:0] q_o);
  logic synced, hold_q, gated;
  synchronize u_sync (.clk_i, .rst_ni, .rst_no(synced));
  always_ff @(posedge clk_i) hold_q <= hold_i;
  assign gated = synced & ~hold_q;
  unit u_pin (.clk_i, .rst_ni, .d_i, .q_o(q_o[0]));
  unit u_synced (.clk_i, .rst_ni(synced), .d_i(q_o[0]), .q_o(q_o[1]));
  unit u_gated (.clk_i, .rst_ni(gated), .d_i(q_o[1]), .q_o(q_o[2]));
endmodule
";
    let made = [
        reg("synchronize", "stages", "clk_i", "next").reset("rst_ni"),
        reg("unit", "q_o", "clk_i", "d_i").reset("rst_ni"),
        reg("top", "hold_q", "clk_i", "hold_i"),
    ];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_i
          resets rst_ni
        module synchronize at top.u_sync
          clocks clk_i
          resets rst_ni
        module unit at top.u_pin
          clocks clk_i
          resets rst_ni
        reg hold_q at 16:3
          clock posedge clk_i
          from hold_i
        reg u_sync.stages at 5:3
          clock posedge clk_i
          reset negedge rst_ni
          from u_sync.stages on posedge clk_i
        reg u_pin.q_o at 10:3
          clock posedge clk_i
          reset negedge rst_ni
          from d_i
        reg u_synced.q_o at 10:3
          clock posedge clk_i
          reset negedge rst_ni (state), negedge u_sync.stages
          from u_pin.q_o on posedge clk_i
        reg u_gated.q_o at 10:3
          clock posedge clk_i
          reset posedge hold_q (logic), negedge rst_ni (logic, state), negedge u_sync.stages (logic)
          from u_synced.q_o on posedge clk_i
    "#]],
    );
}

/// Clocks and data side by side in one signal are told apart, through the
/// ports of a module that only passes them on, of an array of instances and
/// of a module that gives each of them out of one struct.
#[test]
fn bits_are_followed_each_on_their_own() {
    let text = "
typedef struct packed { logic clk; logic [2:0] data; } lane_t;
module pass (input lane_t [1:0] lanes_i, output lane_t [1:0] lanes_o);
  lane_t [1:0] between;
  assign between = lanes_i;
  assign lanes_o = between;
endmodule
module bits (input logic clk_i, d_i, output logic q_o);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule
module top (
  input logic clk_a_i, clk_b_i, input logic [1:0] a_i, b_i,
  output logic [1:0] first_o, output logic second_o
);
  lane_t [1:0] in, out;
  logic [1:0] clks;
  logic b_q, first;
  assign in = {clk_b_i, b_q, b_i, clk_a_i, 1'b0, a_i};
  pass u_pass (.lanes_i(in), .lanes_o(out));
  assign clks = {out[1].clk, out[0].clk};
  bits u_bits [1:0] (.clk_i(clks), .d_i({out[0].data[0], out[1].data[2]}), .q_o(first_o));
  always_ff @(posedge clk_b_i) b_q <= second_o;
  always_ff @(posedge clk_a_i) second_o <= first;
  assign first = first_o[1];
endmodule
";
    let made = [
        reg("bits", "q_o", "clk_i", "d_i"),
        reg("top", "b_q", "clk_b_i", "second_o"),
        reg("top", "second_o", "clk_a_i", "first"),
    ];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_a_i, clk_b_i
        module pass at top.u_pass
        module bits at top.u_bits
          clocks clk_i
        reg b_q at 22:3
          clock posedge clk_b_i
          from second_o on posedge clk_a_i
        reg second_o at 23:3
          clock posedge clk_a_i
          from u_bits[1].q_o on posedge clk_b_i
        reg u_bits[1].q_o at 9:3
          clock posedge clk_b_i
          from a_i[0]
        reg u_bits[0].q_o at 9:3
          clock posedge clk_a_i
          from b_q on posedge clk_b_i
    "#]],
    );
}

/// What is not lowered depends on all it reads, and is an origin besides: a
/// PLL's two clocks are not one. So is a signal only a testbench drives.
/// Where something else drives a signal, an unknown instance does not.
#[test]
fn what_is_not_lowered_is_an_origin() {
    let text = "
extern module pll (input logic ref_i, output logic fast_o, slow_o);
module leaf (input logic clk_i, d_i, output logic q_o);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule
module top (input logic ref_i, d_i, output logic [3:0] q_o);
  logic fast, slow, bench, made, held;
  pll u_pll (.ref_i, .fast_o(fast), .slow_o(slow));
  vendor_buffer u_buffer (.I(fast), .O(made));
  initial forever #5 bench = ~bench;
  always @(ref_i) held = #1 q_o[0];
  leaf u_fast (.clk_i(fast), .d_i, .q_o(q_o[0]));
  leaf u_slow (.clk_i(slow), .d_i(held), .q_o(q_o[1]));
  leaf u_made (.clk_i(made), .d_i(q_o[1]), .q_o(q_o[2]));
  leaf u_bench (.clk_i(bench), .d_i(q_o[2]), .q_o(q_o[3]));
endmodule
";
    let made = [reg("leaf", "q_o", "clk_i", "d_i")];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks ref_i
        module pll at top.u_pll
        module leaf at top.u_fast
          clocks clk_i
        reg u_fast.q_o at 4:3
          clock edge ref_i (logic, opaque), posedge u_pll.fast_o (opaque)
          from d_i
        reg u_slow.q_o at 4:3
          clock edge ref_i (logic, opaque), posedge u_pll.slow_o (opaque)
          from u_fast.q_o, logic on edge ref_i (logic, opaque), posedge u_pll.fast_o (opaque)
          from ref_i, logic
          from what is not known: node 1 of the top
        reg u_made.q_o at 4:3
          clock edge ref_i (logic, opaque), edge made (logic, opaque), edge u_pll.fast_o (logic, opaque)
          from u_slow.q_o on edge ref_i (logic, opaque), posedge u_pll.slow_o (opaque)
        reg u_bench.q_o at 4:3
          clock posedge bench
          from u_made.q_o on edge ref_i (logic, opaque), edge made (logic, opaque), edge u_pll.fast_o (logic, opaque)
    "#]],
    );
}

/// A loop of logic, through two modules, and two registers that clock each
/// other, whose clock begins nowhere: each ends.
#[test]
fn loops_end() {
    let text = "
module half (input logic a_i, b_i, output logic y_o);
  assign y_o = a_i | b_i;
endmodule
module top (input logic clk_i, d_i, output logic q_o, a_o, b_o);
  logic there, back, start_q;
  half u_there (.a_i(back), .b_i(start_q), .y_o(there));
  half u_back (.a_i(there), .b_i(1'b0), .y_o(back));
  always_ff @(posedge clk_i) start_q <= d_i;
  always_ff @(posedge clk_i) q_o <= back;
  always_ff @(posedge b_o) a_o <= d_i;
  always_ff @(posedge a_o) b_o <= d_i;
endmodule
";
    let made = [
        reg("top", "start_q", "clk_i", "d_i"),
        reg("top", "q_o", "clk_i", "back"),
        reg("top", "a_o", "b_o", "d_i"),
        reg("top", "b_o", "a_o", "d_i"),
    ];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_i
        module half at top.u_there
        reg start_q at 9:3
          clock posedge clk_i
          from d_i
        reg q_o at 10:3
          clock posedge clk_i
          from start_q, logic on posedge clk_i
        reg a_o at 11:3
          clock nothing
          from d_i
        reg b_o at 12:3
          clock nothing
          from d_i
    "#]],
    );
}

/// A module that holds itself is not known below itself.
#[test]
fn a_module_in_itself_ends() {
    let text = "
module top (input logic clk_i, d_i, output logic q_o);
  logic inner;
  top u_top (.clk_i, .d_i, .q_o(inner));
  always_ff @(posedge clk_i) q_o <= inner;
endmodule
";
    let made = [reg("top", "q_o", "clk_i", "inner")];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_i
        reg q_o at 5:3
          clock posedge clk_i
          from clk_i, logic
          from d_i, logic
          from what is not known: instance 0 of the top
    "#]],
    );
}

/// A constant arm makes a choice a gate, whose select the clock then
/// follows, and an unconnected or a constant clock begins nowhere.
#[test]
fn a_choice_of_a_constant_is_a_gate() {
    let text = "
module leaf (input logic clk_i, d_i, en_i, output logic q_o);
  always_ff @(posedge clk_i) if (en_i) q_o <= d_i;
endmodule
module top (input logic clk_i, en_i, d_i, output logic [4:0] q_o);
  leaf u_and (.clk_i(en_i ? clk_i : 1'b0), .d_i, .en_i, .q_o(q_o[0]));
  leaf u_or (.clk_i(en_i ? 1'b1 : clk_i), .d_i(q_o[0]), .en_i(1'b1), .q_o(q_o[1]));
  leaf u_same (.clk_i(clk_i == 1'b0), .d_i(~q_o[1]), .en_i(1'b1), .q_o(q_o[2]));
  leaf u_tied (.clk_i(1'b1), .d_i(q_o[2]), .en_i(1'b1), .q_o(q_o[3]));
  leaf u_open (.clk_i(), .d_i(q_o[3]), .en_i(q_o[2]), .q_o(q_o[4]));
endmodule
";
    let made = [Made {
        enable: Some("en_i"),
        ..reg("leaf", "q_o", "clk_i", "d_i")
    }];
    check(
        text,
        &made,
        expect![[r#"
        module top at top
          clocks clk_i, en_i
        module leaf at top.u_and
          clocks clk_i
        reg u_and.q_o at 3:3
          clock posedge clk_i (logic), posedge en_i (logic)
          from en_i, logic
          from d_i
        reg u_or.q_o at 3:3
          clock posedge clk_i (logic), posedge en_i (logic)
          from u_and.q_o on posedge clk_i (logic), posedge en_i (logic)
        reg u_same.q_o at 3:3
          clock negedge clk_i
          from u_or.q_o on posedge clk_i (logic), posedge en_i (logic)
        reg u_tied.q_o at 3:3
          clock nothing
          from u_same.q_o on negedge clk_i
        reg u_open.q_o at 3:3
          clock nothing
          from u_tied.q_o on nothing
          from u_same.q_o, logic on negedge clk_i
    "#]],
    );
}

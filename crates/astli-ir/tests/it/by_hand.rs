//! The printer and the comparison on graphs made by hand: each is of a
//! source it says the same as, or, to see that the comparison finds a
//! mistake, does not.

use astli_ir::{
    Arm, Binary, Bits, Connection, Edge, Link, Module, Node, NodeKind, Op, Part, Printer, Reset,
    SignalId, Source, Uses, Value, ValueId, What,
};
use astli_sema::Driver;
use expect_test::expect;

use crate::{Case, simulate};

/// A module whose values and nodes are given one at a time, in place of
/// what its source lowers to.
struct Hand<'m> {
    module: &'m mut Module,
    source: Source,
}

impl Hand<'_> {
    fn new(module: &mut Module) -> Hand<'_> {
        let source = module.nodes[0].source;
        module.values.clear();
        module.nodes.clear();
        Hand { module, source }
    }

    fn signal(&self, name: &str) -> SignalId {
        let found = (self.module.signals.iter()).position(|signal| &*signal.name == name);
        SignalId::new(found.unwrap_or_else(|| panic!("no signal {name}")))
    }

    fn value(&mut self, width: u64, op: Op) -> ValueId {
        self.module.values.push(Value {
            op,
            width,
            source: self.source,
        });
        ValueId::new(self.module.values.len() - 1)
    }

    fn read(&mut self, name: &str) -> ValueId {
        let signal = self.signal(name);
        let width = self.module[signal].width().expect("a width");
        self.value(width, Op::Read { signal, low: 0 })
    }

    /// The eight bits of `a` from `low` up.
    fn element(&mut self, low: u64) -> ValueId {
        let signal = self.signal("a");
        self.value(8, Op::Read { signal, low })
    }

    fn constant(&mut self, width: u32, value: u64) -> ValueId {
        let value = astli_sema::Bits::from_u64(width, false, value);
        self.value(u64::from(width), Op::Constant(value))
    }

    fn binary(&mut self, op: Binary, lhs: ValueId, rhs: ValueId) -> ValueId {
        let compares = matches!(
            op,
            Binary::Eq | Binary::Ne | Binary::LtU | Binary::LtS | Binary::LeU | Binary::LeS
        );
        let width = if compares { 1 } else { self.module[lhs].width };
        self.value(width, Op::Binary { op, lhs, rhs })
    }

    fn mux(&mut self, select: ValueId, then: ValueId, other: ValueId) -> ValueId {
        let width = self.module[then].width;
        let arms = vec![Arm { select, then }];
        self.value(
            width,
            Op::Mux {
                arms,
                other,
                unique: false,
            },
        )
    }

    fn part(&self, name: &str, bits: Bits) -> Part {
        Part {
            signal: self.signal(name),
            bits,
            certain: true,
        }
    }

    fn drive(&mut self, name: &str, bits: Bits, kind: NodeKind) {
        let writes = vec![self.part(name, bits)];
        self.module.nodes.push(Node {
            kind,
            what: What::Assign,
            driver: Driver::Other,
            source: self.source,
            uses: Uses {
                reads: Vec::new(),
                writes,
                ..Uses::default()
            },
        });
    }

    fn assign(&mut self, name: &str, value: ValueId) {
        self.drive(name, Bits::All, NodeKind::Assign(value));
    }

    fn link(&mut self, instance: usize, port: &str, link: Link) {
        let connections = &mut self.module.instances[instance].connections;
        let found = connections.iter_mut().find(|it| &*it.port == port);
        let connection: &mut Connection = found.expect("the port is connected");
        connection.link = link;
    }
}

/// Compares the modules of `text` as `make` makes them, and gives each by
/// its path. Each output must be compared in some sample, so that nothing
/// passes for being undefined throughout.
fn compare(
    name: &str,
    text: &str,
    make: impl Fn(&str, &mut Module),
) -> Vec<(String, Vec<simulate::Output>)> {
    let case = Case::new(&format!("{name}.sv"), text.to_string());
    let graph = case.modules();
    let mut modules = graph.each(|module| module);
    for module in &mut modules {
        make(graph.path(module.id), module);
    }
    (simulate::compare(&case, &graph, &modules).into_iter())
        .map(|(path, compared)| {
            let outputs = compared.unwrap_or_else(|why| panic!("{path}: {why}"));
            for output in &outputs {
                let name = &output.name;
                assert!(output.compared > 0, "{path}: `{name}` is never defined");
            }
            (path, outputs)
        })
        .collect()
}

fn agree(name: &str, text: &str, make: impl Fn(&str, &mut Module)) {
    for (path, outputs) in compare(name, text, make) {
        for output in outputs {
            assert_eq!(output.difference, None, "{path}");
        }
    }
}

const BINARY: [(&str, Binary); 19] = [
    ("a & b", Binary::And),
    ("a | b", Binary::Or),
    ("a ^ b", Binary::Xor),
    ("a + b", Binary::Add),
    ("a - b", Binary::Sub),
    ("a * b", Binary::Mul),
    ("a / b", Binary::DivU),
    ("$signed(a) / $signed(b)", Binary::DivS),
    ("a % b", Binary::RemU),
    ("$signed(a) % $signed(b)", Binary::RemS),
    ("a << b", Binary::Shl),
    ("a >> b", Binary::ShrU),
    ("$signed(a) >>> b", Binary::ShrS),
    ("a == b", Binary::Eq),
    ("a != b", Binary::Ne),
    ("a < b", Binary::LtU),
    ("$signed(a) < $signed(b)", Binary::LtS),
    ("a <= b", Binary::LeU),
    ("$signed(a) <= $signed(b)", Binary::LeS),
];

/// Every operation on two words, at widths Verilator holds differently and
/// at one bit, where a sign is all there is. The operands are narrow or
/// close to each other often enough that a shift is short and two are equal.
#[test]
fn verilator_binary_operations() {
    let widths = [1, 7, 32, 64, 100];
    let mut text = String::from("module top (input logic [99:0] x, y, input logic near");
    for width in widths {
        for index in 0..BINARY.len() {
            text += &format!(", output logic [{}:0] o_{width}_{index}", width - 1);
        }
    }
    text += ");\n";
    for width in widths {
        text += &format!(
            "  wire [{0}:0] a_{width} = x[{0}:0];\n  wire [{0}:0] b_{width} = near ? {width}'(y[2:0]) : y[{0}:0];\n",
            width - 1
        );
        for (index, (spelled, _)) in BINARY.iter().enumerate() {
            let spelled =
                (spelled.replace('a', &format!("a_{width}"))).replace('b', &format!("b_{width}"));
            text += &format!("  assign o_{width}_{index} = {spelled};\n");
        }
    }
    text += "endmodule\n";
    agree("binary", &text, |_, module| {
        let mut hand = Hand::new(module);
        let (x, y, near) = (hand.read("x"), hand.read("y"), hand.read("near"));
        let small = hand.value(3, Op::Extract { of: y, low: 0 });
        for width in widths {
            let a = hand.value(width, Op::Extract { of: x, low: 0 });
            let wide = hand.value(width, Op::Extract { of: y, low: 0 });
            let narrow = match width.checked_sub(3) {
                None => hand.value(width, Op::Extract { of: small, low: 0 }),
                Some(above) => {
                    let zeros = hand.constant(above as u32, 0);
                    hand.value(width, Op::Concat(vec![zeros, small]))
                }
            };
            let b = hand.mux(near, narrow, wide);
            hand.assign(&format!("a_{width}"), a);
            hand.assign(&format!("b_{width}"), b);
            for (index, (_, op)) in BINARY.into_iter().enumerate() {
                let mut value = hand.binary(op, a, b);
                if hand.module[value].width < width {
                    let zeros = hand.constant(width as u32 - 1, 0);
                    value = hand.value(width, Op::Concat(vec![zeros, value]));
                }
                hand.assign(&format!("o_{width}_{index}"), value);
            }
        }
    });
}

/// Selects at a value, and what they need where the word is narrower than
/// what is selected, a bit alone or a constant.
#[test]
fn verilator_words() {
    let text = "
module top (
  input logic [11:0] a, input logic [3:0] i, input logic [2:0] w, input logic b,
  output logic inverted, parity, picked, alone, table_o,
  output logic [3:0] nibble, sliced, over,
  output logic [11:0] put, put_bit, cut, filled, chosen,
  output logic put_alone,
  output logic [19:0] joined
);
  localparam logic [15:0] TABLE = 16'h8e31;
  assign inverted = ~b;
  assign parity = ^a;
  assign picked = a[i];
  assign alone = i == 0 ? b : 1'bx;
  assign table_o = TABLE[i];
  assign nibble = a[i +: 4];
  assign sliced = a[8:5];
  assign over = {1'bx, w} >> i;
  always_comb begin
    put = a;
    put[i +: 3] = w;
    put_bit = a;
    put_bit[i] = b;
    cut = a >> 1;
    for (int k = 0; k < 14; k++)
      if (32'(i) + k < 12) cut[32'(i) + k] = (14'(a) ^ 14'h2a5a) >> k;
    put_alone = i == 0 ? w[1] : b;
  end
  assign filled = b ? 'x : a;
  always_comb
    if (b) chosen = a;
    else if (^a) chosen = a >> 1;
    else if (w[0]) chosen = '1;
    else chosen = '0;
  assign joined = {w[2], {4{b}}, a, 3'b101};
endmodule
";
    let found = compare("words", text, |_, module| {
        let mut hand = Hand::new(module);
        let [a, i, w, b] = ["a", "i", "w", "b"].map(|name| hand.read(name));
        let not = hand.value(1, Op::Not(b));
        hand.assign("inverted", not);
        let parity = hand.value(1, Op::Parity(a));
        hand.assign("parity", parity);
        let table = hand.constant(16, 0x8e31);
        for (name, width, of) in [
            ("picked", 1, a),
            ("alone", 1, b),
            ("table_o", 1, table),
            ("nibble", 4, a),
            ("over", 4, w),
        ] {
            let value = hand.value(width, Op::Pick { of, at: i, row: 1 });
            hand.assign(name, value);
        }
        let sliced = Op::Read {
            signal: hand.signal("a"),
            low: 5,
        };
        let sliced = hand.value(4, sliced);
        hand.assign("sliced", sliced);
        let (two, one) = (hand.constant(2, 0), hand.constant(1, 0));
        let long = hand.value(14, Op::Concat(vec![two, a]));
        let mask = hand.constant(14, 0x2a5a);
        let long = hand.binary(Binary::Xor, long, mask);
        let shifted = hand.value(11, Op::Extract { of: a, low: 1 });
        let shifted = hand.value(12, Op::Concat(vec![one, shifted]));
        for (name, width, of, with) in [
            ("put", 12, a, w),
            ("put_bit", 12, a, b),
            ("cut", 12, shifted, long),
            ("put_alone", 1, b, w),
        ] {
            let mut with = with;
            if name == "put_alone" {
                with = hand.value(2, Op::Extract { of: w, low: 1 });
            }
            let value = hand.value(
                width,
                Op::Put {
                    of,
                    at: i,
                    row: 1,
                    low: 0,
                    with,
                },
            );
            hand.assign(name, value);
        }
        let undef = hand.value(12, Op::Undef);
        let some = hand.mux(b, undef, a);
        hand.assign("filled", some);
        let first = hand.value(1, Op::Extract { of: w, low: 0 });
        let (ones, zeros) = (hand.constant(12, 0xfff), hand.constant(12, 0));
        // Two conditions may hold at once, and the first then counts.
        let arms = [(b, a), (parity, shifted), (first, ones)];
        let arms = arms.map(|(select, then)| Arm { select, then }).to_vec();
        let chosen = hand.value(
            12,
            Op::Mux {
                arms,
                other: zeros,
                unique: false,
            },
        );
        hand.assign("chosen", chosen);
        let top = Op::Read {
            signal: hand.signal("w"),
            low: 2,
        };
        let top = hand.value(1, top);
        let five = hand.constant(3, 5);
        let joined = hand.value(20, Op::Concat(vec![top, b, b, b, b, a, five]));
        hand.assign("joined", joined);
    });
    for output in &found[0].1 {
        assert_eq!(output.difference, None);
        let some = ["picked", "alone", "nibble", "over", "filled"].contains(&&*output.name);
        assert_eq!(output.undefined > 0, some, "`{}`", output.name);
    }
}

/// A register and a latch of each kind, one clocked by another. The graph
/// has two drivers for the parts of `parts_o`, which older versions of
/// Verilator refuse in the source.
const STATE: &str = "
module top (
  input logic clk_i, rst_ni, clear_i, en_i,
  input logic [7:0] d_i,
  output logic [7:0] loaded_o, plain_o, held_o, count_o,
  output logic [3:0] parts_o,
  output logic [7:0] slow_o
);
  logic half;
  logic [1:0] low;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) loaded_o <= 8'h5a;
    else if (en_i) loaded_o <= d_i;
  always_ff @(negedge clk_i) plain_o <= loaded_o;
  always_latch if (en_i) held_o = d_i;
  always_ff @(posedge clk_i or posedge clear_i)
    if (clear_i) count_o <= '0;
    else count_o <= count_o + 8'd1;
  always_ff @(posedge clk_i) low <= d_i[1:0];
  assign parts_o = {loaded_o[1:0], low};
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) half <= 1'b0;
    else half <= ~half;
  always_ff @(posedge half) slow_o <= count_o;
endmodule
";

fn state(module: &mut Module) {
    let mut hand = Hand::new(module);
    let [clk, rst, clear, en] = ["clk_i", "rst_ni", "clear_i", "en_i"].map(|name| hand.read(name));
    let [d, loaded, count, half] = ["d_i", "loaded_o", "count_o", "half"].map(|it| hand.read(it));
    let [preset, zero, one] = [0x5a, 0, 1].map(|value| hand.constant(8, value));
    let low = hand.constant(1, 0);
    let next = hand.binary(Binary::Add, count, one);
    let toggled = hand.value(1, Op::Not(half));
    let reg = |clock, edge, enable, data, reset: Option<(ValueId, Edge, ValueId)>| NodeKind::Reg {
        clock,
        edge,
        enable,
        data,
        reset: reset.map(|(signal, edge, value)| Reset {
            signal,
            edge,
            value,
        }),
    };
    let preset = Some((rst, Edge::Neg, preset));
    let load = reg(clk, Edge::Pos, Some(en), d, preset);
    hand.drive("loaded_o", Bits::All, load);
    let plain = reg(clk, Edge::Neg, None, loaded, None);
    hand.drive("plain_o", Bits::All, plain);
    let held = NodeKind::Latch {
        enable: en,
        data: d,
    };
    hand.drive("held_o", Bits::All, held);
    let counted = reg(clk, Edge::Pos, None, next, Some((clear, Edge::Pos, zero)));
    hand.drive("count_o", Bits::All, counted);
    let two = hand.value(2, Op::Extract { of: d, low: 0 });
    hand.drive(
        "parts_o",
        Bits::Range(0..2),
        reg(clk, Edge::Pos, None, two, None),
    );
    let two = hand.value(2, Op::Extract { of: loaded, low: 0 });
    hand.drive("parts_o", Bits::Range(2..4), NodeKind::Assign(two));
    let halved = reg(clk, Edge::Pos, None, toggled, Some((rst, Edge::Neg, low)));
    hand.drive("half", Bits::All, halved);
    hand.drive("slow_o", Bits::All, reg(half, Edge::Pos, None, count, None));
}

#[test]
fn state_as_verilog() {
    let case = Case::new("state.sv", STATE.to_string());
    let graph = case.modules();
    let mut module = graph.each(|module| module).remove(0);
    state(&mut module);
    // What an `initial` writes is left out, and said to be.
    let mut initial = module.nodes[0].clone();
    initial.kind = NodeKind::Simulation;
    initial.what = What::Initial;
    module.nodes.push(initial);
    let printed = Printer::new(&graph).print(&module).expect("nothing opaque");
    assert_eq!(printed.left_out.len(), 1);
    expect![[r#"
        module top (
          input wire clk_i,
          input wire rst_ni,
          input wire clear_i,
          input wire en_i,
          input wire [7:0] d_i,
          output wire [7:0] loaded_o,
          output wire [7:0] plain_o,
          output wire [7:0] held_o,
          output wire [7:0] count_o,
          output wire [3:0] parts_o,
          output wire [7:0] slow_o
        );
          wire half;
          wire [1:0] low;
          wire [7:0] v12 = count_o + 8'h1;
          wire v13 = ~half;
          wire [1:0] v14 = d_i[1:0];
          wire [1:0] v15 = loaded_o[1:0];
          reg [7:0] r0;
          always @(posedge clk_i or negedge rst_ni)
            if (!rst_ni) r0 <= 8'h5a;
            else if (en_i) r0 <= d_i;
          assign loaded_o = r0;
          reg [7:0] r1;
          always @(negedge clk_i)
            r1 <= loaded_o;
          assign plain_o = r1;
          reg [7:0] r2;
          always @*
            if (en_i) r2 = d_i;
          assign held_o = r2;
          reg [7:0] r3;
          always @(posedge clk_i or posedge clear_i)
            if (clear_i) r3 <= 8'h0;
            else r3 <= v12;
          assign count_o = r3;
          reg [1:0] r4;
          always @(posedge clk_i)
            r4 <= v14;
          assign parts_o[1:0] = r4;
          assign parts_o[3:2] = v15;
          reg r6;
          always @(posedge clk_i or negedge rst_ni)
            if (!rst_ni) r6 <= 1'h0;
            else r6 <= v13;
          assign half = r6;
          reg [7:0] r7;
          always @(posedge half)
            r7 <= count_o;
          assign slow_o = r7;
        endmodule
    "#]]
    .assert_eq(&printed.text);
}

#[test]
fn verilator_state() {
    agree("state", STATE, |_, module| state(module));
}

/// The comparison finds a register at the wrong edge, a reset at the wrong
/// level and an enable left out, and nothing else.
#[test]
fn verilator_mistakes_are_found() {
    let found = compare("mistakes", STATE, |_, module| {
        state(module);
        let mut wrong = 0;
        for node in &mut module.nodes {
            let written = &module.signals[node.uses.writes[0].signal.index()].name;
            match (&**written, &mut node.kind) {
                ("loaded_o", NodeKind::Reg { enable, .. }) => *enable = None,
                ("plain_o", NodeKind::Reg { edge, .. }) => *edge = Edge::Pos,
                (
                    "count_o",
                    NodeKind::Reg {
                        reset: Some(reset), ..
                    },
                ) => reset.edge = Edge::Neg,
                _ => continue,
            }
            wrong += 1;
        }
        assert_eq!(wrong, 3);
    });
    // Two more read what is wrong.
    let wrong: Vec<&str> = (found[0].1.iter())
        .filter(|output| output.difference.is_some())
        .map(|output| &*output.name)
        .collect();
    let expected = ["loaded_o", "plain_o", "count_o", "parts_o", "slow_o"];
    assert_eq!(wrong, expected);
}

/// One definition built twice, an array of instances, an output in two
/// parts, an interface between two modules, names only an escape spells and
/// two an escape makes alike, and a port that is an unpacked array.
const TREE: &str = "
interface bus_if #(parameter int W = 4);
  logic valid;
  logic [W-1:0] data;
  modport out (output valid, data);
  modport in (input valid, data);
endinterface

module invert #(parameter int W = 4) (input logic [W-1:0] a, output logic [W-1:0] y);
  assign y = ~a;
endmodule

module source (input logic [7:0] a, bus_if.out bus);
  assign bus.valid = a[7];
  assign bus.data = a[5:0];
endmodule

module sink (bus_if.in bus, output logic [6:0] y);
  assign y = {bus.valid, bus.data};
endmodule

module top (
  input logic [7:0] a [3:2],
  output logic [7:0] wide, output logic [3:0] narrow,
  output logic [2:0] high, output logic low,
  output logic [6:0] over,
  output logic \\reg , output logic \\b.valid
);
  bus_if #(.W(6)) b ();
  invert #(.W(8)) u_wide (.a(a[3]), .y(wide));
  invert u_narrow [1:0] (.a(a[2]), .y({narrow, high, low}));
  source u_source (.a(a[2]), .bus(b));
  sink u_sink (.bus(b), .y(over));
  if (1) begin : gen
    logic [7:0] both;
    assign both = a[3] & a[2];
  end
  assign \\reg = gen.both[0];
  assign \\b.valid = gen.both[1];
endmodule
";

fn tree(path: &str, module: &mut Module) {
    let mut hand = Hand::new(module);
    match path {
        "top" => {
            let (left, right) = (hand.element(0), hand.element(8));
            let both = hand.binary(Binary::And, left, right);
            hand.assign("gen.both", both);
            for (name, low) in [("\\reg ", 0), ("\\b.valid ", 1)] {
                let signal = hand.signal("gen.both");
                let bit = hand.value(1, Op::Read { signal, low });
                hand.assign(name, bit);
            }
            hand.link(0, "a", Link::In(left));
            hand.link(0, "y", Link::Out(vec![hand.part("wide", Bits::All)]));
            hand.link(1, "a", Link::In(right));
            let parts = ["narrow", "high", "low"].map(|name| hand.part(name, Bits::All));
            hand.link(1, "y", Link::Out(parts.to_vec()));
            hand.link(2, "a", Link::In(right));
            for (port, name) in [("bus.valid", "b.valid"), ("bus.data", "b.data")] {
                hand.link(2, port, Link::Out(vec![hand.part(name, Bits::All)]));
                let value = hand.read(name);
                hand.link(3, port, Link::In(value));
            }
            hand.link(3, "y", Link::Out(vec![hand.part("over", Bits::All)]));
        }
        "top.u_source" => {
            let signal = hand.signal("a");
            let valid = hand.value(1, Op::Read { signal, low: 7 });
            let data = hand.value(6, Op::Read { signal, low: 0 });
            hand.assign("bus.valid", valid);
            hand.assign("bus.data", data);
        }
        "top.u_sink" => {
            let parts = vec![hand.read("bus.valid"), hand.read("bus.data")];
            let joined = hand.value(7, Op::Concat(parts));
            hand.assign("y", joined);
        }
        _ => {
            let a = hand.read("a");
            let width = hand.module[a].width;
            let not = hand.value(width, Op::Not(a));
            hand.assign("y", not);
        }
    }
}

#[test]
fn tree_as_verilog() {
    let case = Case::new("tree.sv", TREE.to_string());
    let graph = case.modules();
    let printer = Printer::new(&graph);
    let printed = graph.each(|mut module| {
        tree(graph.path(module.id), &mut module);
        printer.print(&module).expect("nothing opaque").text
    });
    expect![[r#"
        module top (
          input wire [15:0] a,
          output wire [7:0] wide,
          output wire [3:0] narrow,
          output wire [2:0] high,
          output wire low,
          output wire [6:0] over,
          output wire \reg ,
          output wire \b.valid 
        );
          wire [7:0] \gen.both ;
          wire \b.valid_1 ;
          wire [5:0] \b.data ;
          wire [7:0] v2 = a[7:0] & a[15:8];
          assign \gen.both  = v2;
          assign \reg  = \gen.both [0];
          assign \b.valid  = \gen.both [1];
          invert u_wide (
            .a(a[7:0]),
            .y(wide)
          );
          invert_1 u_narrow [1:0] (
            .a(a[15:8]),
            .y({narrow, high, low})
          );
          source u_source (
            .a(a[15:8]),
            .\bus.valid (\b.valid_1 ),
            .\bus.data (\b.data )
          );
          sink u_sink (
            .\bus.valid (\b.valid_1 ),
            .\bus.data (\b.data ),
            .y(over)
          );
        endmodule

        module invert (
          input wire [7:0] a,
          output wire [7:0] y
        );
          wire [7:0] v1 = ~a;
          assign y = v1;
        endmodule

        module invert_1 (
          input wire [3:0] a,
          output wire [3:0] y
        );
          wire [3:0] v1 = ~a;
          assign y = v1;
        endmodule

        module source (
          input wire [7:0] a,
          output wire \bus.valid ,
          output wire [5:0] \bus.data 
        );
          assign \bus.valid  = a[7];
          assign \bus.data  = a[5:0];
        endmodule

        module sink (
          input wire \bus.valid ,
          input wire [5:0] \bus.data ,
          output wire [6:0] y
        );
          wire [6:0] v2 = {\bus.valid , \bus.data };
          assign y = v2;
        endmodule
    "#]]
    .assert_eq(&printed.join("\n"));
}

#[test]
fn verilator_tree() {
    agree("tree", TREE, tree);
}

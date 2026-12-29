//! Every operation, at widths on both sides of a word's, on random operands.

use std::fmt::Write;

use astli_ir::Binary;
use astli_sema::{Bit, Bits};
use astli_sim::Simulator;

use crate::{Case, Random, both, port};

const WIDTHS: [u32; 12] = [1, 2, 7, 32, 63, 64, 65, 96, 127, 128, 129, 200];

const OPERATIONS: [(&str, Binary); 19] = [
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

/// Runs `body`, whose inputs are `a` of `width` bits and `b` of `other`, on
/// random operands, and gives `check` those and what reads an output.
fn each_run(
    name: &str,
    (width, other): (u32, u32),
    outputs: &str,
    body: &str,
    mut check: impl FnMut(&Bits, &Bits, &mut dyn FnMut(&str) -> Bits),
) {
    let text = format!(
        "module top (input logic [{}:0] a, input logic [{}:0] b{outputs});\n{body}endmodule\n",
        width - 1,
        other - 1,
    );
    let case = Case::of_text(&text);
    let modules = case.modules().each(|it| it);
    let simulator = Simulator::new(&modules, modules[0].id, None).expect("only operations");
    let mut random = Random(u64::from(width) << 32 | u64::from(other) | 1);
    let (a_port, b_port) = (port(&simulator, "a"), port(&simulator, "b"));
    both(name, simulator, |simulator| {
        for _ in 0..200 {
            let (a, b) = (random.bits(width), random.bits(other));
            simulator.set(a_port, &a);
            simulator.set(b_port, &b);
            check(&a, &b, &mut |name| {
                let port = port(simulator, name);
                simulator.get(port)
            });
        }
    });
}

/// Each operation in a module of its own, whose parent gives it both
/// operands, or one that is known or the same twice: the word IR does not
/// fold it then, and the simulator may.
#[test]
fn an_operation_gives_what_it_folds_to() {
    let given = [
        ("a", "b"),
        ("a", "a"),
        ("a", "'0"),
        ("a", "'1"),
        ("'0", "b"),
        ("'1", "b"),
    ];
    for (width, (first, second)) in WIDTHS.iter().flat_map(|&it| given.map(|given| (it, given))) {
        let (mut outputs, mut body) = (String::new(), String::new());
        for (at, (text, op)) in OPERATIONS.iter().enumerate() {
            let has = if op.compares() { 1 } else { width };
            write!(outputs, ", output logic [{}:0] y{at}", has - 1).unwrap();
            writeln!(body, "  assign y{at} = {text};").unwrap();
        }
        let last = width - 1;
        write!(outputs, ", output logic [{last}:0] not_a, output logic odd").unwrap();
        let body = format!(
            "  operations u_operations (.a({first}), .b({second}), .*);\nendmodule\n\
             module operations (input logic [{last}:0] a, b{outputs});\n\
             {body}  assign not_a = ~a;\n  assign odd = ^a;\n"
        );
        each_run(
            "operations",
            (width, width),
            &outputs,
            &body,
            |a, b, get| {
                let operand = |name| match name {
                    "a" => a.clone(),
                    "b" => b.clone(),
                    "'0" => Bits::filled(width, false, Bit::Zero),
                    _ => Bits::filled(width, false, Bit::One),
                };
                let (a, b) = (operand(first), operand(second));
                for (at, (text, op)) in OPERATIONS.iter().enumerate() {
                    // A division by zero, which is not defined, is 0.
                    let zero = || Bits::filled(width, false, Bit::Zero);
                    let folded = op.of(&a, &b).unwrap_or_else(zero);
                    let said = format!("{text} of {width} bits, {a:?} and {b:?}");
                    assert_eq!(get(&format!("y{at}")), folded.with_signed(false), "{said}");
                }
                assert_eq!(get("not_a"), a.not());
                assert_eq!(get("odd"), Bits::bit_value(a.reduce_xor()));
            },
        );
    }
}

/// A row of a value read and written, those past its end too, and values cut
/// and put together across words.
#[test]
fn bits_are_picked_and_put() {
    for (width, row) in [
        (8u32, 1u32),
        (64, 8),
        (60, 12),
        (128, 1),
        (128, 32),
        (130, 13),
        (192, 64),
        (210, 70),
        (256, 128),
    ] {
        let (index, last) = (width / row + 1, row - 1);
        let bits = (index * 2 - 1).ilog2() + 1;
        let outputs = format!(
            ", output logic [{last}:0] picked, output logic [{0}:0] put, \
             output logic [{0}:0] turned",
            width - 1
        );
        let body = format!(
            "  logic [{0}:0][{last}:0] rows, others;\n  wire [{1}:0] at = b[{1}:0];\n  \
             assign rows = a;\n  assign picked = rows[at];\n  assign put = others;\n  \
             always_comb begin\n    others = a;\n    others[at] = b[{2}:{3}];\n  end\n  \
             assign turned = {{a[{4}:0], a[{5}:{6}]}};\n",
            width / row - 1,
            bits - 1,
            bits + row - 1,
            bits,
            width / 3,
            width - 1,
            width / 3 + 1,
        );
        each_run("rows", (width, bits + row), &outputs, &body, |a, b, get| {
            let at = b.slice(0, bits).to_u64().expect("a small number") as u32;
            let mut put = a.clone();
            if at < width / row {
                let low = i64::from(at * row);
                assert_eq!(get("picked"), a.slice(low, row), "row {at} of {a:?}");
                put.write(low, &b.slice(bits.into(), row));
            }
            assert_eq!(get("put"), put, "row {at} of {a:?} by {b:?}");
            let third = width / 3 + 1;
            let (low, high) = (a.slice(third.into(), width - third), a.slice(0, third));
            assert_eq!(get("turned"), Bits::concat([&high, &low]));
        });
    }
}

/// A register that each edge gives another's value, wide and narrow: all of
/// them are read before any is written.
#[test]
fn registers_load_together() {
    for width in [8, 100] {
        let text = format!(
            "module top (input logic clk_i, swap_i, input logic [{0}:0] d_i, \
             output logic [{0}:0] a_o, b_o);\n  \
             always_ff @(posedge clk_i) begin\n    a_o <= swap_i ? b_o : d_i;\n    \
             b_o <= a_o;\n  end\nendmodule\n",
            width - 1
        );
        let case = Case::of_text(&text);
        let modules = case.modules().each(|it| it);
        let simulator = Simulator::new(&modules, modules[0].id, Some("clk_i")).expect("one clock");
        let [swap, d, a, b] = ["swap_i", "d_i", "a_o", "b_o"].map(|it| port(&simulator, it));
        let mut random = Random(1);
        let (first, second) = (random.bits(width), random.bits(width).not());
        both("registers", simulator, |simulator| {
            simulator.set(swap, &Bits::bit_value(Bit::Zero));
            for value in [&first, &second] {
                simulator.set(d, value);
                simulator.clock();
            }
            let held = (simulator.get(a), simulator.get(b));
            assert_eq!(held, (second.clone(), first.clone()));
            simulator.set(swap, &Bits::bit_value(Bit::One));
            simulator.clock();
            let held = (simulator.get(a), simulator.get(b));
            assert_eq!(held, (first.clone(), second.clone()));
        });
    }
}

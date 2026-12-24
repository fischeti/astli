//! Every case under `tests/data/clocks/`: where the clock and the reset of
//! each register and latch begin, compared with the `.clocks` beside it.

use std::fmt::Write;
use std::path::Path;

use astli_ir::{Bits, Clocks, Edge, InstanceId, NodeKind, Origin, Reach, SignalId};
use astli_testing::snapshots;

use crate::Case;

#[test]
fn snapshots_clocks() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/clocks");
    snapshots::check_with(&cases, "clocks", &[], |name, text| {
        let case = Case::new(name, text);
        let clocks = Clocks::new(&case.modules());
        let mut text = String::new();
        for instance in clocks.instances() {
            for register in clocks.registers(instance) {
                let node = &clocks.module(instance).nodes[register.node];
                let kind = match node.kind {
                    NodeKind::Latch { .. } => "latch",
                    _ => "reg",
                };
                let name = held(&clocks, instance, register.node);
                writeln!(text, "{kind} {name} at {}", case.place(node.source.span)).unwrap();
                writeln!(text, "  clock {}", reaches(&clocks, &register.clock)).unwrap();
                if let Some(reset) = &register.reset {
                    writeln!(text, "  reset {}", reaches(&clocks, reset)).unwrap();
                }
            }
        }
        text
    });
}

fn reaches(clocks: &Clocks, reaches: &[Reach]) -> String {
    let each = reaches.iter().map(|reach| {
        let edge = match reach.edge() {
            Some(Edge::Pos) => "posedge",
            Some(Edge::Neg) => "negedge",
            None => "edge",
        };
        let name = match &reach.origin {
            Origin::Signal {
                instance,
                signal,
                bits,
            } => part(clocks, *instance, *signal, &Bits::Range(bits.clone())),
            Origin::Register { instance, node } => held(clocks, *instance, *node),
        };
        let through = [
            (reach.logic(), "logic"),
            (reach.mux(), "mux"),
            (reach.state(), "state"),
            (reach.opaque(), "opaque"),
            (reach.selects(), "selects"),
        ];
        let through: Vec<_> = (through.iter().filter(|it| it.0).map(|it| it.1)).collect();
        match through.is_empty() {
            true => format!("{edge} {name}"),
            false => format!("{edge} {name} ({})", through.join(", ")),
        }
    });
    let each = each.collect::<Vec<_>>();
    if each.is_empty() {
        return "nothing".to_string();
    }
    each.join(", ")
}

/// The name of what a register holds.
fn held(clocks: &Clocks, instance: InstanceId, node: usize) -> String {
    let written = &clocks.module(instance).nodes[node].uses.writes[0];
    part(clocks, instance, written.signal, &written.bits)
}

fn part(clocks: &Clocks, instance: InstanceId, signal: SignalId, bits: &Bits) -> String {
    let signal = &clocks.module(instance)[signal];
    let mut name = clocks.path(instance);
    if !name.is_empty() {
        name.push('.');
    }
    name += &signal.name;
    if let Bits::Range(bits) = bits
        && signal.width() != Some(bits.end - bits.start)
    {
        write!(name, "[{}:{}]", bits.end - 1, bits.start).unwrap();
    }
    name
}

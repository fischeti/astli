//! A module as text, to read and to compare.

use std::fmt::Write;

use crate::{
    Bits, Direction, Edge, Link, Module, Modules, NodeKind, Of, Op, Part, Source, Uses, ValueId,
    What, Why,
};

impl Module {
    /// The module as text: its ports and other signals, each value, each
    /// node with what it reads and writes, and each instance with what its
    /// ports are connected to. `place` says where a source is.
    ///
    /// Bits after a name are those used, `[?]` some of them, and a `?`
    /// after it all says the use is assumed rather than known.
    pub fn dump(&self, modules: &Modules, place: &dyn Fn(&Source) -> String) -> String {
        let mut out = String::new();
        let design = modules.elaboration.design();
        let name = &design.symbol(self.definition).name.text;
        let prototype = if self.prototype { "extern " } else { "" };
        writeln!(out, "{prototype}module {name} at {}", modules.path(self.id)).unwrap();
        for port in &self.ports {
            let signal = &self[port.signal];
            let direction = port.direction.name();
            writeln!(out, "  {direction} {}: {}", signal.name, signal.ty).unwrap();
        }
        for signal in &self.signals[self.ports.len()..] {
            let kind = if signal.net { "net" } else { "var" };
            writeln!(out, "  {kind} {}: {}", signal.name, signal.ty).unwrap();
        }
        for (id, value) in self.values.iter().enumerate() {
            let op = self.op(&value.op, value.width);
            writeln!(out, "  %{id}: {} = {op}", value.width).unwrap();
        }
        for node in &self.nodes {
            let kind = match &node.kind {
                NodeKind::Assign(value) => format!("assign {}", id(*value)),
                NodeKind::Reg {
                    clock,
                    edge: at,
                    enable,
                    data,
                    reset,
                } => {
                    let mut text = format!("reg {} {}", at.name(), id(*clock));
                    if let Some(enable) = enable {
                        write!(text, " if {}", id(*enable)).unwrap();
                    }
                    write!(text, " {}", id(*data)).unwrap();
                    if let Some(reset) = reset {
                        let (at, signal) = (reset.edge.name(), id(reset.signal));
                        write!(text, ", reset {at} {signal} {}", id(reset.value)).unwrap();
                    }
                    text
                }
                NodeKind::Latch { enable, data } => {
                    format!("latch if {} {}", id(*enable), id(*data))
                }
                NodeKind::Opaque(stopped) => match stopped.why {
                    Why::NotHardware(_) | Why::Unlowered(_) | Why::Unknown => "opaque".to_string(),
                    Why::Undecided => "opaque, undecided".to_string(),
                    Why::Unread(construct) => format!("opaque, unread {construct}"),
                },
                NodeKind::Simulation => "simulation".to_string(),
            };
            writeln!(
                out,
                "  {kind}: {} at {}",
                node.what.name(),
                place(&node.source)
            )
            .unwrap();
            self.uses(&node.uses, "    ", &mut out);
        }
        for instance in &self.instances {
            let dims = match &instance.dims {
                None => " [?]".to_string(),
                Some(dims) => (dims.iter())
                    .map(|(left, right)| format!(" [{left}:{right}]"))
                    .collect(),
            };
            let of = match &instance.of {
                Of::Module(id) => {
                    let name = &design.symbol(modules.definition(*id)).name.text;
                    format!("{name} at {}", modules.path(*id))
                }
                Of::Unknown(name) => format!("{name}, unknown"),
            };
            writeln!(out, "  instance {}{dims}: {of}", instance.name).unwrap();
            for connection in &instance.connections {
                let direction = connection.direction.map_or("unknown", Direction::name);
                write!(out, "    {direction} {}", connection.port).unwrap();
                match &connection.link {
                    Link::Opaque(_) => out.push_str(", opaque"),
                    Link::In(value) => write!(out, " = {}", id(*value)).unwrap(),
                    Link::Out(parts) => write!(out, " to {}", self.parts(parts)).unwrap(),
                }
                out.push('\n');
                self.uses(&connection.uses, "      ", &mut out);
            }
        }
        out
    }

    fn uses(&self, uses: &Uses, indent: &str, out: &mut String) {
        for (what, parts) in [("reads", &uses.reads), ("writes", &uses.writes)] {
            if !parts.is_empty() {
                writeln!(out, "{indent}{what} {}", self.parts(parts)).unwrap();
            }
        }
        if uses.beyond {
            writeln!(out, "{indent}reaches beyond the module").unwrap();
        }
    }

    fn parts(&self, parts: &[Part]) -> String {
        let parts: Vec<String> = (parts.iter())
            .map(|part| {
                let bits = match &part.bits {
                    Bits::All => String::new(),
                    Bits::Range(range) => bits(range.start, range.end - range.start),
                    Bits::Some => "[?]".to_string(),
                };
                let sure = if part.certain { "" } else { "?" };
                format!("{}{bits}{sure}", self[part.signal].name)
            })
            .collect();
        parts.join(", ")
    }

    fn op(&self, op: &Op, width: u64) -> String {
        match op {
            Op::Constant(value) => value.to_string(),
            Op::Undef => "undef".to_string(),
            Op::Read { signal, low } => {
                let signal = &self[*signal];
                let part = match *low == 0 && signal.width() == Some(width) {
                    true => String::new(),
                    false => bits(*low, width),
                };
                format!("{}{part}", signal.name)
            }
            Op::Not(of) => format!("not {}", id(*of)),
            Op::Parity(of) => format!("parity {}", id(*of)),
            Op::Binary { op, lhs, rhs } => format!("{} {} {}", op.name(), id(*lhs), id(*rhs)),
            Op::Mux {
                arms,
                other,
                unique,
            } => {
                let arms: String = (arms.iter())
                    .map(|arm| format!("{} {} ", id(arm.select), id(arm.then)))
                    .collect();
                let unique = if *unique { "unique " } else { "" };
                format!("{unique}mux {arms}{}", id(*other))
            }
            Op::Extract { of, low } => format!("extract {}{}", id(*of), bits(*low, width)),
            // One beside itself, as an extended sign bit is, once.
            Op::Concat(parts) => {
                let parts: Vec<String> = (parts.chunk_by(|a, b| a == b))
                    .map(|run| match run.len() {
                        1 => id(run[0]),
                        count => format!("{count}*{}", id(run[0])),
                    })
                    .collect();
                format!("concat {}", parts.join(" "))
            }
            Op::Pick { of, at, row } => format!("pick {} at {}", id(*of), place(*at, *row, 0)),
            Op::Put {
                of,
                at,
                row,
                low,
                with,
            } => {
                let at = place(*at, *row, *low);
                format!("put {} at {at} {}", id(*of), id(*with))
            }
        }
    }
}

impl Edge {
    /// The keyword for it.
    pub fn name(self) -> &'static str {
        match self {
            Edge::Pos => "posedge",
            Edge::Neg => "negedge",
        }
    }
}

impl Direction {
    /// The keyword for it.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Input => "input",
            Direction::Output => "output",
            Direction::Inout => "inout",
            Direction::Ref => "ref",
        }
    }
}

impl What {
    /// What a dump, or a message, calls it.
    pub fn name(self) -> &'static str {
        match self {
            What::Process(keyword) => keyword.keyword_text().unwrap_or("process"),
            What::Assign => "assign",
            What::Initial => "initial value",
            What::Gate => "gate",
            What::Connection => "connection",
            What::Alias => "alias",
            What::Generate => "generate",
            What::Region => "region",
        }
    }
}

fn id(value: ValueId) -> String {
    format!("%{}", value.index())
}

/// Bit `low` of row `at`, each row `row` bits: `%3*32+8`.
fn place(at: ValueId, row: u64, low: u64) -> String {
    let mut text = id(at);
    if row != 1 {
        write!(text, "*{row}").unwrap();
    }
    if low != 0 {
        write!(text, "+{low}").unwrap();
    }
    text
}

fn bits(low: u64, width: u64) -> String {
    match width {
        1 => format!("[{low}]"),
        _ => format!("[{}:{low}]", (low + width).saturating_sub(1)),
    }
}

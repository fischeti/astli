//! A module as text, to read and to compare.

use std::fmt::Write;

use crate::{
    AssertValue, Assertions, Bits, Clocking, Direction, Disable, Edge, Link, Module, Modules,
    NoClock, NodeKind, Of, Op, Part, Property, PropertyKind, Source, Unread, Uses, ValueId, What,
    Why,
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
        op_text(&self.signals, op, width)
    }
}

/// `op`, `width` bits wide, as a line of a dump says it, over the signals
/// `signals`.
fn op_text(signals: &[crate::Signal], op: &Op, width: u64) -> String {
    {
        match op {
            Op::Constant(value) => value.to_string(),
            Op::Undef => "undef".to_string(),
            Op::Read { signal, low } => {
                let signal = &signals[signal.index()];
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

impl Assertions {
    /// The assertions as text: each value and sample, then each assertion
    /// with its property as a tree. `place` says where a source is.
    pub fn dump(&self, modules: &Modules, place: &dyn Fn(&Source) -> String) -> String {
        let scopes = modules.scopes(self.module);
        let mut out = String::new();
        let name = &modules
            .elaboration
            .design()
            .symbol(modules.definition(self.module));
        writeln!(
            out,
            "assertions of {} at {}",
            name.name.text,
            modules.path(self.module)
        )
        .unwrap();
        for (at, value) in self.values.iter().enumerate() {
            match value {
                AssertValue::Plain(value) => {
                    let op = op_text(&scopes.signals, &value.op, value.width);
                    writeln!(out, "  %{at}: {} = {op}", value.width).unwrap();
                }
                AssertValue::Sampled(sample) => {
                    writeln!(out, "  %{at} = sample {}", sample.index()).unwrap();
                }
            }
        }
        for (at, sample) in self.samples.iter().enumerate() {
            let gate = sample
                .gate
                .map_or(String::new(), |it| format!(" if {}", id(it)));
            let function = format!("{:?}", sample.function).to_lowercase();
            write!(
                out,
                "  sample {at}: ${function} {} by {}{gate}",
                id(sample.operand),
                sample.cycles
            )
            .unwrap();
            write!(out, ", {}", clocking(&sample.clock)).unwrap();
            for declared in &sample.declared {
                let signal = &scopes.signals[declared.signal.index()];
                let value = match &declared.value {
                    Ok(value) => value.to_string(),
                    Err(unread) => format!("unread: {}", unread_text(unread)),
                };
                write!(out, ", declared {} = {value}", signal.name).unwrap();
            }
            writeln!(out, " at {}", place(&sample.source)).unwrap();
        }
        for assertion in &self.assertions {
            let label = assertion.label.as_deref().unwrap_or("");
            let within = match &*assertion.place {
                "" => String::new(),
                place => format!(" in {place}"),
            };
            let directive = format!("{:?}", assertion.directive).to_lowercase();
            writeln!(
                out,
                "  {directive} {label}{within} at {}",
                place(&assertion.source)
            )
            .unwrap();
            writeln!(out, "    {}", clocking(&assertion.clock)).unwrap();
            match &assertion.disable {
                None => {}
                Some(Disable::Written(value)) => {
                    writeln!(out, "    disable {}", id(*value)).unwrap()
                }
                Some(Disable::Default(value)) => {
                    writeln!(out, "    disable {}, by default", id(*value)).unwrap()
                }
                Some(Disable::Unread(unread)) => {
                    writeln!(out, "    disable, unread: {}", unread_text(unread)).unwrap()
                }
            }
            property(&assertion.property, 2, &mut out);
            for (what, stmt) in [("pass", assertion.pass), ("fail", assertion.fail)] {
                if stmt.is_some() {
                    writeln!(out, "    {what} statement").unwrap();
                }
            }
        }
        out
    }
}

fn clocking(clocking: &Clocking) -> String {
    match clocking {
        Clocking::Clock(clock) => {
            let edge = clock.edge.map_or("any change", Edge::name);
            let inferred = if clock.inferred { ", inferred" } else { "" };
            format!("clock {edge} {}{inferred}", id(clock.signal))
        }
        Clocking::Missing(NoClock::Nothing) => "no clock".to_string(),
        Clocking::Missing(NoClock::DefaultClocking) => "no clock, a default clocking".to_string(),
        Clocking::Missing(NoClock::Unread(unread)) => {
            format!("no clock, unread: {}", unread_text(unread))
        }
    }
}

fn unread_text(unread: &Unread) -> String {
    match unread {
        Unread::Form(form) => form.to_string(),
        Unread::Expression(why) => match why {
            Why::NotHardware(what) | Why::Unlowered(what) => what.to_string(),
            Why::Unknown => "a type sema does not know".to_string(),
            Why::Undecided => "undecided".to_string(),
            Why::Unread(construct) => format!("unread {construct}"),
        },
    }
}

fn property(property: &Property, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let mut line = |text: String| writeln!(out, "{pad}{text}").unwrap();
    match &property.kind {
        PropertyKind::Value(value) => line(id(*value)),
        PropertyKind::Unsupported(unread) => line(format!("unsupported: {}", unread_text(unread))),
        PropertyKind::Implication {
            overlapped,
            antecedent,
            consequent,
        } => {
            line(if *overlapped { "|->" } else { "|=>" }.to_string());
            property_pair(&[antecedent, consequent], depth + 1, out);
        }
        PropertyKind::Delay { lhs, cycles, rhs } => {
            let high = cycles.high.map_or("$".to_string(), |it| it.to_string());
            line(format!("##[{}:{high}]", cycles.low));
            let lhs: Vec<&Property> = lhs.iter().map(|it| &**it).collect();
            property_pair(&[lhs.as_slice(), &[rhs]].concat(), depth + 1, out);
        }
        PropertyKind::And(a, b) => {
            line("and".to_string());
            property_pair(&[a, b], depth + 1, out);
        }
        PropertyKind::Or(a, b) => {
            line("or".to_string());
            property_pair(&[a, b], depth + 1, out);
        }
        PropertyKind::Not(a) => {
            line("not".to_string());
            property_pair(&[a], depth + 1, out);
        }
        PropertyKind::Clocked {
            clock,
            property: inner,
        } => {
            line(format!("clocked, {}", clocking(clock)));
            property_pair(&[inner], depth + 1, out);
        }
    }
}

fn property_pair(parts: &[&Property], depth: usize, out: &mut String) {
    for part in parts {
        property(part, depth, out);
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

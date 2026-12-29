//! A module as plain Verilog, the Verilog-2005 that every tool reads.

use std::fmt::Write;

use astli_sema::{
    Bit, FileId, Hierarchy, ParameterValue, PortEntry, SymbolKind, SymbolRef, Value as Given,
};
use astli_syntax::SyntaxKind::*;
use astli_syntax::spelled_name;
use astli_text::{Code, Diagnostic, Span};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::check::unlowered;
use crate::{
    Binary, Bits, Direction, Edge, Link, Module, ModuleId, Modules, NodeKind, Of, Op, Part,
    SignalId, Source, Stopped, Value, ValueId, What, Why,
};

/// What the Verilog of a module cannot say, an error where the module is not
/// printed for it and a warning where it is printed without it.
pub const NOT_PRINTED: Code = Code("not-printed");

/// Prints the modules of a [`Modules`] as Verilog, one for each: a
/// definition built with two sets of parameters is two, the second named
/// `lane_1`.
///
/// Each signal is one vector of its bits, numbered as [`Bits`] numbers
/// them, whatever its type, and an interface's are ports of their own,
/// `\bus.valid `. What is [`Undef`](Op::Undef) is `x`, which a synthesis
/// tool may take for any value.
///
/// A module is printed whole or not at all: whatever of it is not lowered
/// is an error of its own. It stands with the modules it instantiates, each
/// printed, or refused, on its own.
///
/// An `extern` one is not printed, its text empty: what reads the Verilog
/// has it from a library. An instance of it is of the name declared, whatever
/// its parameters, and is given those that are not at their defaults.
pub struct Printer<'a> {
    modules: &'a Modules<'a>,
    /// Each module's name, spelled as an identifier.
    names: Vec<String>,
    /// What an instance of each module is given as parameters, as text, or
    /// why Verilog has no instance of it; empty for one that is printed.
    given: Vec<Result<String, String>>,
}

/// A module printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verilog {
    pub text: String,
    /// A warning, with its file, for each node that only simulation runs and
    /// that writes a signal of the module, as `$readmemh` in an `initial`
    /// does. None is in the text.
    pub left_out: Vec<(FileId, Diagnostic)>,
}

impl<'a> Printer<'a> {
    pub fn new(modules: &'a Modules<'a>) -> Printer<'a> {
        Printer::with_prefix(modules, "")
    }

    /// One that puts `prefix` before the name of each module it prints, so
    /// that they can stand beside the original.
    pub fn with_prefix(modules: &'a Modules<'a>, prefix: &str) -> Printer<'a> {
        let design = modules.elaboration.design();
        let wanted: Vec<(String, bool)> = (modules.ids())
            .map(|id| {
                let name = content(&design.symbol(modules.definition(id)).name.text);
                match modules.prototype(id) {
                    true => (name, true),
                    false => (format!("{prefix}{name}"), false),
                }
            })
            .collect();
        // Each definition's own name is taken before any is made up.
        let mut names = Names::default();
        let own: Vec<bool> = (wanted.iter())
            .map(|(name, shared)| names.taken.insert(name.clone(), 0).is_none() || *shared)
            .collect();
        let names = (wanted.iter().zip(own))
            .map(|((name, _), own)| match own {
                true => spelled_name(name).into_owned(),
                false => names.give(name),
            })
            .collect();
        let given = (modules.ids())
            .map(|id| match modules.prototype(id) {
                true => given(modules, id),
                false => Ok(String::new()),
            })
            .collect();
        Printer {
            modules,
            names,
            given,
        }
    }

    /// The name `id` is printed under, spelled as an identifier.
    pub fn name(&self, id: ModuleId) -> &str {
        &self.names[id.index()]
    }

    /// The name of each port of `id`, in order, spelled as an identifier.
    pub fn ports(&self, id: ModuleId) -> Vec<String> {
        let mut names = Names::default();
        (self.modules.port_names(id))
            .map(|name| names.give(name))
            .collect()
    }

    /// `module`, or an error, with its file, for everything in it that
    /// cannot be printed.
    ///
    /// # Panics
    ///
    /// If the graph breaks what [`Value`] and [`Node`](crate::Node) promise
    /// of widths, or of what a node writes.
    pub fn print(&self, module: &Module) -> Result<Verilog, Vec<(FileId, Diagnostic)>> {
        let mut print = Print::new(self, module);
        if !module.prototype {
            print.module();
        }
        match print.refused.is_empty() {
            true => Ok(Verilog {
                text: print.out,
                left_out: print.left_out,
            }),
            false => Err(print.refused),
        }
    }
}

/// What an instance of `id`, which is `extern`, is given as parameters, or
/// why Verilog has none.
fn given(modules: &Modules, id: ModuleId) -> Result<String, String> {
    let hierarchy = Hierarchy::new(modules.elaboration, &[modules.body(id)]);
    let definition = hierarchy.bodies[0].definition.as_ref();
    let definition = definition.expect("a module is a definition's");
    for port in &definition.ports {
        // Bits in a row are what any tool connects alike.
        let (name, why) = match port {
            PortEntry::Interface { name, .. } => (name, "an interface"),
            PortEntry::Data { name, ty, .. } if ty.packed().is_none() => {
                (name, "not of a packed type")
            }
            PortEntry::Data { .. } => continue,
        };
        let of = &definition.name;
        return Err(format!("`{name}` of the `extern` module `{of}` is {why}"));
    }
    let mut given = Vec::new();
    for parameter in (definition.parameters.iter()).filter(|it| !it.local && !it.default) {
        let name = &parameter.name;
        match &parameter.value {
            ParameterValue::Value {
                value: value @ (Given::Bits(_) | Given::Real(_) | Given::String(_)),
                ..
            } => given.push(format!(".{}({value})", spelled_name(name))),
            _ => {
                let of = &definition.name;
                return Err(format!(
                    "`{name}` of the `extern` module `{of}` is given what no Verilog \
                     parameter takes"
                ));
            }
        }
    }
    match given.is_empty() {
        true => Ok(String::new()),
        false => Ok(format!(" #({})", given.join(", "))),
    }
}

/// Names given out so far, none twice.
#[derive(Default)]
struct Names {
    /// Each name, unescaped, and the last number put after it.
    taken: FxHashMap<String, u32>,
}

impl Names {
    /// `name` as an identifier no other is, with a number after it where
    /// one before had it.
    fn give(&mut self, name: &str) -> String {
        let name = content(name);
        let mut given = name.clone();
        while self.taken.contains_key(&given) {
            let last = self.taken.entry(name.clone()).or_default();
            *last += 1;
            given = format!("{name}_{last}");
        }
        let spelled = spelled_name(&given).into_owned();
        self.taken.insert(given, 0);
        spelled
    }
}

/// `name` without the `\` and the space of each escaped identifier in it,
/// neither of which may stand inside another.
fn content(name: &str) -> String {
    name.replace(['\\', ' '], "")
}

struct Print<'p> {
    printer: &'p Printer<'p>,
    module: &'p Module,
    names: Names,
    signals: Vec<String>,
    /// The name of each value that has a wire of its own. A constant or a
    /// read is written where it is used, unless a bit of it is selected
    /// there, which only a name allows.
    wires: Vec<Option<String>>,
    /// The signals of no fixed size already refused.
    unsized_: FxHashSet<SignalId>,
    refused: Vec<(FileId, Diagnostic)>,
    left_out: Vec<(FileId, Diagnostic)>,
    out: String,
}

impl<'p> Print<'p> {
    fn new(printer: &'p Printer<'p>, module: &'p Module) -> Print<'p> {
        let mut names = Names::default();
        // The ports come first, so that they are named as `ports` has them.
        let signals = (module.signals.iter())
            .map(|signal| names.give(&signal.name))
            .collect();
        let mut print = Print {
            printer,
            module,
            names,
            signals,
            wires: Vec::new(),
            unsized_: FxHashSet::default(),
            refused: Vec::new(),
            left_out: Vec::new(),
            out: String::new(),
        };
        print.wires = print.wired();
        print
    }

    /// Names a wire for each value that needs one.
    fn wired(&mut self) -> Vec<Option<String>> {
        let values = &self.module.values;
        let mut wired: Vec<bool> = (values.iter())
            .map(|value| !matches!(value.op, Op::Constant(_) | Op::Undef | Op::Read { .. }))
            .collect();
        let mut selected = |id: ValueId| wired[id.index()] |= self.whole(id).is_none();
        for value in values {
            match value.op {
                Op::Extract { of, .. } => selected(of),
                Op::Pick { of, at, row } => {
                    selected(of);
                    // A row of more bits is multiplied into a wire of its own.
                    if row == 1
                        && self.width(at) > index_width(self.width(of).max(value.width).max(2))
                    {
                        selected(at);
                    }
                }
                Op::Put { of, with, .. } if self.width(with) > self.width(of) => selected(with),
                _ => {}
            }
        }
        // An event is of a net.
        for node in &self.module.nodes {
            if let NodeKind::Reg { clock, reset, .. } = &node.kind {
                selected(*clock);
                if let Some(reset) = reset {
                    selected(reset.signal);
                }
            }
        }
        (wired.into_iter().enumerate())
            .map(|(id, wired)| wired.then(|| self.names.give(&format!("v{id}"))))
            .collect()
    }

    /// The signal a value reads all of.
    fn whole(&self, id: ValueId) -> Option<SignalId> {
        match self.module[id] {
            Value {
                op: Op::Read { signal, low: 0 },
                width,
                ..
            } if self.module[signal].width() == Some(width) => Some(signal),
            _ => None,
        }
    }

    fn width(&self, id: ValueId) -> u64 {
        self.module[id].width
    }

    fn refuse(&mut self, file: FileId, span: Span, message: String) {
        let error = Diagnostic::error(NOT_PRINTED, span, message);
        self.refused.push((file, error));
    }

    /// Refuses what stands at `within`, which `stopped` keeps from being
    /// lowered, with `message` where that has no error of its own.
    fn refuse_opaque(&mut self, stopped: Stopped, within: Source, message: String) {
        let Stopped { why, source } = stopped;
        match unlowered(why, source, within) {
            Some(error) => self.refused.push((source.file, error)),
            None => self.refuse(within.file, within.span, message),
        }
    }

    fn refuse_symbol(&mut self, symbol: SymbolRef, message: String) {
        let design = self.printer.modules.elaboration.design();
        self.refuse(symbol.file, design.symbol(symbol).name.span, message);
    }

    /// How wide `signal`, which something uses, is: refused where that is
    /// not known, and taken for one bit.
    fn sized(&mut self, signal: SignalId) -> u64 {
        let found = &self.module[signal];
        if let Some(width) = found.width().filter(|&width| width > 0) {
            return width;
        }
        if self.unsized_.insert(signal) {
            let message = format!("`{}` has no fixed size", found.name);
            self.refuse_symbol(found.declared, message);
        }
        1
    }

    fn line(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    fn module(&mut self) {
        let module = self.module;
        let name = self.printer.name(module.id);
        let mut ports = Vec::new();
        for port in &module.ports {
            let direction = match port.direction {
                Direction::Input => "input",
                Direction::Output => "output",
                Direction::Inout | Direction::Ref => "inout",
            };
            let width = self.sized(port.signal);
            let net = self.net(port.signal);
            let name = &self.signals[port.signal.index()];
            ports.push(format!("  {direction} {net} {}{name}", range(width)));
        }
        match ports.is_empty() {
            true => self.line(&format!("module {name};")),
            false => self.line(&format!("module {name} (\n{}\n);", ports.join(",\n"))),
        }
        for id in module.ports.len()..module.signals.len() {
            let id = SignalId::new(id);
            // One that has no size is refused where it is used.
            if let Some(width) = module[id].width().filter(|&width| width > 0) {
                let (net, name) = (self.net(id), &self.signals[id.index()]);
                let line = format!("  {net} {}{name};", range(width));
                self.line(&line);
            }
        }
        for id in 0..module.values.len() {
            self.value(ValueId::new(id));
        }
        for id in 0..module.nodes.len() {
            self.node(id);
        }
        for id in 0..module.instances.len() {
            self.instance(id);
        }
        self.line("endmodule");
    }

    /// The net type `signal` is printed as: its own, which may say how its
    /// drivers resolve, or `wire`.
    fn net(&self, signal: SignalId) -> &'static str {
        let design = self.printer.modules.elaboration.design();
        let signal = &self.module[signal];
        let keyword = match &design.symbol(signal.declared).kind {
            SymbolKind::Net(data) => data.keyword,
            SymbolKind::Port(port) => port.keyword,
            _ => None,
        };
        (keyword.filter(|keyword| {
            matches!(
                keyword,
                TRI_KW
                    | WAND_KW
                    | WOR_KW
                    | TRIAND_KW
                    | TRIOR_KW
                    | TRI0_KW
                    | TRI1_KW
                    | TRIREG_KW
                    | SUPPLY0_KW
                    | SUPPLY1_KW
                    | UWIRE_KW
            )
        }))
        .and_then(|keyword| keyword.keyword_text())
        .unwrap_or("wire")
    }

    /// Declares `name`, `width` bits of `text`.
    fn wire(&mut self, name: &str, width: u64, text: &str) {
        self.line(&format!("  wire {}{name} = {text};", range(width)));
    }

    /// A value as an operand, with exactly its width.
    fn operand(&mut self, id: ValueId) -> String {
        match &self.wires[id.index()] {
            Some(wire) => wire.clone(),
            None => self.expression(id),
        }
    }

    /// The operand `id`, which must be `width` bits.
    fn of_width(&mut self, id: ValueId, width: u64) -> String {
        assert_eq!(self.width(id), width, "the width of %{}", id.index());
        self.operand(id)
    }

    fn value(&mut self, id: ValueId) {
        // What stands where it is used is checked here all the same.
        let text = self.expression(id);
        if let Some(wire) = self.wires[id.index()].clone() {
            self.wire(&wire, self.width(id), &text);
        }
    }

    /// What `id` computes. Each operand has the width its operation is
    /// done at, so that Verilog extends none.
    fn expression(&mut self, id: ValueId) -> String {
        let module = self.module;
        let Value { op, width, .. } = &module[id];
        let width = *width;
        match op {
            Op::Constant(value) => {
                assert_eq!(u64::from(value.width()), width, "the width of {value}");
                constant(value)
            }
            Op::Undef => format!("{width}'bx"),
            Op::Read { signal, low } => {
                let of = self.sized(*signal);
                // A signal refused has no bits to hold it to.
                assert!(
                    low + width <= of || self.unsized_.contains(signal),
                    "%{} reads past `{}`",
                    id.index(),
                    module[*signal].name
                );
                format!(
                    "{}{}",
                    self.signals[signal.index()],
                    select(*low, width, of)
                )
            }
            Op::Not(of) => format!("~{}", self.of_width(*of, width)),
            Op::Parity(of) => {
                assert_eq!(width, 1, "the width of a parity");
                format!("^{}", self.operand(*of))
            }
            Op::Binary { op, lhs, rhs } => {
                let (text, signed, compares) = binary(*op);
                let given = self.width(*lhs);
                assert_eq!(
                    width,
                    if compares { 1 } else { given },
                    "the width of %{}",
                    id.index()
                );
                let (lhs, rhs) = (self.of_width(*lhs, given), self.of_width(*rhs, given));
                match (op, signed) {
                    // A shift is as signed as what it shifts.
                    (Binary::ShrS, _) => format!("$signed({lhs}) >>> {rhs}"),
                    (_, true) => format!("$signed({lhs}) {text} $signed({rhs})"),
                    (_, false) => format!("{lhs} {text} {rhs}"),
                }
            }
            Op::Mux { arms, other } => {
                let mut text = String::new();
                for arm in arms {
                    let select = self.of_width(arm.select, 1);
                    let then = self.of_width(arm.then, width);
                    write!(text, "{select} ? {then} : ").unwrap();
                }
                text + &self.of_width(*other, width)
            }
            Op::Extract { of, low } => {
                let from = self.width(*of);
                assert!(low + width <= from, "%{} is past its operand", id.index());
                format!("{}{}", self.operand(*of), select(*low, width, from))
            }
            Op::Concat(parts) => {
                let total: u64 = parts.iter().map(|&part| self.width(part)).sum();
                assert_eq!(total, width, "the width of %{}", id.index());
                // A sign extension repeats one operand many times.
                let parts: Vec<String> = (parts.chunk_by(|a, b| a == b))
                    .map(|same| match (self.operand(same[0]), same.len()) {
                        (part, 1) => part,
                        (part, times) => format!("{{{times}{{{part}}}}}"),
                    })
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
            Op::Pick { of, at, row } => {
                let from = self.width(*of);
                // A select needs a vector no narrower than itself.
                let least = width.max(2);
                let mut name = self.operand(*of);
                if from < least {
                    let padded = self.names.give(&format!("v{}_of", id.index()));
                    let text = format!("{{{}'bx, {name}}}", least - from);
                    self.wire(&padded, least, &text);
                    name = padded;
                }
                let size = from.max(least);
                let (at, wide) = self.bit(id, *at, *row, 0);
                let part = match width {
                    1 => String::new(),
                    _ => format!(" +: {width}"),
                };
                // An index past the word selects `x`, but Verilator drops
                // what an index has above the bits the word needs.
                match index_width(size) {
                    needed if wide > needed => format!(
                        "{at} < {wide}'d{size} ? {name}[{at}{}{part}] : {width}'bx",
                        select(0, needed, wide)
                    ),
                    _ => format!("{name}[{at}{part}]"),
                }
            }
            Op::Put {
                of,
                at,
                row,
                low,
                with,
            } => {
                // A shift drops the bits past the end, and all of them where
                // `at` is past it. An assignment to a part would need a
                // process, which runs only once something it reads changes.
                let given = self.width(*with);
                let of = self.of_width(*of, width);
                let (at, _) = self.bit(id, *at, *row, *low);
                let with = self.operand(*with);
                let (with, mask) = match width.checked_sub(given) {
                    None => (
                        format!("{with}{}", select(0, width, given)),
                        format!("{{{width}{{1'b1}}}}"),
                    ),
                    Some(0) => (with, format!("{{{width}{{1'b1}}}}")),
                    Some(above) => {
                        let above = zeros(above);
                        (
                            format!("{{{above}, {with}}}"),
                            format!("{{{above}, {{{given}{{1'b1}}}}}}"),
                        )
                    }
                };
                format!("({of} & ~({mask} << {at})) | ({with} << {at})")
            }
        }
    }

    /// The number of bit `low` of row `at`, which the value `id` starts at,
    /// and its width: enough that no row wraps around.
    fn bit(&mut self, id: ValueId, at: ValueId, row: u64, low: u64) -> (String, u64) {
        let (at, width) = (self.operand(at), self.width(at));
        if row == 1 && low == 0 {
            return (at, width);
        }
        let width = width + u64::from((row + low).ilog2()) + 1;
        let mut text = format!("{at} * {width}'d{row}");
        if low > 0 {
            write!(text, " + {width}'d{low}").unwrap();
        }
        let name = self.names.give(&format!("v{}_at", id.index()));
        self.wire(&name, width, &text);
        (name, width)
    }

    /// `part` as what a driver of `width` bits drives.
    fn part(&mut self, part: &Part) -> (String, u64) {
        let of = self.sized(part.signal);
        let (low, width) = match &part.bits {
            Bits::All => (0, of),
            Bits::Range(range) => (range.start, range.end - range.start),
            Bits::Some => panic!("a driver of some bits of a signal is not lowered"),
        };
        assert!(
            low + width <= of || self.unsized_.contains(&part.signal),
            "a driver past the end of `{}`",
            self.module[part.signal].name
        );
        let name = &self.signals[part.signal.index()];
        (format!("{name}{}", select(low, width, of)), width)
    }

    fn node(&mut self, id: usize) {
        let node = &self.module.nodes[id];
        match &node.kind {
            NodeKind::Opaque(stopped) => {
                let what = node.what.name();
                let message = match stopped.why {
                    Why::NotHardware(_) | Why::Unlowered(_) | Why::Unknown => {
                        format!("this `{what}` is not lowered")
                    }
                    Why::Undecided => "which arm of this is built is not known".to_string(),
                    Why::Unread(construct) => format!("this {construct} is not lowered"),
                };
                self.refuse_opaque(*stopped, node.source, message);
                return;
            }
            NodeKind::Simulation => {
                if !node.uses.writes.is_empty() {
                    let what = match node.what {
                        What::Initial => "this initial value".to_string(),
                        what => format!("what this `{}` writes", what.name()),
                    };
                    let message = format!("{what} is left out of the Verilog");
                    let warning = Diagnostic::warning(NOT_PRINTED, node.source.span, message)
                        .pointing("left out");
                    self.left_out.push((node.source.file, warning));
                }
                return;
            }
            _ => {}
        }
        let [part] = &node.uses.writes[..] else {
            panic!("a lowered node writes one part");
        };
        let (target, width) = self.part(part);
        if let NodeKind::Assign(value) = node.kind {
            let value = self.of_width(value, width);
            self.line(&format!("  assign {target} = {value};"));
            return;
        }
        // A signal may have some bits from a register and others from an
        // assignment, which no `reg` may, so what holds state is apart.
        let held = self.names.give(&format!("r{id}"));
        self.line(&format!("  reg {}{held};", range(width)));
        match &node.kind {
            NodeKind::Reg {
                clock,
                edge,
                enable,
                data,
                reset,
            } => {
                let mut events = format!("{} {}", event(*edge), self.of_width(*clock, 1));
                let mut body = String::new();
                if let Some(reset) = reset {
                    let signal = self.of_width(reset.signal, 1);
                    write!(events, " or {} {signal}", event(reset.edge)).unwrap();
                    let not = match reset.edge {
                        Edge::Pos => "",
                        Edge::Neg => "!",
                    };
                    let value = self.of_width(reset.value, width);
                    writeln!(body, "    if ({not}{signal}) {held} <= {value};").unwrap();
                    body.push_str("    else ");
                } else {
                    body.push_str("    ");
                }
                if let Some(enable) = enable {
                    write!(body, "if ({}) ", self.of_width(*enable, 1)).unwrap();
                }
                write!(body, "{held} <= {};", self.of_width(*data, width)).unwrap();
                self.line(&format!("  always @({events})\n{body}"));
            }
            NodeKind::Latch { enable, data } => {
                let enable = self.of_width(*enable, 1);
                let data = self.of_width(*data, width);
                self.line(&format!("  always @*\n    if ({enable}) {held} = {data};"));
            }
            NodeKind::Assign(_) | NodeKind::Opaque(_) | NodeKind::Simulation => unreachable!(),
        }
        self.line(&format!("  assign {target} = {held};"));
    }

    fn instance(&mut self, id: usize) {
        let instance = &self.module.instances[id];
        let of = match &instance.of {
            Of::Module(of) => *of,
            Of::Unknown(name) => {
                let message = format!("what `{name}` is, is not known");
                return self.refuse_symbol(instance.symbol, message);
            }
        };
        let given = match &self.printer.given[of.index()] {
            Ok(given) => given,
            Err(why) => return self.refuse_symbol(instance.symbol, why.clone()),
        };
        let array = match instance.dims.as_deref() {
            None => {
                let message = format!("the size of the array `{}` is not known", instance.name);
                return self.refuse_symbol(instance.symbol, message);
            }
            Some([]) => String::new(),
            Some([(left, right)]) => format!(" [{left}:{right}]"),
            // Verilog has arrays of one dimension. The last element is the
            // least significant's in either.
            Some(dims) => {
                let count: u64 = (dims.iter())
                    .map(|(left, right)| left.abs_diff(*right) + 1)
                    .product();
                format!(" [{}:0]", count - 1)
            }
        };
        let ports = self.printer.ports(of);
        let mut connections = Vec::new();
        for connection in &instance.connections {
            let place = (self.printer.modules.port_names(of))
                .position(|name| *name == *connection.port)
                .expect("a connection is of a port");
            let text = match &connection.link {
                Link::Opaque(stopped) => {
                    let message = format!(
                        "what `{}` of `{}` is connected to is not lowered",
                        connection.port, instance.name
                    );
                    self.refuse_opaque(*stopped, stopped.source, message);
                    continue;
                }
                Link::In(value) => self.operand(*value),
                Link::Out(parts) => {
                    let parts: Vec<String> = parts.iter().map(|part| self.part(part).0).collect();
                    match &parts[..] {
                        [part] => part.clone(),
                        parts => format!("{{{}}}", parts.join(", ")),
                    }
                }
            };
            connections.push(format!("    .{}({text})", ports[place]));
        }
        let name = self.names.give(&instance.name);
        let connections = match connections.is_empty() {
            true => String::new(),
            false => format!("\n{}\n  ", connections.join(",\n")),
        };
        let of = self.printer.name(of);
        let of = of.trim_end();
        self.line(&format!("  {of}{given} {name}{array} ({connections});"));
    }
}

/// The range a signal of `width` bits is declared with, and a space.
fn range(width: u64) -> String {
    match width {
        1 => String::new(),
        _ => format!("[{}:0] ", width - 1),
    }
}

/// What selects `width` bits from `low` up of a name `of` bits wide:
/// nothing for all of it, as one bit declared alone has none to select.
fn select(low: u64, width: u64, of: u64) -> String {
    match width {
        _ if low == 0 && width == of => String::new(),
        1 => format!("[{low}]"),
        _ => format!("[{}:{low}]", low + width - 1),
    }
}

/// How many bits an index of a word of `size` bits, two or more, takes.
fn index_width(size: u64) -> u64 {
    u64::from((size - 1).ilog2()) + 1
}

/// `width` of them. Verilator reads no number of more than 65536 bits.
fn zeros(width: u64) -> String {
    const MOST: u64 = 1 << 16;
    if width <= MOST {
        return format!("{width}'h0");
    }
    let rest = match width % MOST {
        0 => MOST,
        rest => rest,
    };
    let most = format!(", {MOST}'h0").repeat(((width - rest) / MOST) as usize);
    format!("{{{rest}'h0{most}}}")
}

/// In hexadecimal, without a sign.
fn constant(value: &astli_sema::Bits) -> String {
    let width = value.width();
    let digits: String = (0..width.div_ceil(4))
        .rev()
        .map(|digit| {
            let value = (digit * 4..width.min(digit * 4 + 4))
                .map(|bit| match value.bit(bit) {
                    Bit::Zero => 0,
                    Bit::One => 1 << (bit % 4),
                    Bit::X | Bit::Z => panic!("a constant with an unknown bit"),
                })
                .sum();
            char::from_digit(value, 16).expect("a digit of four bits")
        })
        .collect();
    let digits = digits.trim_start_matches('0');
    match digits {
        "" => zeros(width.into()),
        _ => format!("{width}'h{digits}"),
    }
}

/// The operator, whether it reads its operands signed, and whether it
/// compares them.
fn binary(op: Binary) -> (&'static str, bool, bool) {
    match op {
        Binary::And => ("&", false, false),
        Binary::Or => ("|", false, false),
        Binary::Xor => ("^", false, false),
        Binary::Add => ("+", false, false),
        Binary::Sub => ("-", false, false),
        Binary::Mul => ("*", false, false),
        Binary::DivU => ("/", false, false),
        Binary::DivS => ("/", true, false),
        Binary::RemU => ("%", false, false),
        Binary::RemS => ("%", true, false),
        Binary::Shl => ("<<", false, false),
        Binary::ShrU => (">>", false, false),
        Binary::ShrS => (">>>", true, false),
        Binary::Eq => ("==", false, true),
        Binary::Ne => ("!=", false, true),
        Binary::LtU => ("<", false, true),
        Binary::LtS => ("<", true, true),
        Binary::LeU => ("<=", false, true),
        Binary::LeS => ("<=", true, true),
    }
}

fn event(edge: Edge) -> &'static str {
    match edge {
        Edge::Pos => "posedge",
        Edge::Neg => "negedge",
    }
}

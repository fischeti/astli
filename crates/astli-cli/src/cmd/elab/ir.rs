//! The word IR as JSON, which `elab --ir --json` writes.

use astli_ir::{
    Arm, Bits, Connection, Direction, Instance, Link, Module, Modules, Node, NodeKind, Of, Op,
    Part, Reset, Signal, Source, Stopped, Value, ValueId, Why,
};
use astli_sema::{Built, Design};

use super::{Written, dimensions, integer, literal};
use crate::analysis::{Analysis, Elaborated};
use crate::json::Json;

/// How deep a module stands in the document.
const DEPTH: usize = 2;

/// The word IR of the design the tops build:
///
/// ```json
/// {"tops": [{"name": "soc", "definition": "soc", "module": 0}],
///  "modules": [{"id": 0, "definition": "soc", "at": "soc",
///               "path": "rtl/soc.sv", "line": 3, "extern": false,
///               "signals": [...], "values": [...], "nodes": [...],
///               "instances": [...]}]}
/// ```
///
/// A module is named by its `id`, a value by its `id` in its module, and a
/// signal by its name.
pub fn json(analysis: &Analysis) -> Json {
    let built = Built::new(&analysis.elaboration, &analysis.bodies());
    let modules = Modules::new(&analysis.elaboration, &built);
    let graph = Graph {
        design: analysis.elaboration.design(),
        modules: &modules,
        places: Written::new(analysis),
    };
    let tops = analysis.tops.iter().map(|Elaborated { top, body, .. }| {
        let module = modules.of_body(*body);
        Json::object([
            ("name", Json::str(&top.name)),
            ("definition", Json::str(&top.module)),
            ("module", Json::or_null(module, |id| index(id.index()))),
        ])
    });
    Json::object([
        ("tops", Json::Array(tops.collect())),
        (
            "modules",
            Json::Array(modules.each(|module| graph.module(&module).written(DEPTH))),
        ),
    ])
}

/// What writes each module.
struct Graph<'a> {
    design: &'a Design,
    modules: &'a Modules<'a>,
    places: Written,
}

impl Graph<'_> {
    fn module(&self, module: &Module) -> Json {
        let name = &self.design.symbol(module.definition).name;
        let (path, line) = self.places.place((module.definition.file, name.span));
        let signals = (module.signals.iter().enumerate()).map(|(at, signal)| {
            // The ports' are the first, in their order.
            self::signal(signal, module.ports.get(at).map(|port| port.direction))
        });
        let values = (module.values.iter().enumerate()).map(|(id, it)| value(module, id, it));
        let nodes = module.nodes.iter().map(|node| self.node(module, node));
        let instances = (module.instances.iter()).map(|instance| self.instance(module, instance));
        Json::object([
            ("id", index(module.id.index())),
            ("definition", Json::str(&*name.text)),
            ("at", Json::str(self.modules.path(module.id))),
            ("path", path),
            ("line", line),
            ("extern", Json::Bool(module.prototype)),
            ("signals", Json::Array(signals.collect())),
            ("values", Json::Array(values.collect())),
            ("nodes", Json::Array(nodes.collect())),
            ("instances", Json::Array(instances.collect())),
        ])
    }

    /// A node by its kind, with the values it is given and what it comes
    /// from.
    fn node(&self, module: &Module, node: &Node) -> Json {
        let kind = |kind| ("kind", Json::str(kind));
        let mut fields = match &node.kind {
            NodeKind::Assign(value) => vec![kind("assign"), ("value", id(*value))],
            NodeKind::Reg {
                clock,
                edge,
                enable,
                data,
                reset,
            } => vec![
                kind("reg"),
                ("clock", id(*clock)),
                ("edge", Json::str(edge.name())),
                ("enable", Json::or_null(*enable, id)),
                ("data", id(*data)),
                ("reset", Json::or_null(reset.as_ref(), self::reset)),
            ],
            NodeKind::Latch { enable, data } => {
                vec![kind("latch"), ("enable", id(*enable)), ("data", id(*data))]
            }
            NodeKind::Opaque(stopped) => vec![kind("opaque"), ("cause", self.cause(stopped))],
            NodeKind::Simulation => vec![kind("simulation")],
        };
        let (path, line) = self.place(&node.source);
        fields.extend([
            ("from", Json::str(node.what.name())),
            ("path", path),
            ("line", line),
            ("reads", parts(module, &node.uses.reads)),
            ("writes", parts(module, &node.uses.writes)),
            ("beyond", Json::Bool(node.uses.beyond)),
        ]);
        Json::object(fields)
    }

    /// Why something is opaque, what it is where that is known, and where
    /// that stands.
    fn cause(&self, stopped: &Stopped) -> Json {
        let (why, construct) = match stopped.why {
            Why::NotHardware(what) => ("not hardware", Some(what.to_string())),
            Why::Unlowered(what) => ("not lowered", Some(what.to_string())),
            Why::Unknown => ("unknown", None),
            Why::Undecided => ("undecided", None),
            Why::Unread(construct) => ("unread", Some(construct.to_string())),
        };
        let (path, line) = self.place(&stopped.source);
        Json::object([
            ("why", Json::str(why)),
            ("construct", Json::or_null(construct, Json::str)),
            ("path", path),
            ("line", line),
        ])
    }

    /// An instance, its module null where no file declares it.
    fn instance(&self, module: &Module, instance: &Instance) -> Json {
        let (definition, of) = match &instance.of {
            Of::Module(id) => {
                let definition = self.design.symbol(self.modules.definition(*id));
                (&*definition.name.text, Some(id.index()))
            }
            Of::Unknown(name) => (&**name, None),
        };
        let (path, line) = self.place(&instance.source);
        let connections = (instance.connections.iter()).map(|it| self.connection(module, it));
        Json::object([
            ("name", Json::str(&*instance.name)),
            ("definition", Json::str(definition)),
            ("module", Json::or_null(of, index)),
            ("dims", dimensions(instance.dims.as_deref())),
            ("path", path),
            ("line", line),
            ("connections", Json::Array(connections.collect())),
        ])
    }

    /// A port with the value it is given, or the parts of signals it is one
    /// with or drives, or why neither is known.
    fn connection(&self, module: &Module, connection: &Connection) -> Json {
        let (mut value, mut to, mut cause) = (Json::Null, Json::Null, Json::Null);
        match &connection.link {
            Link::In(given) => value = id(*given),
            Link::Out(driven) => to = parts(module, driven),
            Link::Opaque(stopped) => cause = self.cause(stopped),
        }
        let direction = connection.direction.map(Direction::name);
        Json::object([
            ("port", Json::str(&*connection.port)),
            ("direction", Json::or_null(direction, Json::str)),
            ("value", value),
            ("to", to),
            ("cause", cause),
            ("reads", parts(module, &connection.uses.reads)),
            ("writes", parts(module, &connection.uses.writes)),
            ("beyond", Json::Bool(connection.uses.beyond)),
        ])
    }

    fn place(&self, source: &Source) -> (Json, Json) {
        self.places.place((source.file, source.span))
    }
}

/// A signal, and its direction if it is a port's.
fn signal(signal: &Signal, direction: Option<Direction>) -> Json {
    Json::object([
        ("name", Json::str(&*signal.name)),
        (
            "direction",
            Json::or_null(direction.map(Direction::name), Json::str),
        ),
        ("net", Json::Bool(signal.net)),
        ("type", Json::str(signal.ty.to_string())),
        ("width", Json::or_null(signal.width(), Json::int)),
    ])
}

/// A value by its operation, with what that is given.
fn value(module: &Module, at: usize, value: &Value) -> Json {
    let (op, given) = match &value.op {
        Op::Constant(bits) => {
            let constant = astli_sema::Value::Bits(bits.clone());
            let integer = Json::or_null(integer(&constant), Json::Int);
            (
                "constant",
                vec![("value", literal(&constant)), ("integer", integer)],
            )
        }
        Op::Undef => ("undef", vec![]),
        Op::Read { signal, low } => {
            let name = Json::str(&*module[*signal].name);
            ("read", vec![("signal", name), ("low", Json::int(*low))])
        }
        Op::Not(of) => ("not", vec![("of", id(*of))]),
        Op::Parity(of) => ("parity", vec![("of", id(*of))]),
        Op::Binary { op, lhs, rhs } => (op.name(), vec![("lhs", id(*lhs)), ("rhs", id(*rhs))]),
        Op::Mux {
            arms,
            other,
            unique,
        } => {
            let arm = |arm: &Arm| Json::object([("if", id(arm.select)), ("then", id(arm.then))]);
            let arms = Json::Array(arms.iter().map(arm).collect());
            (
                "mux",
                vec![
                    ("arms", arms),
                    ("else", id(*other)),
                    ("unique", Json::Bool(*unique)),
                ],
            )
        }
        Op::Extract { of, low } => ("extract", vec![("of", id(*of)), ("low", Json::int(*low))]),
        Op::Concat(parts) => {
            let parts = parts.iter().map(|&part| id(part)).collect();
            ("concat", vec![("of", Json::Array(parts))])
        }
        Op::Pick { of, at, row } => (
            "pick",
            vec![("of", id(*of)), ("at", id(*at)), ("row", Json::int(*row))],
        ),
        Op::Put {
            of,
            at,
            row,
            low,
            with,
        } => (
            "put",
            vec![
                ("of", id(*of)),
                ("at", id(*at)),
                ("row", Json::int(*row)),
                ("low", Json::int(*low)),
                ("with", id(*with)),
            ],
        ),
    };
    let named = [
        ("id", index(at)),
        ("width", Json::int(value.width)),
        ("op", Json::str(op)),
    ];
    Json::object(named.into_iter().chain(given))
}

fn reset(reset: &Reset) -> Json {
    Json::object([
        ("signal", id(reset.signal)),
        ("edge", Json::str(reset.edge.name())),
        ("value", id(reset.value)),
    ])
}

/// Parts of signals, each from its bit `low` up; of which bits some index
/// picks at run time, `low` and `width` are null.
fn parts(module: &Module, parts: &[Part]) -> Json {
    let part = |part: &Part| {
        let signal = &module[part.signal];
        let (low, width) = match &part.bits {
            Bits::All => (Some(0), signal.width()),
            Bits::Range(bits) => (Some(bits.start), Some(bits.end - bits.start)),
            Bits::Some => (None, None),
        };
        Json::object([
            ("signal", Json::str(&*signal.name)),
            ("low", Json::or_null(low, Json::int)),
            ("width", Json::or_null(width, Json::int)),
            ("certain", Json::Bool(part.certain)),
        ])
    };
    Json::Array(parts.iter().map(part).collect())
}

fn id(value: ValueId) -> Json {
    index(value.index())
}

fn index(at: usize) -> Json {
    Json::int(at as u64)
}

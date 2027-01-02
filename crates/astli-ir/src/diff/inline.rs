//! Putting the hardware of an instance in place of it.

use std::collections::BTreeSet;

use super::{Version, bits_of, last};
use crate::{
    Bits, Direction, Link, Module, ModuleId, Node, NodeKind, Of, Op, Part, SignalId, Uses, Value,
    ValueId, What,
};

/// What `id` and all below it hold.
#[derive(Default)]
struct Held {
    /// The names of the registers, latches and instances, each without what it
    /// stands in.
    names: BTreeSet<String>,
    /// Whether there is more than logic.
    state: bool,
    seen: Vec<ModuleId>,
}

impl Held {
    fn add(&mut self, version: &Version, id: ModuleId) {
        if self.seen.contains(&id) {
            return;
        }
        self.seen.push(id);
        let module = &version.modules[id.index()];
        let logic = |node: &Node| matches!(node.kind, NodeKind::Assign(_) | NodeKind::Simulation);
        self.state |= module.prototype || !module.nodes.iter().all(logic);
        let registers = registers(module).map(|it| last(&module[it].name).to_string());
        self.names.extend(registers);
        for instance in &module.instances {
            self.names.insert(last(&instance.name).to_string());
            match instance.of {
                Of::Module(below) => self.add(version, below),
                Of::Unknown(_) => self.state = true,
            }
        }
    }
}

/// The signals a register or a latch gives its value.
fn registers(module: &Module) -> impl Iterator<Item = SignalId> {
    (module.nodes.iter())
        .filter(|node| matches!(node.kind, NodeKind::Reg { .. } | NodeKind::Latch { .. }))
        .flat_map(|node| node.uses.writes.iter().map(|part| part.signal))
}

/// `module` with what its instance at `at` is of in place of it, or `None`
/// where a connection says too little for that.
fn inlined(module: &Module, at: usize, inner: &Module) -> Option<Module> {
    let mut whole = module.clone();
    let instance = whole.instances.remove(at);
    let (signals, values) = (whole.signals.len(), whole.values.len());
    let signal = |id: SignalId| SignalId::new(signals + id.index());
    let value = |id: ValueId| ValueId::new(values + id.index());
    let moved = |uses: &Uses| {
        let mut uses = uses.clone();
        for part in uses.reads.iter_mut().chain(&mut uses.writes) {
            part.signal = signal(part.signal);
        }
        uses
    };
    for it in &inner.signals {
        let mut it = it.clone();
        it.name = format!("{}.{}", instance.name, it.name).into();
        whole.signals.push(it);
    }
    for it in &inner.values {
        let mut it = it.clone();
        it.op.operands(|operand| *operand = value(*operand));
        if let Op::Read { signal: of, .. } = &mut it.op {
            *of = signal(*of);
        }
        whole.values.push(it);
    }
    for it in &inner.nodes {
        let mut it = it.clone();
        it.kind.values(|of| *of = value(*of));
        it.uses = moved(&it.uses);
        whole.nodes.push(it);
    }
    for it in &inner.instances {
        let mut it = it.clone();
        it.name = format!("{}.{}", instance.name, it.name).into();
        for connection in &mut it.connections {
            connection.uses = moved(&connection.uses);
            match &mut connection.link {
                Link::In(of) => *of = value(*of),
                Link::Out(parts) => {
                    for part in parts {
                        part.signal = signal(part.signal);
                    }
                }
                Link::Opaque(_) => {}
            }
        }
        whole.instances.push(it);
    }
    for connection in &instance.connections {
        let port = inner.ports.iter().find(|it| {
            inner[it.signal].name == connection.port && Some(it.direction) == connection.direction
        })?;
        let width = inner[port.signal].width()?;
        let all = Part {
            signal: signal(port.signal),
            bits: Bits::All,
            certain: true,
        };
        let mut assign = |value: ValueId, reads: Vec<Part>, to: Part| {
            whole.nodes.push(Node {
                kind: NodeKind::Assign(value),
                what: What::Connection,
                driver: astli_sema::Driver::Instance(instance.symbol.symbol),
                source: instance.source,
                uses: Uses {
                    reads,
                    writes: vec![to],
                    ..Uses::default()
                },
            });
        };
        match (&connection.link, port.direction) {
            (Link::In(value), Direction::Input) => {
                assign(*value, connection.uses.reads.clone(), all);
            }
            (Link::Out(parts), Direction::Output) => {
                let mut low = 0;
                for part in parts.iter().rev() {
                    let bits = bits_of(part, module[part.signal].width()?)?;
                    let count = bits.end - bits.start;
                    whole.values.push(Value {
                        op: Op::Read {
                            signal: all.signal,
                            low,
                        },
                        width: count,
                        source: instance.source,
                    });
                    let value = ValueId::new(whole.values.len() - 1);
                    assign(value, vec![all.clone()], part.clone());
                    low += count;
                }
                debug_assert_eq!(low, width, "as wide as the port");
            }
            _ => return None,
        }
    }
    Some(whole)
}

/// `module` with an instance that only it has replaced by its hardware, if that
/// is logic alone, or registers or instances that only `other` has are in
/// there by name: they are in a module of their own now.
pub fn moved((version, module): (&Version, &Module), other: &Module) -> Option<Module> {
    let names = |module: &Module| -> BTreeSet<String> {
        let registers = registers(module).map(|it| module[it].name.to_string());
        let instances = module.instances.iter().map(|it| it.name.to_string());
        registers.chain(instances).collect()
    };
    let (here, there) = (names(module), names(other));
    let missing: BTreeSet<&str> = there.difference(&here).map(|it| last(it)).collect();
    (module.instances.iter().enumerate())
        .filter(|(_, it)| !there.contains(&*it.name) && it.dims.as_ref().is_some_and(Vec::is_empty))
        .find_map(|(at, it)| {
            let Of::Module(id) = it.of else {
                return None;
            };
            let mut held = Held::default();
            held.add(version, id);
            let moved = held.names.iter().any(|it| missing.contains(&**it));
            if held.state && !moved || held.seen.contains(&module.id) {
                return None;
            }
            let inner = &version.modules[id.index()];
            if inner.prototype {
                return None;
            }
            inlined(module, at, inner)
        })
}

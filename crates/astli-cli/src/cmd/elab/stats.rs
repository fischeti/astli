//! `astli elab --stats`: the flip-flops and latches of each instance.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use astli_ir::{ModuleId, Modules, NodeKind, Of, State};
use astli_sema::Built;

use crate::analysis::Analysis;
use crate::render::plural;
use crate::run::Run;
use crate::term;

/// What is read of a module, whose graph is then dropped.
struct Counted {
    definition: String,
    /// What it holds itself, then with all below it once that is asked for.
    own: State,
    whole: Option<State>,
    /// Whether what it holds is being summed up.
    open: bool,
    /// How much of it is not lowered.
    opaque: usize,
    /// Whether only its ports are declared.
    prototype: bool,
    /// Each instance, with how many elements it has, if that is known.
    instances: Vec<(Box<str>, Of, Option<u64>)>,
}

struct Counts {
    /// By their ids.
    modules: Vec<Counted>,
    /// How many instances the counts are short of, by what is wrong with them.
    short: BTreeMap<String, usize>,
}

/// A tree of what each top holds: its flip-flops, how many of them are in
/// arrays, and its latches, and the same of each instance that holds any, the
/// largest first. What the counts leave out is a warning.
pub fn stats(analysis: &Analysis, depth: usize, run: &Run) -> String {
    let elaboration = &analysis.elaboration;
    let built = Built::new(elaboration, &analysis.bodies());
    let modules = Modules::new(elaboration, &built);
    let counted = modules.each(|module| {
        let opaque = |kind| matches!(kind, NodeKind::Opaque(_));
        Counted {
            definition: (elaboration.design().symbol(module.definition).name.text).to_string(),
            own: module.state(),
            whole: None,
            open: false,
            opaque: module.nodes.iter().filter(|it| opaque(it.kind)).count(),
            prototype: module.prototype,
            instances: (module.instances.iter())
                .map(|it| (it.name.clone(), it.of.clone(), it.count()))
                .collect(),
        }
    });
    let mut counts = Counts {
        modules: counted,
        short: BTreeMap::new(),
    };

    let mut lines = Vec::new();
    for top in modules.tops() {
        lines.push((
            counts.modules[top.index()].definition.clone(),
            counts.whole(top),
        ));
        counts.below(top, 1, depth, &mut lines);
    }
    counts.warn(run);
    table(&lines)
}

impl Counts {
    /// What `id` holds with all below it. An instance of a module in itself
    /// is taken out, as the tree below it never ends.
    fn whole(&mut self, id: ModuleId) -> State {
        let module = &mut self.modules[id.index()];
        if let Some(whole) = module.whole {
            return whole;
        }
        module.open = true;
        let mut whole = module.own;
        let mut instances = std::mem::take(&mut module.instances);
        instances.retain(|(_, of, count)| {
            let &Of::Module(below) = of else {
                return true;
            };
            if self.modules[below.index()].open {
                let name = &self.modules[below.index()].definition;
                *(self.short.entry(format!("of `{name}` in itself"))).or_default() += 1;
                return false;
            }
            add(&mut whole, self.whole(below), count.unwrap_or(1));
            true
        });
        let module = &mut self.modules[id.index()];
        (module.open, module.whole, module.instances) = (false, Some(whole), instances);
        whole
    }

    /// Adds a line for each instance of `id` that holds something, and one for
    /// what `id` holds beside them. Instances of one body whose names differ
    /// in an index alone share a line.
    fn below(&self, id: ModuleId, level: usize, depth: usize, lines: &mut Vec<(String, State)>) {
        if level > depth {
            return;
        }
        let Counted { own, instances, .. } = &self.modules[id.index()];
        let mut groups: BTreeMap<(String, ModuleId), (usize, u64)> = BTreeMap::new();
        for (at, (name, of, count)) in instances.iter().enumerate() {
            if let &Of::Module(below) = of {
                groups.entry((any_index(name), below)).or_insert((at, 0)).1 += count.unwrap_or(1);
            }
        }
        let mut groups: Vec<_> = (groups.into_iter())
            .map(|((any, below), (at, count))| {
                let Counted {
                    definition, whole, ..
                } = &self.modules[below.index()];
                let name = match count {
                    1 => format!("{}: {definition}", instances[at].0),
                    _ => format!("{any}: {definition} x{count}"),
                };
                let mut state = State::default();
                add(&mut state, whole.unwrap_or_default(), count);
                (state, at, name, below)
            })
            .filter(|(state, ..)| *state != State::default())
            .collect();
        groups.sort_by_key(|(state, at, ..)| (Reverse(state.flops + state.latches), *at));

        let indent = "  ".repeat(level);
        let alone = groups.is_empty();
        for (state, _, name, below) in groups {
            lines.push((format!("{indent}{name}"), state));
            self.below(below, level + 1, depth, lines);
        }
        if !alone && *own != State::default() {
            lines.push((format!("{indent}(its own)"), *own));
        }
    }

    /// Says what the counts are short of.
    fn warn(mut self, run: &Run) {
        for (_, of, count) in self.modules.iter().flat_map(|it| &it.instances) {
            let (name, prototype) = match of {
                Of::Unknown(name) => (&**name, true),
                Of::Module(id) => {
                    let module = &self.modules[id.index()];
                    (&*module.definition, module.prototype)
                }
            };
            let what = match count {
                _ if prototype => format!("of `{name}`, which has no body"),
                None => format!("of `{name}` in an array of unknown size, counted as one"),
                Some(_) => continue,
            };
            *self.short.entry(what).or_default() += 1;
        }
        let opaque: usize = self.modules.iter().map(|it| it.opaque).sum();
        if opaque == 0 && self.short.is_empty() {
            return;
        }
        let mut warning = term::warning("the counts are incomplete");
        for (what, count) in self.short {
            warning = warning.note(format!("{} {what}", plural(count, "instance")));
        }
        if opaque > 0 {
            let constructs = plural(opaque, "construct");
            warning = warning
                .note(format!(
                    "{constructs} that astli does not lower to hardware"
                ))
                .help("`astli elab --ir` shows each as `opaque`");
        }
        warning.report(run);
    }
}

fn add(to: &mut State, state: State, times: u64) {
    to.flops += state.flops * times;
    to.arrays += state.arrays * times;
    to.latches += state.latches * times;
}

/// `name` with a `*` for each index in it.
fn any_index(name: &str) -> String {
    let mut parts = name.split('[');
    let mut text = parts.next().unwrap_or_default().to_string();
    for part in parts {
        match part.split_once(']') {
            Some((index, rest)) if index.parse::<i64>().is_ok() => {
                text += "[*]";
                text += rest;
            }
            _ => {
                text.push('[');
                text += part;
            }
        }
    }
    text
}

fn table(lines: &[(String, State)]) -> String {
    let head = ["", "flip-flops", "in arrays", "latches"].map(String::from);
    let rows = lines.iter().map(|(name, it)| {
        let [flops, arrays, latches] = [it.flops, it.arrays, it.latches].map(grouped);
        [name.clone(), flops, arrays, latches]
    });
    let rows: Vec<_> = std::iter::once(head).chain(rows).collect();
    let width = |at: usize| rows.iter().map(|row| row[at].chars().count()).max();
    let [name, flops, arrays, latches] = [0, 1, 2, 3].map(|at| width(at).unwrap_or_default());
    (rows.iter())
        .map(|[a, b, c, d]| format!("{a:name$}  {b:>flops$}  {c:>arrays$}  {d:>latches$}\n"))
        .collect()
}

/// `count` with a comma between each three digits.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

//! The values of a design cut into parts, each run only if something it reads
//! has changed, and those into functions.

use rustc_hash::FxHashMap;

use crate::activity::{Activity, Samples};
use crate::graph::{Graph, Id, Op};
use crate::wide::words;

/// The most values one function makes, or registers it loads: the time to
/// compile one grows faster than the function.
pub const CHUNK: usize = 1024;

/// As that where parts may always run: the longer a function, the fewer values
/// it passes on through the memory.
const CHUNK_ALWAYS: usize = 10_000;

/// The most values of a part. A larger one runs more often, and a smaller one
/// passes more of what it makes to others.
const PART: usize = 64;

/// As that, where it is known how often each would run.
const PART_RECORDED: usize = 800;

/// About how long each of these takes, found with CoreMark on two cores: to
/// test a flag, to guess wrong whether it is set, to run an instruction, and
/// to pass on a word with a flag to set where it changed and without one.
const TEST: f64 = 4.0;
const GUESS: f64 = 10.0;
const INSTRUCTION: f64 = 0.4;
const COMPARE: f64 = 4.0;
const STORE: f64 = 2.0;

/// To guess wrong where parts may always run. It stands for more than that: what
/// always runs a compiler of C makes much faster.
const GUESS_ALWAYS: f64 = 60.0;

/// How much of the whole design still runs if no part is ever skipped. The
/// sides of its choices are longest then, and only one of each runs.
const WHOLE: f64 = 0.75;

/// Values that are computed together, if something one of them reads has
/// changed, or always.
pub struct Part {
    pub values: Vec<Id>,
    pub always: bool,
}

/// About how many instructions an operation is.
pub fn cost(graph: &Graph, id: Id) -> f64 {
    let of = &graph[id];
    let each = match &of.op {
        Op::Extract { .. } | Op::Not(_) | Op::State(_) => 1,
        Op::Concat(parts) => parts.len(),
        Op::Pick { .. } => 3,
        _ => 2,
    };
    (each * words(of.width)) as f64
}

/// The functions that make `order`, each by its parts. Without `activity` it
/// is cut where the fewest words pass from one part to another, and with it
/// where a cycle takes the least, by parts that always run too if `may_always`.
pub fn functions(
    graph: &Graph,
    order: &[Id],
    activity: Option<&Activity>,
    may_always: bool,
) -> Vec<Vec<Part>> {
    let chunk = match activity {
        Some(_) if may_always => CHUNK_ALWAYS,
        _ => CHUNK,
    };
    let mut functions: Vec<Vec<Part>> = Vec::new();
    let mut room = 0;
    for mut part in parts(graph, order, activity, may_always) {
        let has = part.values.len();
        match functions.last_mut() {
            Some(function) if has <= room && function.len() < 63 => {
                room -= has;
                match function.last_mut() {
                    Some(last) if last.always && part.always => {
                        last.values.append(&mut part.values);
                    }
                    _ => function.push(part),
                }
            }
            _ => {
                room = chunk - has;
                functions.push(vec![part]);
            }
        }
    }
    functions
}

fn parts(graph: &Graph, order: &[Id], activity: Option<&Activity>, may_always: bool) -> Vec<Part> {
    let places: FxHashMap<Id, usize> = (order.iter().enumerate())
        .map(|(place, &id)| (id, place))
        .collect();
    let mut last: Vec<usize> = (0..order.len()).collect();
    for (place, &id) in order.iter().enumerate() {
        graph[id].op.operands(|of| {
            if let Some(&of) = places.get(&of) {
                last[of] = place;
            }
        });
    }
    let has: Vec<f64> = (order.iter())
        .map(|&id| words(graph.width(id)) as f64)
        .collect();
    let recorded = activity.map(|activity| Recorded {
        activity,
        work: order.iter().map(|&id| cost(graph, id)).collect(),
        read: order.iter().map(|&id| activity.reads(graph, id)).collect(),
    });
    let most = recorded.as_ref().map_or(PART, |_| PART_RECORDED);
    // The least it takes to run what is before each place, and where the part
    // that ends there begins then, and whether it always runs.
    let mut best = vec![(0.0, 0, false)];
    for end in 1..=order.len() {
        let (mut passed, mut work, mut read) = (0.0, 0.0, Samples::default());
        let mut least = (f64::MAX, 0, false);
        for begin in (end.saturating_sub(most)..end).rev() {
            if last[begin] >= end {
                passed += has[begin];
            }
            let (takes, always) = match &recorded {
                // To test a flag takes as long as to pass about two words.
                None => (passed + 2.0, false),
                Some(recorded) => {
                    work += recorded.work[begin];
                    let more = read.iter_mut().zip(&recorded.read[begin]);
                    more.for_each(|(read, it)| *read |= it);
                    takes(passed, work, recorded.activity.often(&read), may_always)
                }
            };
            let takes = best[begin].0 + takes;
            if takes < least.0 {
                least = (takes, begin, always);
            }
        }
        best.push(least);
    }
    let mut end = order.len();
    if let Some(recorded) = recorded.filter(|_| may_always) {
        let all: f64 = recorded.work.iter().sum();
        if WHOLE * INSTRUCTION * all < best[end].0 {
            let part = |values: &[Id]| Part {
                values: values.to_vec(),
                always: true,
            };
            return order.chunks(PART_RECORDED).map(part).collect();
        }
    }
    let mut parts = Vec::new();
    while end > 0 {
        let (_, begin, always) = best[end];
        let values = order[begin..end].to_vec();
        parts.push(Part { values, always });
        end = begin;
    }
    parts.reverse();
    parts
}

/// What was recorded of values in their order.
struct Recorded<'a> {
    activity: &'a Activity,
    work: Vec<f64>,
    read: Vec<Samples>,
}

/// How long a part takes in a cycle that does so much work, passes on so many
/// words, and has to run so `often`, and whether it always runs then.
fn takes(passed: f64, work: f64, often: f64, may_always: bool) -> (f64, bool) {
    let guess = if may_always { GUESS_ALWAYS } else { GUESS };
    let skipped =
        TEST + guess * often.min(1.0 - often) + often * (INSTRUCTION * work + COMPARE * passed);
    if !may_always {
        return (skipped, false);
    }
    let always = INSTRUCTION * work + STORE * passed;
    (skipped.min(always), always < skipped)
}

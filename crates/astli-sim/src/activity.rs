//! Which values of a design change while it runs.

use crate::graph::{Graph, Id, Op};
use crate::plan::Plan;
use crate::wide::words;

/// A bit for each of the cycles looked at.
pub type Samples = [u64; 8];
const MOST: usize = 64 * 8;
/// How many of them show how often something changes.
pub const ENOUGH: usize = MOST / 2;

/// In which of some cycles, spread over a whole run, each value was another
/// than in the cycle before. A cycle is each time everything is computed.
pub struct Activity {
    /// Where each value is, in words, and how many it has.
    places: Vec<(Id, usize, usize)>,
    /// By the ids of the values.
    changed: Vec<Samples>,
    taken: usize,
    /// How many cycles have run, and one of how many is looked at.
    cycles: usize,
    every: usize,
    /// The memory in the cycle before one that is looked at, of one instance
    /// of what this is for: each in turn.
    before: Vec<u64>,
    begin: usize,
    size: usize,
}

impl Activity {
    pub fn new(plan: &Plan) -> Activity {
        let graph = &plan.unit.graph;
        let mut places: Vec<_> = (graph.ids())
            .filter_map(|id| Some((id, plan.held(id)? as usize / 8, words(graph.width(id)))))
            .collect();
        places.sort_unstable_by_key(|it| it.1);
        Activity {
            places,
            changed: vec![Samples::default(); graph.ids().len()],
            taken: 0,
            cycles: 0,
            every: 2,
            before: Vec::new(),
            begin: 0,
            size: plan.size as usize / 8,
        }
    }

    /// Looks at the memory each time everything is computed, where the
    /// instances begin at `begins`.
    pub fn look(&mut self, memory: &[u64], begins: &[usize]) {
        // Not at the same place of each stretch, or it might always be the
        // same of a few steps that a clock takes.
        let stretch = (self.cycles / self.every) as u32;
        let place = stretch.wrapping_mul(0x9e37_79b9) as usize >> 8 & (self.every / 2 - 1);
        match (self.cycles % self.every).wrapping_sub(place) {
            0 => {
                self.before.clear();
                self.begin = begins[stretch as usize % begins.len()];
                let memory = &memory[self.begin..][..self.size];
                self.before.extend_from_slice(memory);
            }
            1 => {
                if self.taken == MOST {
                    self.halve();
                }
                let memory = &memory[self.begin..];
                let (word, bit) = (self.taken / 64, 1 << (self.taken % 64));
                for &(id, at, words) in &self.places {
                    if self.before[at..][..words] != memory[at..][..words] {
                        self.changed[id.index()][word] |= bit;
                    }
                }
                self.taken += 1;
            }
            _ => {}
        }
        self.cycles += 1;
    }

    /// Forgets every second cycle looked at, and looks at half as many.
    fn halve(&mut self) {
        for samples in &mut self.changed {
            let mut kept = Samples::default();
            for at in 0..MOST / 2 {
                let bit = samples[at / 32] >> (at % 32 * 2) & 1;
                kept[at / 64] |= bit << (at % 64);
            }
            *samples = kept;
        }
        self.taken /= 2;
        self.every *= 2;
    }

    /// How many cycles were looked at.
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// When something that a value is computed from changed.
    pub fn reads(&self, graph: &Graph, id: Id) -> Samples {
        let mut any = Samples::default();
        let mut add = |of: Id| {
            let changed = &self.changed[of.index()];
            any.iter_mut().zip(changed).for_each(|(any, it)| *any |= it);
        };
        match graph[id].op {
            Op::State(_) => add(id),
            ref op => op.operands(add),
        }
        any
    }

    /// In how many of the cycles that is, of 1.
    pub fn often(&self, samples: &Samples) -> f64 {
        let ones: u32 = samples.iter().map(|it| it.count_ones()).sum();
        f64::from(ones) / self.taken.max(1) as f64
    }
}

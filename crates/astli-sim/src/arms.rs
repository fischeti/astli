//! What only one side of a choice needs, so that only the side that is taken
//! is computed.

use rustc_hash::FxHashMap;

use crate::cut::cost;
use crate::graph::{Graph, Id, Op};

/// How much work a side is for a branch around it to pay.
const WORTH: f64 = 6.0;

/// What a function does to make some values, in order.
pub enum Step {
    Make(Id),
    Choose(Choice),
}

/// Choices on one condition, made together.
pub struct Choice {
    pub select: Id,
    pub muxes: Vec<Id>,
    /// What only they need where the condition holds, and where not.
    pub sides: [Vec<Step>; 2],
}

/// The steps that make `values`, given in order, of which those that
/// `is_read` holds for are read by others too.
pub fn steps(graph: &Graph, values: &[Id], is_read: impl Fn(Id) -> bool) -> Vec<Step> {
    let mut arms = Arms {
        graph,
        sides: vec![Side::default()],
        of: FxHashMap::default(),
    };
    // Where each value is needed: the innermost side that has all its uses.
    let mut home: FxHashMap<Id, Option<usize>> = values.iter().map(|&id| (id, None)).collect();
    for &id in values.iter().rev() {
        let here = home[&id].filter(|_| !is_read(id)).unwrap_or(0);
        home.insert(id, Some(here));
        arms.sides[here].work += cost(graph, id);
        let mut uses = Vec::new();
        match graph[id].op {
            Op::Mux {
                select,
                then,
                other,
            } => {
                let first = arms.sides.len();
                arms.of.insert(id, [first, first + 1]);
                let depth = arms.sides[here].depth + 1;
                arms.sides.extend([(); 2].map(|()| Side {
                    within: here,
                    depth,
                    ..Side::default()
                }));
                uses.extend([(select, here), (then, first), (other, first + 1)]);
            }
            ref op => op.operands(|of| uses.push((of, here))),
        }
        for (of, at) in uses {
            if let Some(home) = home.get_mut(&of) {
                *home = Some(home.map_or(at, |other| arms.shared(at, other)));
            }
        }
    }
    // Sides of little work are done with what is around them.
    for at in (1..arms.sides.len()).rev() {
        let Side { within, work, .. } = arms.sides[at];
        arms.sides[within].work += work;
    }
    for at in 1..arms.sides.len() {
        let Side { within, work, .. } = arms.sides[at];
        arms.sides[at].done_in = match work >= WORTH {
            true => at,
            false => arms.sides[within].done_in,
        };
    }
    for id in values {
        let home = home[id].expect("each has a side now");
        let home = arms.sides[home].done_in;
        arms.sides[home].holds.push(*id);
    }
    arms.steps(&arms.sides[0].holds)
}

/// One side of a choice, or, the first, what is on none.
#[derive(Default)]
struct Side {
    /// The one its choice is on.
    within: usize,
    depth: usize,
    /// That of its values, and of the sides within it.
    work: f64,
    /// Itself, or the one that its values are computed on.
    done_in: usize,
    holds: Vec<Id>,
}

struct Arms<'g> {
    graph: &'g Graph,
    sides: Vec<Side>,
    /// The two of each choice.
    of: FxHashMap<Id, [usize; 2]>,
}

impl Arms<'_> {
    /// The innermost side that both are on.
    fn shared(&self, mut a: usize, mut b: usize) -> usize {
        while a != b {
            match self.sides[a].depth >= self.sides[b].depth {
                true => a = self.sides[a].within,
                false => b = self.sides[b].within,
            }
        }
        a
    }

    /// The sides of a choice that are worth a branch.
    fn branches(&self, id: Id) -> impl Iterator<Item = usize> {
        let sides = self.of.get(&id).into_iter().flatten().copied();
        sides.filter(|&at| self.sides[at].done_in == at)
    }

    /// Calls `needs` with what has to be there before `id` is made, and some
    /// that is made with it.
    fn needs(&self, id: Id, needs: &mut impl FnMut(Id)) {
        self.graph[id].op.operands(&mut *needs);
        for side in self.branches(id) {
            for &id in &self.sides[side].holds {
                self.needs(id, needs);
            }
        }
    }

    /// The steps for the values of one side, or of the sides of some choices
    /// on one condition. Such choices wait for more like them until something
    /// needs one.
    fn steps(&self, values: &[Id]) -> Vec<Step> {
        let mut steps = Vec::new();
        let mut waiting: Vec<(Id, Vec<Id>)> = Vec::new();
        for &id in values {
            self.needs(id, &mut |of| {
                if let Some(at) = waiting.iter().position(|it| it.1.contains(&of)) {
                    steps.push(self.choose(waiting.remove(at)));
                }
            });
            match self.graph[id].op {
                Op::Mux { select, .. } if self.branches(id).next().is_some() => {
                    match waiting.iter_mut().find(|it| it.0 == select) {
                        Some(like) => like.1.push(id),
                        None => waiting.push((select, vec![id])),
                    }
                }
                _ => steps.push(Step::Make(id)),
            }
        }
        steps.extend(waiting.into_iter().map(|it| self.choose(it)));
        steps
    }

    fn choose(&self, (select, muxes): (Id, Vec<Id>)) -> Step {
        let sides = [0, 1].map(|side| {
            let holds = |id| {
                let at = self.of[id][side];
                match self.sides[at].done_in == at {
                    true => &self.sides[at].holds[..],
                    false => &[],
                }
            };
            self.steps(&muxes.iter().flat_map(holds).copied().collect::<Vec<_>>())
        });
        Step::Choose(Choice {
            select,
            muxes,
            sides,
        })
    }
}

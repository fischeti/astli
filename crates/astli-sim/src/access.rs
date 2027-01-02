//! What each function of a design reads and writes, found by writing it once
//! more for no machine at all.

use astli_ir::Binary;

use crate::code::{self, Target, Task};
use crate::plan::Plan;
use crate::wide::HELPERS;

/// The words a function may touch, from the start of the memory it is given:
/// of a value of more than one, or that is found by its address, the first.
#[derive(Debug, Default, Clone)]
pub struct Access {
    pub reads: Vec<i32>,
    pub writes: Vec<i32>,
    /// The words of flags that it sets some of.
    pub sets: Vec<i32>,
}

impl Access {
    /// Of each of `tasks`.
    pub fn all(plans: &[Plan], tasks: &[(&Plan, Task)]) -> Vec<Access> {
        // Those of a plan come one after another.
        let of = tasks
            .chunk_by(|a, b| std::ptr::eq(a.0, b.0))
            .flat_map(|tasks| {
                let plan = tasks[0].0;
                let mut places = plan.places();
                let flags = |from: i32, of: &Plan| (from, of.flags as i32, true);
                places.push(flags(0, plan));
                let children = plan.children.iter().zip(&plan.unit.children);
                places.extend(children.map(|(&at, &child)| flags(at / 8, &plans[child])));
                places.sort_unstable();
                let of = tasks
                    .iter()
                    .map(|(_, task)| Access::of(plan, task, &places));
                of.collect::<Vec<_>>()
            });
        of.collect()
    }

    fn of(plan: &Plan, task: &Task, places: &[(i32, i32, bool)]) -> Access {
        let mut writer = Writer {
            places,
            access: Access::default(),
            pointers: Vec::new(),
            cells: Vec::new(),
        };
        code::write(plan, task, &mut writer);
        let mut access = writer.access;
        for words in [&mut access.reads, &mut access.writes, &mut access.sets] {
            words.sort_unstable();
            words.dedup();
        }
        // To set one of them it reads the others.
        let Access {
            reads,
            writes,
            sets,
        } = &mut access;
        sets.retain(|it| writes.binary_search(it).is_err());
        reads.retain(|it| sets.binary_search(it).is_err());
        access
    }
}

#[derive(Clone, Copy)]
enum Word {
    Zero,
    Other,
    /// The address of one of some places.
    Address(usize),
}

struct Writer<'p> {
    /// Where each begins, how many words it has, and whether they are flags.
    places: &'p [(i32, i32, bool)],
    access: Access,
    pointers: Vec<Vec<i32>>,
    cells: Vec<Vec<i32>>,
}

impl Writer<'_> {
    /// The word that stands for the one at `at`, and whether it has flags.
    fn place(&self, at: i32) -> (i32, bool) {
        let next = self.places.partition_point(|it| it.0 <= at);
        let (start, words, is_flags) = self.places[next - 1];
        assert!(at < start + words, "a place that nothing has: {at}");
        (if is_flags { at } else { start }, is_flags)
    }

    fn all(&self, of: Option<Word>, at: i32) -> Vec<i32> {
        match of {
            None => vec![self.place(at / 8).0],
            Some(Word::Address(of)) => self.pointers[of].clone(),
            Some(_) => unreachable!("only an address is one"),
        }
    }

    fn pointer(&mut self, mut to: Vec<i32>) -> Word {
        if to.is_empty() {
            return Word::Other;
        }
        to.sort_unstable();
        to.dedup();
        self.pointers.push(to);
        Word::Address(self.pointers.len() - 1)
    }

    fn of(&self, word: Word) -> Vec<i32> {
        match word {
            Word::Address(of) => self.pointers[of].clone(),
            _ => Vec::new(),
        }
    }
}

impl Target for Writer<'_> {
    type Word = Word;
    type Cell = usize;

    fn word(&mut self, value: u64) -> Word {
        match value {
            0 => Word::Zero,
            _ => Word::Other,
        }
    }

    fn address(&mut self, at: i32) -> Word {
        let at = self.place(at / 8).0;
        self.pointer(vec![at])
    }

    fn load(&mut self, from: Option<Word>, at: i32) -> Word {
        let places = self.all(from, at);
        self.access.reads.extend(places);
        Word::Other
    }

    fn store(&mut self, to: Option<Word>, at: i32, value: Word) {
        let places = self.all(to, at);
        let is_set = to.is_none() && self.place(at / 8).1 && !matches!(value, Word::Zero);
        match is_set {
            true => self.access.sets.extend(places),
            false => self.access.writes.extend(places),
        }
    }

    fn op(&mut self, op: Binary, a: Word, b: Word) -> Word {
        match (op, a, b) {
            (Binary::Add, Word::Address(_), _) => a,
            _ => Word::Other,
        }
    }

    fn ones(&mut self, _: Word) -> Word {
        Word::Other
    }

    fn select(&mut self, _: Word, then: Word, other: Word) -> Word {
        let all = [self.of(then), self.of(other)].concat();
        self.pointer(all)
    }

    fn call(&mut self, name: &'static str, operands: &[Word]) -> Option<Word> {
        let &(.., gives) = HELPERS.iter().find(|it| it.0 == name).expect("a helper");
        for (place, &operand) in operands.iter().enumerate() {
            let of = self.of(operand);
            if place == 0 && (!gives || name == "update") {
                self.access.writes.extend(&of);
            }
            self.access.reads.extend(of);
        }
        gives.then_some(Word::Other)
    }

    fn begin_if(&mut self, _: Word) {}
    fn otherwise(&mut self) {}
    fn end_if(&mut self) {}

    fn cell(&mut self) -> usize {
        self.cells.push(Vec::new());
        self.cells.len() - 1
    }

    fn put(&mut self, cell: usize, value: Word) {
        let of = self.of(value);
        self.cells[cell].extend(of);
    }

    fn held(&mut self, cell: usize) -> Word {
        let of = self.cells[cell].clone();
        self.pointer(of)
    }
}

//! One run on several threads.
//!
//! What a cycle calls is the same as on one thread, and of two functions that
//! touch a word, one of which writes it, the one that runs first there always
//! does: so all compute the same, however many threads there are and whichever
//! runs what. [`Access`] has what each touches. Only flags are set in any
//! order, as it makes no difference, but by one thread at a time, which costs
//! less than an atomic operation for each.
//!
//! Which thread runs what is planned by how long each function took a moment
//! ago, and by how long it takes to get what another thread wrote, which is
//! longer than most functions run. A thread waits only for those it needs. A
//! few cycles are then run either way, and the faster is gone on with.

use std::cell::UnsafeCell;
use std::hint::spin_loop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;

use crate::access::Access;
use crate::machine::Call;

/// About how many microseconds pass until one thread sees what another did.
const PASS: f64 = 0.15;

/// And how long it takes to get a line of its cache.
const MOVE: f64 = 0.04;

/// How many words are in a line.
const LINE: u32 = 8;

/// How much of the time of one thread a plan has to take at most.
const PAYS: f64 = 0.85;

/// How many microseconds it takes to see that a function has nothing to do.
const IDLE: f64 = 0.002;

/// How long a thread that has nothing to do stays awake: to sleep and wake up
/// takes longer than a cycle does.
const AWAKE: Duration = Duration::from_micros(200);

/// How often a thread looks at what it waits for before it lets others run.
const LOOKS: u32 = 20_000;

/// What has to hold of the order that the calls of a cycle run in, and what
/// they have to do with one another.
#[derive(Default)]
struct Order {
    /// For each call the earlier ones that it has to run after.
    after: Vec<Vec<u32>>,
    /// For each the words that it sets flags of. Those of one word run in any
    /// order, but not at once.
    sets: Vec<Vec<u32>>,
    /// The lines of the cache that each uses, and whether it writes them.
    lines: Vec<Vec<(u32, bool)>>,
    /// How many words there are.
    words: usize,
    /// How many calls come before the clock rises, which all others wait for.
    early: usize,
}

impl Order {
    fn new(known: &Known) -> Order {
        /// What was done to a word since it was last written.
        #[derive(Default)]
        struct Word {
            written: Option<u32>,
            read: Vec<u32>,
            set: Vec<u32>,
        }
        let mut words: FxHashMap<u32, Word> = FxHashMap::default();
        let mut order = Order {
            early: known.programs[0].len(),
            ..Order::default()
        };
        for (me, call) in known.calls().enumerate() {
            let me = me as u32;
            let access = &known.access[call.task];
            let [reads, sets, writes] = [&access.reads, &access.sets, &access.writes]
                .map(|it| it.iter().map(|&at| (call.begin + at as usize) as u32));
            let (mut after, mut lines) = (Vec::new(), Vec::new());
            for at in reads {
                let word = words.entry(at).or_default();
                after.extend(word.written.iter().chain(&word.set));
                word.read.push(me);
                lines.push((at / LINE, false));
            }
            for at in sets.clone() {
                let word = words.entry(at).or_default();
                after.extend(word.written.iter().chain(&word.read));
                word.set.push(me);
                lines.push((at / LINE, true));
            }
            for at in writes {
                let word = words.entry(at).or_default();
                after.extend(word.written.iter().chain(&word.read).chain(&word.set));
                *word = Word {
                    written: Some(me),
                    ..Word::default()
                };
                lines.push((at / LINE, true));
            }
            after.retain(|&it| it != me);
            after.sort_unstable();
            after.dedup();
            // That it writes one comes first.
            lines.sort_unstable_by_key(|&(at, writes)| (at, !writes));
            lines.dedup_by_key(|it| it.0);
            order.after.push(after);
            order.sets.push(sets.collect());
            order.lines.push(lines);
        }
        order.words = words.keys().max().map_or(0, |&it| it as usize + 1);
        order
    }

    /// Lets `me` run after the one that was the last to set flags of each word
    /// that it does too, which `set` has.
    fn in_turn(&self, me: usize, set: &mut [Option<u32>], after: &mut [Vec<u32>]) {
        for &word in &self.sets[me] {
            after[me].extend(set[word as usize].replace(me as u32));
        }
    }
}

/// What each call took of a cycle on one thread.
struct Cost {
    /// In microseconds.
    takes: Vec<f64>,
    /// How often it did something.
    runs: Vec<f64>,
}

/// What a thread does, one after another.
#[derive(Debug, Clone, Copy)]
enum Item {
    Run(usize),
    /// Tells the others how far it is.
    Tell,
    /// Waits for a thread to have told that so often.
    Wait(usize, u64),
}

/// The calls of a program on several threads.
struct Split {
    threads: Vec<Vec<Item>>,
    /// How often each tells how far it is.
    told: Vec<u64>,
}

/// Which thread runs what.
struct Plan {
    /// That of each call.
    on: Vec<usize>,
    /// The calls, each after those that it has to run after.
    order: Vec<usize>,
    after: Vec<Vec<u32>>,
    /// How many microseconds a cycle is expected to take.
    takes: f64,
}

impl Plan {
    /// The fastest of some on so many threads. `owners` are the instances each
    /// call is in, the outermost first.
    fn best(order: &Order, cost: &Cost, owners: &[Vec<usize>], threads: usize) -> Plan {
        let alone: f64 = cost.takes.iter().sum();
        let mut within: FxHashMap<usize, f64> = FxHashMap::default();
        for (of, takes) in owners.iter().zip(&cost.takes) {
            for &it in of {
                *within.entry(it).or_default() += takes;
            }
        }
        let plans = [1.5, 1.0, 0.5, 0.25].map(|share| {
            let limit = alone / threads as f64 * share;
            // An instance stays on one thread, but what does too much.
            let groups: Vec<Option<usize>> = (owners.iter())
                .map(|of| of.iter().copied().find(|it| within[it] <= limit))
                .collect();
            Plan::new(order, cost, &groups, threads)
        });
        let best = plans.into_iter().min_by(|a, b| a.takes.total_cmp(&b.takes));
        best.expect("there are some")
    }

    /// The calls that the most others wait for first, each on the thread where
    /// it ends soonest, or that of its group.
    fn new(needs: &Order, cost: &Cost, groups: &[Option<usize>], threads: usize) -> Plan {
        let count = groups.len();
        let mut rest = vec![0.0_f64; count];
        for me in (0..count).rev() {
            rest[me] += cost.takes[me] + 1e-3;
            for &it in &needs.after[me] {
                // What comes before the clock rises does not wait for it.
                if (me < needs.early) == ((it as usize) < needs.early) {
                    rest[it as usize] = rest[it as usize].max(rest[me]);
                }
            }
        }
        let mut order: Vec<usize> = (0..count).collect();
        // What another waits for has more left, so it comes first.
        let key = |it: usize| {
            (
                it >= needs.early,
                std::cmp::Reverse((rest[it] * 1e6) as u64),
                it,
            )
        };
        order.sort_by_key(|&it| key(it));

        let homes = homes(groups, &cost.takes, threads);
        let mut held: FxHashMap<u32, u64> = FxHashMap::default();
        let mut plan = Plan {
            on: vec![0; count],
            order,
            after: Vec::new(),
            takes: 0.0,
        };
        // The second time each line is where the cycle before left it.
        for _ in 0..2 {
            plan.place(needs, cost, groups, &homes, threads, &mut held);
        }
        plan
    }

    /// Any order there is, on any threads, as `seed` chooses.
    fn shuffled(needs: &Order, mut seed: u64, threads: usize) -> Plan {
        let mut below = |most: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % most
        };
        let count = needs.after.len();
        let mut plan = Plan {
            on: (0..count).map(|_| below(threads)).collect(),
            order: Vec::with_capacity(count),
            after: needs.after.clone(),
            takes: 0.0,
        };
        let mut set = vec![None; needs.words];
        let mut is_done = vec![false; count];
        for part in [0..needs.early, needs.early..count] {
            let mut left: Vec<usize> = part.collect();
            while !left.is_empty() {
                let at = below(left.len());
                // The first of those left waits for none of them.
                let is_free = |me: usize| needs.after[me].iter().all(|&it| is_done[it as usize]);
                let me = left.remove(if is_free(left[at]) { at } else { 0 });
                needs.in_turn(me, &mut set, &mut plan.after);
                is_done[me] = true;
                plan.order.push(me);
            }
        }
        plan
    }

    /// Chooses the thread of each call. `held` are the threads whose cache has
    /// each line.
    fn place(
        &mut self,
        needs: &Order,
        cost: &Cost,
        groups: &[Option<usize>],
        homes: &FxHashMap<usize, usize>,
        threads: usize,
        held: &mut FxHashMap<u32, u64>,
    ) {
        self.after.clone_from(&needs.after);
        let mut free = vec![0.0_f64; threads];
        let mut ends = vec![0.0_f64; groups.len()];
        // Which call last set flags of each word.
        let mut set: Vec<Option<u32>> = vec![None; needs.words];
        for (nth, &me) in self.order.iter().enumerate() {
            if nth == needs.early {
                let all = free.iter().copied().fold(0.0, f64::max) + 2.0 * PASS;
                free.fill(all);
            }
            needs.in_turn(me, &mut set, &mut self.after);
            let place = |thread: usize| {
                let ready = self.after[me].iter().map(|&it| {
                    let passes = self.on[it as usize] != thread;
                    ends[it as usize] + if passes { PASS } else { 0.0 }
                });
                let begins = ready.fold(free[thread], f64::max);
                let moved = needs.lines[me].iter().filter(|(line, writes)| {
                    let held = held.get(line).copied().unwrap_or(0);
                    let mine = 1 << thread;
                    held != 0
                        && if *writes {
                            held != mine
                        } else {
                            held & mine == 0
                        }
                });
                let moved = moved.count() as f64 * MOVE * cost.runs[me];
                begins + cost.takes[me] + moved
            };
            let thread = groups[me].map(|it| homes[&it]).unwrap_or_else(|| {
                let soonest = (0..threads).min_by(|&a, &b| place(a).total_cmp(&place(b)));
                soonest.expect("there are threads")
            });
            let end = place(thread);
            (ends[me], free[thread], self.on[me]) = (end, end, thread);
            for &(line, writes) in &needs.lines[me] {
                let held = held.entry(line).or_default();
                *held = if writes { 0 } else { *held } | 1 << thread;
            }
        }
        self.takes = free.into_iter().fold(0.0, f64::max) + 2.0 * PASS;
    }

    /// What each thread does for either program.
    fn splits(&self, needs: &Order, threads: usize) -> [Split; 2] {
        let all = self.order.len();
        [(0, needs.early), (needs.early, all)].map(|(from, to)| self.split(from, to, threads))
    }

    /// And for the calls `from` on to `to`.
    fn split(&self, from: usize, to: usize, threads: usize) -> Split {
        let order = &self.order[from..to];
        let mut place = vec![0; self.on.len()];
        let mut counts = vec![0; threads];
        for &me in order {
            counts[self.on[me]] += 1;
            place[me] = counts[self.on[me]];
        }
        // The last call each waits for on each other thread, where it did not
        // wait for a later one before.
        let mut seen = vec![vec![0; threads]; threads];
        let mut waits: Vec<Vec<usize>> = vec![Vec::new(); self.on.len()];
        let mut is_told = vec![false; self.on.len()];
        for &me in order {
            let mut last: Vec<Option<usize>> = vec![None; threads];
            let all = self.after[me].iter().map(|&it| it as usize);
            for it in all.filter(|&it| place[it] > 0) {
                let last = &mut last[self.on[it]];
                if last.is_none_or(|last| place[last] < place[it]) {
                    *last = Some(it);
                }
            }
            let seen = &mut seen[self.on[me]];
            for (of, it) in last.into_iter().enumerate() {
                let Some(it) = it.filter(|&it| of != self.on[me] && place[it] > seen[of]) else {
                    continue;
                };
                seen[of] = place[it];
                waits[me].push(it);
                is_told[it] = true;
            }
        }
        let mut split = Split {
            threads: vec![Vec::new(); threads],
            told: vec![0; threads],
        };
        let mut nth = vec![0; self.on.len()];
        for &me in order {
            let items = &mut split.threads[self.on[me]];
            items.extend((waits[me].iter()).map(|&it| Item::Wait(self.on[it], nth[it])));
            items.push(Item::Run(me - from));
            if is_told[me] {
                items.push(Item::Tell);
                split.told[self.on[me]] += 1;
                nth[me] = split.told[self.on[me]];
            }
        }
        for (items, told) in split.threads.iter_mut().zip(&mut split.told) {
            items.push(Item::Tell);
            *told += 1;
        }
        split
    }
}

/// The thread of each group of calls, so that all have as much to do.
fn homes(groups: &[Option<usize>], takes: &[f64], threads: usize) -> FxHashMap<usize, usize> {
    let mut load: FxHashMap<usize, f64> = FxHashMap::default();
    for (group, takes) in groups.iter().zip(takes) {
        if let Some(group) = group {
            *load.entry(*group).or_default() += takes;
        }
    }
    let mut load: Vec<(usize, f64)> = load.into_iter().collect();
    load.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut given = vec![0.0; threads];
    let homes = load.into_iter().map(|(group, takes)| {
        let least = (0..threads).min_by(|&a, &b| f64::total_cmp(&given[a], &given[b]));
        let least = least.expect("there are threads");
        given[least] += takes;
        (group, least)
    });
    homes.collect()
}

/// On a line of the cache of its own, as others look at it all the time.
#[repr(align(128))]
#[derive(Default)]
struct Line<T>(T);

#[derive(Clone, Copy)]
struct Job {
    calls: *const [Call],
    split: *const Split,
    memory: *mut u64,
}

struct Shared {
    /// How many jobs there were, each of which all threads take part in.
    jobs: Line<AtomicU64>,
    job: UnsafeCell<Job>,
    /// How often each thread told that it is further, in all jobs.
    told: Vec<Line<AtomicU64>>,
    sleeps: Vec<Line<AtomicBool>>,
    ends: AtomicBool,
}

// SAFETY: a job is written only while every other thread waits for the next,
// and read only after `jobs` says there is one.
unsafe impl Sync for Shared {}
// SAFETY: as above; the pointers of a job are only used while it runs.
unsafe impl Send for Shared {}

/// Threads that wait for the next job.
struct Team {
    shared: Arc<Shared>,
    others: Vec<(Thread, Option<JoinHandle<()>>)>,
    before: Vec<u64>,
    jobs: u64,
}

impl Team {
    fn new(threads: usize) -> Team {
        let shared = Arc::new(Shared {
            jobs: Line::default(),
            job: UnsafeCell::new(Job {
                calls: &[],
                split: std::ptr::null(),
                memory: std::ptr::null_mut(),
            }),
            told: (0..threads).map(|_| Line::default()).collect(),
            sleeps: (0..threads).map(|_| Line::default()).collect(),
            ends: AtomicBool::new(false),
        });
        let others = (1..threads).map(|me| {
            let shared = shared.clone();
            let handle = thread::spawn(move || serve(&shared, me));
            (handle.thread().clone(), Some(handle))
        });
        Team {
            others: others.collect(),
            shared,
            before: vec![0; threads],
            jobs: 0,
        }
    }

    fn run(&mut self, calls: &[Call], split: &Split, memory: &mut [u64]) {
        let job = Job {
            calls,
            split,
            memory: memory.as_mut_ptr(),
        };
        // SAFETY: all others wait for the next job.
        unsafe { *self.shared.job.get() = job };
        self.jobs += 1;
        self.shared.jobs.0.store(self.jobs, Ordering::Release);
        fence(Ordering::SeqCst);
        for (other, sleeps) in self.others.iter().zip(&self.shared.sleeps[1..]) {
            if sleeps.0.load(Ordering::Relaxed) {
                other.0.unpark();
            }
        }
        // SAFETY: each thread runs its part of one plan, which the caller made
        // from these calls, and this waits for all of them.
        unsafe { take_part(&self.shared, job, 0, &mut self.before) };
        for of in 1..split.threads.len() {
            wait(&self.shared.told[of].0, self.before[of]);
        }
    }
}

impl Drop for Team {
    fn drop(&mut self) {
        self.shared.ends.store(true, Ordering::Relaxed);
        self.shared.jobs.0.store(self.jobs + 1, Ordering::SeqCst);
        for (thread, handle) in &mut self.others {
            thread.unpark();
            // It has no way to fail but that of the code, which ends the
            // process.
            let _ = handle.take().expect("it was not joined").join();
        }
    }
}

fn wait(told: &AtomicU64, until: u64) {
    let mut looks = 0;
    while told.load(Ordering::Acquire) < until {
        looks += 1;
        if looks < LOOKS {
            spin_loop();
        } else {
            // There may be fewer processors than threads.
            thread::yield_now();
        }
    }
}

fn serve(shared: &Shared, me: usize) {
    let mut before = vec![0; shared.told.len()];
    for next in 1.. {
        let jobs = &shared.jobs.0;
        let mut since: Option<Instant> = None;
        let mut looks = 0_u32;
        while jobs.load(Ordering::Acquire) < next {
            spin_loop();
            looks += 1;
            if looks.is_multiple_of(1024)
                && since.get_or_insert_with(Instant::now).elapsed() > AWAKE
            {
                let sleeps = &shared.sleeps[me].0;
                sleeps.store(true, Ordering::Relaxed);
                fence(Ordering::SeqCst);
                if jobs.load(Ordering::Acquire) < next {
                    thread::park();
                }
                sleeps.store(false, Ordering::Relaxed);
            }
        }
        if shared.ends.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: there is a job, and the next comes only once this thread
        // told that it is done.
        unsafe {
            let job = *shared.job.get();
            take_part(shared, job, me, &mut before);
        }
    }
}

/// Does what the thread `me` has to for a job. `before` is how often each told
/// that it is further before that job, and then before the next.
///
/// # Safety
///
/// The job is one that runs, and no other thread takes the part of `me`.
unsafe fn take_part(shared: &Shared, job: Job, me: usize, before: &mut [u64]) {
    // SAFETY: `Team::run` holds both until the job is done.
    let (calls, split) = unsafe { (&*job.calls, &*job.split) };
    let mut told = before[me];
    for item in &split.threads[me] {
        match *item {
            Item::Run(at) => {
                let call = calls[at];
                // SAFETY: as on one thread, and whatever another thread does
                // at the same time touches none of the words it writes.
                unsafe {
                    if *job.memory.add(call.flags) != 0 {
                        (call.function)(job.memory.add(call.begin));
                    }
                }
            }
            Item::Tell => {
                told += 1;
                shared.told[me].0.store(told, Ordering::Release);
            }
            Item::Wait(of, until) => wait(&shared.told[of].0, before[of] + until),
        }
    }
    for (before, told) in before.iter_mut().zip(&split.told) {
        *before += told;
    }
}

/// What a plan is made from.
pub struct Known {
    /// What makes the values, and what the registers load them by.
    pub programs: [Vec<Call>; 2],
    pub access: Vec<Access>,
    /// Where the memory of each instance begins and ends, one that is in
    /// another after it.
    pub instances: Vec<(usize, usize)>,
}

impl Known {
    /// Those of a cycle.
    fn calls(&self) -> impl Iterator<Item = &Call> {
        self.programs.iter().flatten()
    }

    /// How to run a cycle that took `cost` on one thread on at most so many, if
    /// that is faster.
    fn plan(&self, cost: &Cost, most: usize) -> Option<(usize, [Split; 2])> {
        let owners = self.calls().map(|call| {
            let of = self.instances.iter();
            let of = of.filter(|&&(begin, end)| (begin..end).contains(&call.begin));
            of.map(|it| it.0).collect()
        });
        let owners: Vec<Vec<usize>> = owners.collect();
        let order = Order::new(self);
        let alone: f64 = cost.takes.iter().sum();
        // A line is held by a set of 64 threads at most.
        let counts = std::iter::successors(Some(most.min(64)), |it| Some(it / 2));
        let plans = counts
            .take_while(|&it| it > 1)
            .map(|it| (it, Plan::best(&order, cost, &owners, it)));
        let best = plans.min_by(|a, b| a.1.takes.total_cmp(&b.1.takes));
        let (threads, best) = best.filter(|it| it.1.takes < alone * PAYS)?;
        Some((threads, best.splits(&order, threads)))
    }
}

/// What a crew does next, for so many more cycles.
enum Phase {
    /// Measures how long each call takes.
    Timing,
    /// Goes on until there is a plan.
    Planning(JoinHandle<Option<(usize, [Split; 2])>>),
    /// Measures how long a cycle takes on one thread and on several.
    Comparing,
    /// Goes on as is faster.
    Going,
}

struct Planned {
    team: Team,
    splits: [Split; 2],
}

/// Runs the programs of a machine, on several threads where that is faster.
pub struct Crew {
    most: usize,
    known: Arc<Known>,
    phase: Phase,
    /// How many cycles are left of it.
    left: u32,
    /// How often it goes on until the next plan, and how often it did.
    until: u32,
    went: u32,
    cost: Cost,
    /// How long each cycle took on one thread, and on several, without its later
    /// rounds and those.
    took: [Vec<[Duration; 2]>; 2],
    is_split: [bool; 2],
    /// Whether nothing was computed since registers loaded. What comes later in
    /// a cycle is often little.
    is_first: bool,
    /// How many more runs need no look at any of this, as one thread is faster.
    alone: u32,
    planned: Option<Planned>,
}

/// How many cycles are measured, and how many in a row on as many threads.
const MEASURED: u32 = 128;
const STRETCH: u32 = 16;

/// How many cycles pass until one thread and several are compared again: what
/// the design does may have changed, or what else runs on the machine.
const GOING: u32 = 8192;

impl Crew {
    pub fn new(known: Arc<Known>, most: usize) -> Crew {
        let none = vec![0.0; known.calls().count()];
        Crew {
            most,
            known,
            phase: Phase::Timing,
            left: MEASURED,
            until: 1,
            went: 0,
            cost: Cost {
                takes: none.clone(),
                runs: none,
            },
            took: Default::default(),
            is_split: [false; 2],
            is_first: true,
            alone: 0,
            planned: None,
        }
    }

    /// One that always runs on so many threads, in an order that `seed`
    /// chooses.
    pub fn shuffled(known: Arc<Known>, threads: usize, seed: u64) -> Crew {
        let order = Order::new(&known);
        let splits = Plan::shuffled(&order, seed, threads).splits(&order, threads);
        let team = Team::new(threads);
        Crew {
            phase: Phase::Going,
            left: u32::MAX,
            is_split: [true; 2],
            planned: Some(Planned { team, splits }),
            ..Crew::new(known, threads)
        }
    }

    /// Runs the first or the second program.
    pub fn run(&mut self, which: usize, memory: &mut [u64]) {
        if self.alone > 0 {
            self.alone -= 1;
            alone(&self.known.programs[which], memory);
            return;
        }
        let is_first = std::mem::replace(&mut self.is_first, which == 1);
        if which == 0 && is_first {
            self.adapt();
        }
        let calls = &self.known.programs[which];
        let is_later = usize::from(which == 0 && !is_first);
        let (is_measured, is_split) = match self.phase {
            // To look at the clock at each call makes them slower, so every
            // other cycle is measured as a whole.
            Phase::Timing if self.left.is_multiple_of(2) => {
                let from = which * self.known.programs[0].len();
                return timed(calls, memory, &mut self.cost, from);
            }
            Phase::Timing => (true, false),
            // In turn, as one stretch may have more to do than the next.
            Phase::Comparing => (true, self.left / STRETCH % 2 == 1),
            Phase::Planning(_) | Phase::Going => (false, self.is_split[is_later]),
        };
        let begun = is_measured.then(Instant::now);
        match &mut self.planned {
            Some(Planned { team, splits }) if is_split => {
                team.run(calls, &splits[which], memory);
            }
            _ => _ = alone(calls, memory),
        }
        if let Some(begun) = begun {
            let took = &mut self.took[usize::from(is_split)];
            if which == 0 && is_first {
                took.push([Duration::ZERO; 2]);
            }
            if let Some(cycle) = took.last_mut() {
                cycle[is_later] += begun.elapsed();
            }
        }
    }

    fn adapt(&mut self) {
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            return;
        }
        let compare = (Phase::Comparing, MEASURED);
        (self.phase, self.left) = match std::mem::replace(&mut self.phase, Phase::Going) {
            Phase::Timing => {
                let whole: f64 = [0, 1].map(|it| typical(&self.took[0], it)).iter().sum();
                self.took[0].clear();
                let all: f64 = self.cost.takes.iter().sum();
                let [takes, runs] = [
                    (&mut self.cost.takes, whole / all),
                    (&mut self.cost.runs, 2.0 / f64::from(MEASURED)),
                ]
                .map(|(all, by)| {
                    let each = all.iter().map(|it| it * by).collect();
                    all.fill(0.0);
                    each
                });
                let (known, most) = (self.known.clone(), self.most);
                let plan = thread::spawn(move || known.plan(&Cost { takes, runs }, most));
                (Phase::Planning(plan), 1)
            }
            Phase::Planning(it) if !it.is_finished() => (Phase::Planning(it), 16),
            Phase::Planning(it) => match it.join().expect("a plan") {
                Some((threads, splits)) => {
                    let team = self.planned.take().map(|it| it.team);
                    let team = team.filter(|it| it.others.len() + 1 == threads);
                    let team = team.unwrap_or_else(|| Team::new(threads));
                    self.planned = Some(Planned { team, splits });
                    compare
                }
                None => {
                    (self.planned, self.is_split) = (None, [false; 2]);
                    (Phase::Going, GOING)
                }
            },
            Phase::Comparing => {
                self.is_split = [0, 1].map(|which| {
                    let [alone, split] = self.took.each_ref().map(|it| typical(it, which));
                    split < alone
                });
                self.took = Default::default();
                (Phase::Going, GOING)
            }
            Phase::Going => {
                self.went += 1;
                if self.went >= self.until {
                    (self.went, self.until) = (0, self.until * 2);
                    (Phase::Timing, MEASURED)
                } else if self.planned.is_some() {
                    compare
                } else {
                    (Phase::Going, GOING)
                }
            }
        };
        if matches!(self.phase, Phase::Going) && self.is_split == [false; 2] {
            (self.alone, self.left) = (GOING, 1);
        }
    }
}

/// How many microseconds a cycle took, but for the longest, which another
/// program may have held up.
fn typical(cycles: &[[Duration; 2]], which: usize) -> f64 {
    let mut all: Vec<Duration> = cycles.iter().map(|it| it[which]).collect();
    all.sort_unstable();
    all.truncate(all.len() - all.len() / 8);
    let sum: Duration = all.iter().sum();
    sum.as_secs_f64() * 1e6 / all.len().max(1) as f64
}

/// Runs `calls` on this thread, and whether one of them says so.
pub fn alone(calls: &[Call], memory: &mut [u64]) -> bool {
    let mut any = 0;
    for call in calls {
        // Most of a large design has nothing to do in a cycle, and this is
        // sooner seen here than by a call of each function.
        if memory[call.flags] == 0 {
            continue;
        }
        // SAFETY: the code reads and writes the words that the plan of its
        // unit laid out, which are all in `memory` from there on.
        any |= unsafe { (call.function)(memory.as_mut_ptr().add(call.begin)) };
    }
    any != 0
}

/// As [`alone`], and adds what each call took to `cost` from `from` on.
fn timed(calls: &[Call], memory: &mut [u64], cost: &mut Cost, from: usize) {
    // To look at the clock takes some of it.
    let begun = Instant::now();
    let looks = begun.elapsed();
    for (at, call) in calls.iter().enumerate() {
        cost.takes[from + at] += IDLE;
        if memory[call.flags] != 0 {
            let begun = Instant::now();
            alone(std::slice::from_ref(call), memory);
            let took = begun.elapsed().saturating_sub(looks);
            cost.takes[from + at] += took.as_secs_f64() * 1e6;
            cost.runs[from + at] += 1.0;
        }
    }
}

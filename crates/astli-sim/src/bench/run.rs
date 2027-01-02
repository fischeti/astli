//! Runs the processes, and the hardware between them.
//!
//! A point in time goes as the standard has it. First each process runs that
//! can, until it waits again. Then the hardware computes what follows of what
//! they wrote, and those that either has woken run. If a clock of the hardware
//! has risen by then, they run before its registers load, so that they see what
//! these held until then, and what they write takes hold after that: for a
//! process that waits for an edge and then writes an input, the standard leaves
//! open which comes first. Once nothing is left to run, the values of `<=` are
//! written, and all of it begins anew.

use std::cell::Cell as Shared;
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::path::PathBuf;
use std::rc::Rc;

use astli_sema::{Bit, Bits, FileId, Ty, Value};
use astli_syntax::SyntaxKind::*;
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use super::code::*;
use super::eval::{At, Cx, Frame, convert, flat, same, shaped};
use super::objects::Objects;
use super::randomize::Extra;
use super::{End, Verdict};
use crate::Simulator;
use crate::graph::StateId;

/// How often the hardware and the processes may wake each other at one point in
/// time before they count as never settling.
const ROUNDS: usize = 100_000;

type ThreadId = u32;

/// A variable that is there from begin to end.
pub struct Cell {
    pub value: Value,
    /// Who waits for it to change.
    watchers: Vec<ThreadId>,
    /// Its place among [`World::links`], if the hardware has it too.
    link: Option<u32>,
    /// Whether the hardware has to be given it.
    queued: bool,
}

impl Cell {
    fn new(value: Value) -> Cell {
        Cell {
            value,
            watchers: Vec::new(),
            link: None,
            queued: false,
        }
    }
}

/// A variable that both the processes and the hardware have.
pub struct Link {
    pub cell: usize,
    pub ty: Ty,
    /// The port that says what the hardware makes of it, if it does.
    pub port: Option<usize>,
    /// What the hardware is given of it.
    pub given: Option<StateId>,
    /// The registers that hold bits of it, which a process may write too, with
    /// the first bit of each and how many it has.
    pub registers: Vec<(u64, StateId, u32)>,
    /// What the port gave last.
    pub words: Vec<u64>,
    /// Whether it gave anything yet.
    pub is_given: bool,
}

/// A port with a bit for each fault that is watched for in an instance.
pub struct Watch {
    pub port: usize,
    /// Those that were 1 so far.
    pub seen: Vec<u64>,
}

/// A piece of code as it runs.
#[derive(Clone)]
pub struct Activation {
    pub code: CodeId,
    pub pc: usize,
    pub frame: Rc<Frame>,
    /// The first of the variables of its instance.
    pub base: usize,
}

enum Wait {
    /// For nothing, or for the time.
    Nothing,
    Events(Rc<[Event]>, Vec<Value>, Vec<Vec<usize>>),
    Change(Vec<usize>),
    Join(Rc<Group>),
    /// For all it began.
    Children,
}

/// What one `fork` began.
struct Group {
    left: Shared<u32>,
    any: bool,
}

struct Thread {
    /// What it runs, a task after what calls it.
    calls: Vec<Activation>,
    wait: Wait,
    /// What began it, and as a part of what.
    parent: Option<(ThreadId, Rc<Group>)>,
    /// The one around it that is still there, which ends it with
    /// `disable fork`.
    under: Option<ThreadId>,
    children: u32,
}

/// How a piece of code stops.
pub enum Runs {
    Ended,
    Waits,
}

#[derive(Default)]
struct Moment {
    ready: Vec<ThreadId>,
    later: Vec<(At, Value)>,
}

/// How `%t` writes a time.
struct TimeFormat {
    unit: i32,
    digits: usize,
    suffix: String,
    width: usize,
}

/// How a message names a place.
type Named = Box<dyn Fn(FileId, Span) -> String>;

/// The variables, the processes and the time.
pub struct World {
    pub cells: Vec<Cell>,
    /// The first of the packages' variables.
    pub globals: usize,
    /// Where a signal is that an instance, by its first variable, names of one
    /// further down.
    pub far: FxHashMap<(usize, u32), usize>,
    pub links: Vec<Link>,
    pub watches: Vec<Watch>,
    pub objects: Objects,
    /// The links that the hardware has to be given.
    queued: Vec<u32>,
    /// The path of the instance that begins with each variable.
    pub paths: BTreeMap<usize, String>,
    threads: FxHashMap<ThreadId, Thread>,
    next: ThreadId,
    ready: VecDeque<ThreadId>,
    /// Those that wait for a delay of 0.
    idle: Vec<ThreadId>,
    /// What is written by `<=`.
    later: Vec<(At, Value)>,
    /// What `$strobe` writes at the end of the moment.
    strobes: Vec<(Activation, usize)>,
    moments: BTreeMap<u64, Moment>,
    /// In units of `finest`.
    now: u64,
    /// The finest precision, as a power of ten of a second.
    finest: i32,
    times: TimeFormat,
    pub random: u64,
    /// What the hardware sees of an `x` is drawn from it, or is 0.
    pub undefined: Option<u64>,
    pub depth: u32,
    /// What the `randomize` of an object that is called has to meet too.
    pub extra: Vec<Extra>,
    pub plusargs: Vec<String>,
    /// How many steps were run, and how many may be.
    pub steps: u64,
    pub most_steps: u64,
    pub is_over_at_error: bool,
    /// Where a file is whose name is no whole path, if not where astli runs.
    pub dir: PathBuf,
    pub is_asserted: bool,
    pub place: Option<Named>,
    out: Vec<u8>,
    at: (FileId, Span),
    failed: Option<(String, (FileId, Span))>,
    end: Option<End>,
    errors: usize,
}

impl World {
    pub fn new(
        values: Vec<Value>,
        globals: usize,
        links: Vec<Link>,
        codes: &[Code],
        seed: u64,
    ) -> World {
        let mut cells: Vec<Cell> = values.into_iter().map(Cell::new).collect();
        for (at, link) in links.iter().enumerate() {
            cells[link.cell].link = Some(at as u32);
        }
        let finest = codes.iter().map(|code| code.scale.precision).min();
        let finest = finest.unwrap_or(-9);
        World {
            cells,
            globals,
            queued: Vec::new(),
            far: FxHashMap::default(),
            links,
            watches: Vec::new(),
            objects: Objects::default(),
            paths: BTreeMap::new(),
            threads: FxHashMap::default(),
            next: 0,
            ready: VecDeque::new(),
            idle: Vec::new(),
            later: Vec::new(),
            strobes: Vec::new(),
            moments: BTreeMap::new(),
            now: 0,
            finest,
            times: TimeFormat {
                unit: finest,
                digits: 0,
                suffix: String::new(),
                width: 20,
            },
            random: seed,
            undefined: None,
            depth: 0,
            extra: Vec::new(),
            plusargs: Vec::new(),
            steps: 0,
            most_steps: u64::MAX,
            is_over_at_error: false,
            dir: PathBuf::new(),
            is_asserted: true,
            place: None,
            out: Vec::new(),
            at: codes[0].at[0],
            failed: None,
            end: None,
            errors: 0,
        }
    }

    /// Ends the run, as astli can't go on.
    pub fn fail(&mut self, why: String) {
        let at = self.at;
        self.failed.get_or_insert((why, at));
    }

    fn is_over(&self) -> bool {
        self.failed.is_some() || self.end.is_some()
    }

    pub fn draw(&mut self) -> u64 {
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mixed(self.random)
    }

    pub fn path(&self, cx: Cx) -> String {
        let (_, path) = (self.paths.range(..=cx.at.base).next_back()).expect("an instance");
        match &*cx.codes[cx.at.code].within {
            "" => path.clone(),
            within => format!("{path}.{within}"),
        }
    }

    // ---------------------------------------------------------------- time

    fn now_as(&self, unit: i32) -> f64 {
        scaled(self.now as f64, self.finest - unit)
    }

    /// The time in the unit of what asks.
    pub fn now_in(&self, cx: Cx) -> f64 {
        self.now_as(cx.codes[cx.at.code].scale.unit)
    }

    /// How long a delay by `value` is.
    fn ticks(&self, value: &Value, scale: Scale) -> u64 {
        let units = match value {
            Value::Bits(bits) if bits.has_unknown() => 0.0,
            // A negative one is taken as unsigned, and never ends.
            Value::Bits(bits) => bits.to_f64().max(0.0),
            Value::Real(real) => *real,
            _ => 0.0,
        };
        let steps = scaled(units, scale.unit - scale.precision).round();
        scaled(steps, scale.precision - self.finest) as u64
    }

    /// A time as `%t` writes it, counted in units of `unit`.
    pub fn time_text(&self, value: &Value, unit: i32, is_short: bool) -> String {
        let time = match value {
            Value::Real(real) => *real,
            Value::Bits(bits) if bits.has_unknown() => return "x".to_string(),
            Value::Bits(bits) => bits.to_f64(),
            _ => 0.0,
        };
        let format = &self.times;
        let time = scaled(time, unit - format.unit);
        let text = format!("{time:.*}{}", format.digits, format.suffix);
        match is_short {
            true => text,
            false => format!("{text:>0$}", format.width),
        }
    }

    // ------------------------------------------------------------- threads

    pub fn begin(&mut self, code: CodeId, codes: &[Code], base: usize) {
        let frame = Frame::new(codes[code].locals, None);
        let first = Activation {
            code,
            pc: 0,
            frame,
            base,
        };
        self.thread(first, None, None);
    }

    fn thread(
        &mut self,
        first: Activation,
        parent: Option<(ThreadId, Rc<Group>)>,
        under: Option<ThreadId>,
    ) {
        let id = self.next;
        self.next += 1;
        let thread = Thread {
            calls: vec![first],
            wait: Wait::Nothing,
            parent,
            under,
            children: 0,
        };
        self.threads.insert(id, thread);
        self.ready.push_back(id);
    }

    /// The thread no longer waits, and runs next.
    fn wake(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.get_mut(&id) {
            let wait = std::mem::replace(&mut thread.wait, Wait::Nothing);
            self.forget(id, &wait);
            self.ready.push_back(id);
        }
    }

    /// Nobody tells the thread of a change any more.
    fn forget(&mut self, id: ThreadId, wait: &Wait) {
        let mut forget = |cells: &[usize]| {
            for &cell in cells {
                self.cells[cell].watchers.retain(|&it| it != id);
            }
        };
        match wait {
            Wait::Events(_, _, of) => of.iter().for_each(|of| forget(of)),
            Wait::Change(of) => forget(of),
            _ => {}
        }
    }

    fn watch(&mut self, id: ThreadId, cells: &[usize]) {
        for &cell in cells {
            let watchers = &mut self.cells[cell].watchers;
            if !watchers.contains(&id) {
                watchers.push(id);
            }
        }
    }

    /// Tells who waits for it that a variable has changed.
    pub fn changed(&mut self, codes: &[Code], cell: usize) {
        if let Some(link) = self.cells[cell].link
            && !self.cells[cell].queued
        {
            self.cells[cell].queued = true;
            self.queued.push(link);
        }
        self.tell(codes, cell);
    }

    fn tell(&mut self, codes: &[Code], cell: usize) {
        if self.cells[cell].watchers.is_empty() {
            return;
        }
        for id in self.cells[cell].watchers.clone() {
            let Some(mut thread) = self.threads.remove(&id) else {
                continue;
            };
            let wakes = match &mut thread.wait {
                Wait::Change(_) => true,
                Wait::Events(events, before, of) => {
                    let at = thread.calls.last().expect("it runs something");
                    let cx = Cx { codes, at };
                    let mut wakes = false;
                    for (place, event) in events.iter().enumerate() {
                        if !of[place].contains(&cell) {
                            continue;
                        }
                        let happens = event.named || {
                            let value = self.eval(cx, &event.expr);
                            let before = std::mem::replace(&mut before[place], value.clone());
                            is_edge(event, &before, &value)
                        };
                        wakes |= happens
                            && (event.iff.as_ref())
                                .is_none_or(|iff| self.truth(cx, iff) == Bit::One);
                    }
                    wakes
                }
                _ => false,
            };
            self.threads.insert(id, thread);
            if wakes {
                self.wake(id);
            }
        }
    }

    /// The thread has come to its end.
    fn ended(&mut self, id: ThreadId, thread: &Thread) {
        if thread.children > 0 {
            for other in self.threads.values_mut() {
                if other.under == Some(id) {
                    other.under = thread.under;
                }
            }
        }
        if let Some((parent, group)) = &thread.parent {
            group.left.set(group.left.get() - 1);
            let Some(of) = self.threads.get_mut(parent) else {
                return;
            };
            of.children -= 1;
            let goes_on = match &of.wait {
                Wait::Join(waited) => {
                    Rc::ptr_eq(waited, group) && (group.any || group.left.get() == 0)
                }
                Wait::Children => of.children == 0,
                _ => false,
            };
            if goes_on {
                self.wake(*parent);
            }
        }
    }

    /// Ends all that the thread began, and what that did.
    fn disable_fork(&mut self, id: ThreadId) {
        let mut ends: FxHashSet<ThreadId> = FxHashSet::default();
        let mut last = vec![id];
        while let Some(of) = last.pop() {
            for (&other, thread) in &self.threads {
                if thread.under == Some(of) && ends.insert(other) {
                    last.push(other);
                }
            }
        }
        for id in &ends {
            let thread = self.threads.remove(id).expect("it was found");
            self.forget(*id, &thread.wait);
        }
    }

    /// Runs those that are ready, and if `also_woken` those that they wake.
    fn run_ready(&mut self, codes: &[Code], also_woken: bool) {
        let mut left = self.ready.len();
        while left > 0
            && let Some(id) = self.ready.pop_front()
        {
            left = if also_woken { usize::MAX } else { left - 1 };
            let Some(mut thread) = self.threads.remove(&id) else {
                continue;
            };
            match self.run(codes, id, &mut thread) {
                Runs::Ended => self.ended(id, &thread),
                Runs::Waits => {
                    self.threads.insert(id, thread);
                }
            }
            if self.is_over() {
                return;
            }
        }
    }

    /// Runs a function to its end.
    pub fn function(&mut self, codes: &[Code], called: Activation) -> Runs {
        let mut thread = Thread {
            calls: vec![called],
            wait: Wait::Nothing,
            parent: None,
            under: None,
            children: 0,
        };
        let at = self.at;
        let runs = self.run(codes, ThreadId::MAX, &mut thread);
        self.at = at;
        runs
    }

    /// The variables that are there from begin to end among `of`.
    fn cells_of(&mut self, cx: Cx, of: &[Place]) -> Vec<usize> {
        let mut cells = Vec::new();
        of.iter().for_each(|it| self.watched(cx, it, &mut cells));
        cells
    }

    /// Adds variables, and gives the place of the first.
    pub fn more(&mut self, values: Vec<Value>) -> usize {
        let first = self.cells.len();
        self.cells.extend(values.into_iter().map(Cell::new));
        first
    }

    /// Runs `thread` until it waits or ends.
    fn run(&mut self, codes: &[Code], id: ThreadId, thread: &mut Thread) -> Runs {
        loop {
            if self.is_over() {
                return Runs::Ended;
            }
            let Some(at) = thread.calls.last_mut() else {
                return Runs::Ended;
            };
            self.steps += 1;
            if self.steps > self.most_steps {
                self.end = Some(End::Late);
                return Runs::Ended;
            }
            let code = &codes[at.code];
            let step = &code.steps[at.pc];
            self.at = code.at[at.pc];
            at.pc += 1;
            let here = Cx { codes, at };
            match step {
                Step::Do(expr) => {
                    self.eval(here, expr);
                }
                Step::Later(target, value, delay) => {
                    let value = self.eval(here, value);
                    let ticks = delay.as_ref().map(|delay| {
                        let delay = self.eval(here, delay);
                        self.ticks(&delay, code.scale)
                    });
                    let mut writes = Vec::new();
                    self.places(here, target, value, &mut writes);
                    match ticks {
                        None => self.later.extend(writes),
                        Some(ticks) => {
                            let moment = self.moments.entry(self.now + ticks).or_default();
                            moment.later.extend(writes);
                        }
                    }
                }
                Step::Jump(to) => at.pc = *to,
                Step::Assert(to) => {
                    if !self.is_asserted {
                        at.pc = *to;
                    }
                }
                Step::Unless(condition, to) => {
                    if self.truth(here, condition) != Bit::One {
                        at.pc = *to;
                    }
                }
                Step::Enter(size) => at.frame = Frame::new(*size, Some(at.frame.clone())),
                Step::Leave(count) => {
                    for _ in 0..*count {
                        at.frame = at.frame.up.clone().expect("it was entered");
                    }
                }
                Step::Begin(place, value) => {
                    at.frame.values.borrow_mut()[*place as usize] = value.clone();
                }
                Step::Delay(delay) => {
                    let delay = self.eval(here, delay);
                    match self.ticks(&delay, code.scale) {
                        0 => self.idle.push(id),
                        ticks => {
                            let moment = self.moments.entry(self.now.saturating_add(ticks));
                            moment.or_default().ready.push(id);
                        }
                    }
                    return Runs::Waits;
                }
                Step::Wait(events) => {
                    let of: Vec<Vec<usize>> = (events.iter())
                        .map(|event| self.cells_of(here, &event.of))
                        .collect();
                    let before = (events.iter())
                        .map(|event| self.eval(here, &event.expr))
                        .collect();
                    of.iter().for_each(|of| self.watch(id, of));
                    thread.wait = Wait::Events(events.clone(), before, of);
                    return Runs::Waits;
                }
                Step::Changes(of) => {
                    let of = self.cells_of(here, of);
                    self.watch(id, &of);
                    thread.wait = Wait::Change(of);
                    return Runs::Waits;
                }
                Step::Until(condition, of) => {
                    if self.truth(here, condition) == Bit::One {
                        continue;
                    }
                    let of = self.cells_of(here, of);
                    // It is asked again then.
                    at.pc -= 1;
                    self.watch(id, &of);
                    thread.wait = Wait::Change(of);
                    return Runs::Waits;
                }
                Step::Trigger(event) => {
                    if let Some(cell) = self.cells_of(here, std::slice::from_ref(event)).pop() {
                        self.tell(codes, cell);
                    }
                }
                Step::Call(callee, given) => {
                    if let Some(called) = self.called(here, callee, given) {
                        thread.calls.push(called);
                    }
                }
                Step::Fail(why) => self.fail(why.to_string()),
                Step::Return => {
                    let done = thread.calls.pop().expect("it runs");
                    let Some(at) = thread.calls.last() else {
                        return Runs::Ended;
                    };
                    if let Step::Call(_, given) = &codes[at.code].steps[at.pc - 1] {
                        self.taken(Cx { codes, at }, &done.frame, given);
                    }
                }
                Step::Fork(begins, join, next) => {
                    let group = Rc::new(Group {
                        left: Shared::new(begins.len() as u32),
                        any: *join == Join::Any,
                    });
                    at.pc = *next;
                    for &pc in begins {
                        let first = Activation {
                            code: at.code,
                            pc,
                            frame: at.frame.clone(),
                            base: at.base,
                        };
                        self.thread(first, Some((id, group.clone())), Some(id));
                    }
                    thread.children += begins.len() as u32;
                    if *join != Join::None && !begins.is_empty() {
                        thread.wait = Wait::Join(group);
                        return Runs::Waits;
                    }
                }
                Step::End => return Runs::Ended,
                Step::WaitFork => {
                    if thread.children > 0 {
                        thread.wait = Wait::Children;
                        return Runs::Waits;
                    }
                }
                Step::DisableFork => {
                    self.disable_fork(id);
                    thread.children = 0;
                }
                Step::Task(Task::Strobe(_), _) => {
                    self.strobes.push((at.clone(), at.pc - 1));
                }
                Step::Task(task, args) => self.task(here, *task, args),
            }
        }
    }

    /// Where `target` is, and what of `value` goes there.
    fn places(&mut self, cx: Cx, target: &Target, value: Value, all: &mut Vec<(At, Value)>) {
        match target {
            Target::Place(place) => all.push((self.place(cx, place), value)),
            Target::Concat(parts) => {
                let Value::Bits(bits) = value else {
                    return self.fail("a value that is no bits".to_string());
                };
                let mut low = 0;
                for (part, width) in parts.iter().rev() {
                    let value = Value::Bits(bits.slice(low, *width));
                    low += i64::from(*width);
                    let value = match part {
                        Target::Place(place) => convert(value, &place.ty),
                        Target::Concat(_) => value,
                    };
                    self.places(cx, part, value, all);
                }
            }
        }
    }

    fn task(&mut self, cx: Cx, task: Task, args: &[Argument]) {
        match task {
            Task::Strobe(_) => unreachable!("it is run at the end of the moment"),
            Task::Display(ends, radix) => {
                let text = self.text(cx, args, radix);
                if self.failed.is_some() {
                    return;
                }
                self.out.extend_from_slice(&text);
                if ends {
                    self.out.push(b'\n');
                }
            }
            Task::Report(severity) => {
                let text = self.text(cx, args, 10);
                if self.failed.is_some() {
                    return;
                }
                let text = String::from_utf8_lossy(&text).into_owned();
                let name = match severity {
                    Severity::Info => "info",
                    Severity::Warning => "warning",
                    Severity::Error => "error",
                    Severity::Fatal => "fatal",
                };
                let time = self.time_text(&Value::Real(self.now as f64), self.finest, true);
                let (file, span) = self.at;
                let path = match &self.place {
                    Some(place) => format!("{}: {}", place(file, span), self.path(cx)),
                    None => self.path(cx),
                };
                let line = match &*text {
                    "" => format!("[{time}] {name}: {path}\n"),
                    text => format!("[{time}] {name}: {path}: {text}\n"),
                };
                self.out.extend_from_slice(line.as_bytes());
                let is_error = matches!(severity, Severity::Error | Severity::Fatal);
                self.errors += usize::from(is_error);
                if severity == Severity::Fatal || is_error && self.is_over_at_error {
                    self.end = Some(End::Fatal);
                }
            }
            Task::Finish => self.end = Some(End::Finished),
            Task::Stop => self.end = Some(End::Stopped),
            Task::TimeFormat => {
                let values: Vec<Value> = args.iter().map(|it| self.eval(cx, &it.value)).collect();
                let number = |at: usize| values.get(at).and_then(super::translate::whole);
                let format = &mut self.times;
                if let Some(unit) = number(0) {
                    format.unit = unit as i32;
                }
                if let Some(digits) = number(1) {
                    format.digits = digits.clamp(0, 30) as usize;
                }
                if let Some(Value::String(suffix)) =
                    (values.get(2)).map(|it| convert(it.clone(), &Ty::String))
                {
                    format.suffix = String::from_utf8_lossy(&suffix).into_owned();
                }
                if let Some(width) = number(3) {
                    format.width = width.clamp(0, 1000) as usize;
                }
            }
        }
    }

    // ------------------------------------------------------------ hardware

    /// Gives the hardware what has been written.
    fn push(&mut self, simulator: &mut Simulator) {
        for link in std::mem::take(&mut self.queued) {
            let link = &mut self.links[link as usize];
            let cell = &mut self.cells[link.cell];
            cell.queued = false;
            if link.given.is_none() && link.registers.is_empty() {
                continue;
            }
            let Some(bits) = flat(&cell.value) else {
                continue;
            };
            let words = self::words(&bits, self.undefined.map(|it| it ^ link.cell as u64));
            if let Some(given) = link.given {
                simulator.change(given, &words);
            }
            for &(low, register, width) in &link.registers {
                // Only what differs from what the register gave was written, and
                // all of it at first.
                let at = |low: u64| (low as usize / 64, low as u32 % 64);
                let mut held = simulator.held(register).to_vec();
                let mut is_new = false;
                for bit in 0..u64::from(width) {
                    let (word, place) = at(low + bit);
                    let new = words[word] >> place & 1;
                    if !link.is_given || link.words[word] >> place & 1 != new {
                        let (word, place) = at(bit);
                        held[word] = held[word] & !(1 << place) | new << place;
                        is_new = true;
                    }
                }
                if is_new {
                    simulator.change(register, &held);
                }
            }
            link.words.copy_from_slice(&words);
        }
    }

    /// Takes what the hardware has made of its variables.
    fn refresh(&mut self, codes: &[Code], simulator: &Simulator) {
        if let Some(what) = simulator.unsettled {
            return self.fail(format!("the {what} of the design does not settle"));
        }
        for watch in &mut self.watches {
            for (seen, now) in watch.seen.iter_mut().zip(simulator.computed(watch.port)) {
                *seen |= now;
            }
        }
        for at in 0..self.links.len() {
            let link = &mut self.links[at];
            let Some(port) = link.port else { continue };
            let words = simulator.computed(port);
            if std::mem::replace(&mut link.is_given, true) && link.words == words {
                continue;
            }
            link.words.copy_from_slice(words);
            let width = link.ty.bits().expect("it has a size") as u32;
            let value = shaped(&Bits::from_words(width, words), &link.ty);
            let cell = link.cell;
            if !same(&self.cells[cell].value, &value) {
                self.cells[cell].value = value;
                self.tell(codes, cell);
            }
        }
    }

    /// Writes what was held back.
    fn write_later(&mut self, codes: &[Code]) {
        for (at, value) in std::mem::take(&mut self.later) {
            self.set(codes, &at, value);
        }
    }

    /// All that happens at one point in time.
    fn moment(&mut self, codes: &[Code], simulator: &mut Simulator) {
        for _ in 0..ROUNDS {
            self.run_ready(codes, false);
            if self.is_over() {
                return;
            }
            self.push(simulator);
            let rises = simulator.edges();
            self.refresh(codes, simulator);
            if rises {
                self.run_ready(codes, true);
                if self.is_over() {
                    return;
                }
                simulator.load();
                self.write_later(codes);
            } else if !self.ready.is_empty() {
            } else if !self.idle.is_empty() {
                self.ready.extend(self.idle.drain(..));
            } else if !self.later.is_empty() {
                self.write_later(codes);
            } else {
                for (of, step) in std::mem::take(&mut self.strobes) {
                    if let Step::Task(Task::Strobe(radix), args) = &codes[of.code].steps[step] {
                        let cx = Cx { codes, at: &of };
                        self.task(cx, Task::Display(true, *radix), args);
                    }
                }
                return;
            }
        }
        let time = self.time_text(&Value::Real(self.now as f64), self.finest, true);
        self.fail(format!("nothing settles at {time}"));
    }

    fn flush(&mut self, out: &mut dyn Write) -> io::Result<()> {
        if !self.out.is_empty() {
            out.write_all(&self.out)?;
            self.out.clear();
        }
        Ok(())
    }

    /// Runs the `first` processes, then the others, and goes from moment to
    /// moment until one ends the run, nothing is left to happen or the time
    /// `until`, in seconds, has come.
    pub fn go(
        &mut self,
        codes: &[Code],
        simulator: &mut Simulator,
        [first, start, end]: [&[(CodeId, usize)]; 3],
        until: Option<f64>,
        out: &mut dyn Write,
    ) -> io::Result<Verdict> {
        let until = until.map(|until| (until * 10f64.powi(-self.finest)) as u64);
        for &(code, base) in first {
            self.begin(code, codes, base);
        }
        self.run_ready(codes, true);
        // All that the hardware is given is new.
        for (at, link) in self.links.iter().enumerate() {
            if !std::mem::replace(&mut self.cells[link.cell].queued, true) {
                self.queued.push(at as u32);
            }
        }
        self.push(simulator);
        simulator.edges();
        self.refresh(codes, simulator);
        for &(code, base) in start {
            self.begin(code, codes, base);
        }
        loop {
            self.moment(codes, simulator);
            simulator.adapt();
            self.flush(out)?;
            if self.is_over() {
                break;
            }
            let Some((time, moment)) = self.moments.pop_first() else {
                self.end = Some(End::Idle);
                break;
            };
            if until.is_some_and(|until| time > until) {
                self.end = Some(End::Late);
                break;
            }
            self.now = time;
            self.ready.extend(moment.ready);
            self.later.extend(moment.later);
        }
        let ended = self.end.take();
        if self.failed.is_none() {
            self.threads.clear();
            self.ready.clear();
            for &(code, base) in end {
                self.begin(code, codes, base);
            }
            self.run_ready(codes, true);
        }
        self.flush(out)?;
        Ok(Verdict {
            end: match self.failed.take() {
                Some((why, (file, span))) => End::Failed { why, file, span },
                None => ended.expect("it has ended"),
            },
            errors: self.errors,
            time: scaled(self.now as f64, self.finest),
            steps: self.steps,
            met: Vec::new(),
        })
    }
}

fn scaled(value: f64, by: i32) -> f64 {
    // A power of ten below one is inexact, so it divides.
    match by {
        0.. => value * 10f64.powi(by),
        _ => value / 10f64.powi(-by),
    }
}

pub fn mixed(value: u64) -> u64 {
    let mixed = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// The words of `bits`, an `x` or a `z` always the same one for a seed.
fn words(bits: &Bits, seed: Option<u64>) -> Vec<u64> {
    if let Some(words) = bits.words() {
        return words.to_vec();
    }
    let mut words: Vec<u64> = (0..u64::from(bits.width().div_ceil(64)))
        .map(|at| seed.map_or(0, |seed| mixed(seed.wrapping_add((at + 1) << 32))))
        .collect();
    for at in 0..bits.width() {
        let word = &mut words[at as usize / 64];
        match bits.bit(at) {
            Bit::Zero => *word &= !(1 << (at % 64)),
            Bit::One => *word |= 1 << (at % 64),
            _ => {}
        }
    }
    let over = bits.width() % 64;
    if over > 0 {
        *words.last_mut().expect("it has a bit") &= (1 << over) - 1;
    }
    words
}

/// Whether the change of `event` from one value to the other is what it waits
/// for.
fn is_edge(event: &Event, before: &Value, after: &Value) -> bool {
    let low = |value: &Value| match value {
        Value::Bits(bits) => bits.bit(0),
        _ => Bit::X,
    };
    let (from, to) = (low(before), low(after));
    let rises = from != to && (from == Bit::Zero || to == Bit::One);
    let falls = from != to && (from == Bit::One || to == Bit::Zero);
    match event.edge {
        Some(POSEDGE_KW) => rises,
        Some(NEGEDGE_KW) => falls,
        Some(_) => rises || falls,
        None => !same(before, after),
    }
}

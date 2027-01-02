//! Turns the processes that the word IR has no hardware for into code.

mod classes;
mod exprs;
mod randomize;

use std::collections::BTreeSet;
use std::rc::Rc;

use astli_ir::{Module, ModuleId, Modules, Names, NodeKind, Of, SignalId, Source, What};
use astli_sema::ops;
use astli_sema::typed::{self, ExprId, ExprKind, StmtId, StmtKind, Timing, TypedBody};
use astli_sema::{
    self as sema, BodyId, Design, Driver, Elaboration, FileId, Hir, Packed, ScopeId, SymbolId,
    SymbolKind, SymbolRef, Ty, TypeKind, Value, Walked, compound,
};
use astli_syntax::SyntaxKind::{self, *};
use astli_text::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use super::code::*;
use super::eval::{convert, initial};
use crate::Refused;
use crate::flat::{Tap, below, is_left_out};
use classes::Classes;

/// All that is run beside the hardware.
#[derive(Debug, Default)]
pub struct Program {
    pub codes: Vec<Code>,
    /// By the places of the modules.
    pub modules: Vec<Running>,
    /// The packages' variables as they start.
    pub globals: Vec<Value>,
    pub far: Vec<Far>,
    pub classes: Vec<Class>,
    /// The interfaces that handles are given.
    pub views: Vec<Viewed>,
    pub left_out: LeftOut,
}

/// A signal that is read or written by its name from a module above its own.
#[derive(Debug, PartialEq, Eq)]
pub struct Far {
    pub from: ModuleId,
    /// The path to the instance from there.
    pub path: Box<str>,
    pub module: ModuleId,
    pub signal: SignalId,
}

/// What is written but not run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Assertions of more than one point in time.
    pub assertions: usize,
    /// Instances that a `bind` adds to look at a module, as checkers are.
    pub bound: usize,
}

/// What is run of each instance of a module.
#[derive(Debug, Default)]
pub struct Running {
    pub tap: Tap,
    /// What its signals, and then its other variables, start as: none if
    /// nothing is run.
    pub cells: Vec<Value>,
    pub processes: Vec<(CodeId, When)>,
}

/// When a process is begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Before all others, which an initial value is given.
    First,
    Start,
    End,
}

/// What can't be run, and where that is written.
struct Stop {
    why: String,
    at: (FileId, Span),
}

type Made<T> = Result<T, Stop>;

pub fn translate(
    elaboration: &Elaboration,
    modules: &Modules,
    lowered: &[Module],
    top: ModuleId,
) -> Result<Program, Vec<Refused>> {
    let mut all = All {
        elaboration,
        codes: Vec::new(),
        globals: Vec::new(),
        of_global: FxHashMap::default(),
        lowered,
        far: Vec::new(),
        writes_far: FxHashSet::default(),
        left_out: LeftOut::default(),
        refused: Vec::new(),
        tasks: FxHashSet::default(),
        classes: Classes::default(),
    };
    let mut is_reached = vec![false; lowered.len()];
    let mut reached = vec![top];
    while let Some(id) = reached.pop() {
        if !std::mem::replace(&mut is_reached[id.index()], true) {
            let instances = lowered[id.index()].instances.iter();
            all.left_out.bound += instances.filter(|it| is_left_out(it)).count();
            reached.extend(below(&lowered[id.index()]).map(|(of, _)| of));
        }
    }
    let mut modules: Vec<Running> = (lowered.iter())
        .map(|module| match is_reached[module.id.index()] {
            true => running(&mut all, modules, module),
            false => Running::default(),
        })
        .collect();
    if !all.refused.is_empty() {
        return Err(all.refused);
    }
    for (at, far) in all.far.iter().enumerate() {
        let module = &lowered[far.module.index()];
        let running = &mut modules[far.module.index()];
        if running.cells.is_empty() {
            running.cells = started(module);
        }
        let Tap { reads, writes, .. } = &mut running.tap;
        let is_written = all.writes_far.contains(&(at as u32));
        for (signals, is_any) in [(reads, true), (writes, is_written)] {
            if is_any && !signals.contains(&far.signal) {
                signals.push(far.signal);
            }
        }
    }
    for &(definition, field, is_written) in &all.classes.used {
        for view in &all.classes.views {
            let signal = view.signals.get(field as usize).copied().flatten();
            let Some(signal) = signal.filter(|_| view.definition == definition) else {
                continue;
            };
            let signal = SignalId::new(signal as usize);
            if (lowered[view.module.index()])[signal].width().is_none() {
                continue;
            }
            let Tap { reads, writes, .. } = &mut modules[view.module.index()].tap;
            for (signals, is_any) in [(reads, true), (writes, is_written)] {
                if is_any && !signals.contains(&signal) {
                    signals.push(signal);
                }
            }
        }
    }
    Ok(Program {
        codes: (all.codes.into_iter())
            .map(|code| code.expect("all is translated"))
            .collect(),
        modules,
        globals: all.globals,
        classes: all.classes.made,
        views: all.classes.views,
        far: all.far,
        left_out: all.left_out,
    })
}

struct All<'a> {
    elaboration: &'a Elaboration,
    codes: Vec<Option<Code>>,
    globals: Vec<Value>,
    of_global: FxHashMap<SymbolRef, u32>,
    lowered: &'a [Module],
    far: Vec<Far>,
    /// Those of `far` that are written.
    writes_far: FxHashSet<u32>,
    left_out: LeftOut,
    refused: Vec<Refused>,
    /// What may wait.
    tasks: FxHashSet<CodeId>,
    classes: Classes<'a>,
}

/// Whether the word IR has no hardware for a node, or not for all of it.
fn is_run(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Opaque(_) | NodeKind::Simulation)
}

/// What the signals of `module` start as.
fn started(module: &Module) -> Vec<Value> {
    (module.signals.iter())
        .map(|signal| initial(&signal.ty))
        .collect()
}

fn running<'a>(all: &mut All<'a>, modules: &'a Modules<'a>, module: &Module) -> Running {
    let nodes = || module.nodes.iter().enumerate();
    // By where it is written, which the instances of an interface share.
    let run: FxHashSet<(usize, Driver)> = nodes()
        .filter(|(_, node)| match node.what {
            What::Process(_) | What::Initial => is_run(node.kind),
            What::Assign => matches!(node.kind, NodeKind::Opaque(_)),
            _ => false,
        })
        .map(|(_, node)| (node.source.frame, node.driver))
        .collect();
    // The hardware gives a variable that nothing writes its initial value.
    let given: FxHashSet<(usize, Driver)> = nodes()
        .filter(|(_, node)| node.what == What::Initial && !is_run(node.kind))
        .map(|(_, node)| (node.source.frame, node.driver))
        .collect();
    if run.is_empty() || module.prototype {
        return Running::default();
    }
    let names = modules.names(module.id);
    let mut home = Home {
        all,
        module,
        names: &names,
        cells: started(module),
        statics: FxHashMap::default(),
        starts: Vec::new(),
        called: FxHashMap::default(),
        shared: FxHashMap::default(),
        reads: BTreeSet::new(),
        writes: BTreeSet::new(),
        processes: Vec::new(),
    };
    for scope in names.scopes() {
        home.scope(scope, &run, &given);
    }
    let Home {
        cells,
        reads,
        writes,
        processes,
        ..
    } = home;
    let of_bits = |&signal: &u32| module.signals[signal as usize].width().is_some();
    let signals = |of: BTreeSet<u32>| -> Vec<SignalId> {
        (of.into_iter().filter(of_bits))
            .map(|it| SignalId::new(it as usize))
            .collect()
    };
    Running {
        tap: Tap {
            nodes: nodes()
                .filter(|(_, node)| run.contains(&(node.source.frame, node.driver)))
                .map(|(place, _)| place)
                .collect(),
            reads: signals(reads),
            writes: signals(writes),
        },
        cells,
        processes,
    }
}

/// A module as its processes are translated.
struct Home<'h, 'a> {
    all: &'h mut All<'a>,
    module: &'h Module,
    names: &'h Names<'a>,
    cells: Vec<Value>,
    statics: FxHashMap<(usize, SymbolRef), Var>,
    /// What gives the variables that are there once their first value.
    starts: Vec<(Expr, (FileId, Span))>,
    called: FxHashMap<(usize, SymbolRef), CodeId>,
    /// The `static` properties of its classes.
    shared: FxHashMap<(BodyId, SymbolId), Var>,
    reads: BTreeSet<u32>,
    writes: BTreeSet<u32>,
    processes: Vec<(CodeId, When)>,
}

impl<'a> Home<'_, 'a> {
    fn scope(
        &mut self,
        scope: usize,
        run: &FxHashSet<(usize, Driver)>,
        given: &FxHashSet<(usize, Driver)>,
    ) {
        let names = self.names;
        let (walked, typed) = names.typed(scope);
        let frame = names.frame(scope);
        let hir = &self.all.elaboration.design()[typed.file()];
        for member in typed.members() {
            match member {
                typed::Member::Data(data) => {
                    let Some(init) = data.init else { continue };
                    let driver = (frame, Driver::Init(data.symbol));
                    let is_run = run.contains(&driver);
                    if !is_run && !given.contains(&driver) {
                        continue;
                    }
                    // There before anything runs, as others may start as it.
                    let symbol = SymbolRef {
                        file: typed.file(),
                        symbol: data.symbol,
                    };
                    if !matches!(hir[data.symbol].kind, SymbolKind::Net(_))
                        && let Some(value) = constant(walked, typed, init)
                        && let Some(signal) = names.declared(scope, symbol)
                    {
                        let ty = &self.module[signal].ty;
                        self.cells[signal.index()] = convert(value, ty);
                    }
                    if !is_run {
                        continue;
                    }
                    let span = hir[data.symbol].name.span;
                    let mut writer = Writer::new(self, scope, walked, typed, span);
                    if matches!(hir[data.symbol].kind, SymbolKind::Net(_)) {
                        let made = writer.net(data.symbol, init);
                        self.begin(made, frame, When::Start);
                        continue;
                    }
                    let made = writer.start(data.symbol, init);
                    self.refuse(made, frame);
                }
                typed::Member::Assign(assigns) => {
                    for &assign in assigns {
                        let written = typed[assign].hir;
                        if run.contains(&(frame, Driver::Assign(written))) {
                            let span = hir[written].span;
                            let writer = Writer::new(self, scope, walked, typed, span);
                            let made = writer.assigned(assign);
                            self.begin(made, frame, When::Start);
                        }
                    }
                }
                typed::Member::Process(process) => {
                    let driver = Driver::Process(typed[process.body].hir);
                    if !run.contains(&(frame, driver)) {
                        continue;
                    }
                    if let StmtKind::ConcurrentAssertion { .. } = typed[process.body].kind {
                        self.all.left_out.assertions += 1;
                        continue;
                    }
                    let writer = Writer::new(self, scope, walked, typed, process.span);
                    let made = writer.process(process.kind, process.body);
                    let when = match process.kind {
                        FINAL_KW => When::End,
                        _ => When::Start,
                    };
                    self.begin(made, frame, when);
                }
                _ => {}
            }
        }
        let starts = std::mem::take(&mut self.starts);
        if !starts.is_empty() {
            let mut writer = Writer::new(self, scope, walked, typed, starts[0].1.1);
            for (start, at) in starts {
                writer.steps.push(Step::Do(start));
                writer.at.push(at);
            }
            writer.push(Step::End);
            let code = writer.finish(None);
            self.processes.push((code, When::First));
        }
    }

    fn begin(&mut self, made: Made<CodeId>, frame: usize, when: When) {
        if let Some(code) = self.refuse(made, frame) {
            self.processes.push((code, when));
        }
    }

    fn refuse<T>(&mut self, made: Made<T>, frame: usize) -> Option<T> {
        let Stop { why, at } = match made {
            Ok(made) => return Some(made),
            Err(stop) => stop,
        };
        let design = self.all.elaboration.design();
        let module = &design.symbol(self.module.definition).name.text;
        self.all.refused.push(Refused {
            path: String::new(),
            why: format!("the testbench can't be run: {why}, in `{module}`"),
            source: Some(Source {
                frame,
                file: at.0,
                span: at.1,
            }),
        });
        None
    }
}

/// The variables of one frame as it runs.
#[derive(Default)]
struct Frame {
    locals: FxHashMap<SymbolRef, (u32, bool)>,
    size: u32,
}

/// What a `break`, a `continue` or a `disable` leaves, and the jumps that wait
/// to be told where that ends.
struct Leaves {
    block: Option<SymbolId>,
    is_loop: bool,
    frames: usize,
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

/// Writes one piece of code.
struct Writer<'w, 'h, 'a> {
    home: &'w mut Home<'h, 'a>,
    scope: usize,
    walked: &'w Walked<'a>,
    typed: &'w TypedBody,
    hir: &'a Hir,
    span: Span,
    steps: Vec<Step>,
    at: Vec<(FileId, Span)>,
    frames: Vec<Frame>,
    leaves: Vec<Leaves>,
    /// What has been read since someone began to ask.
    touched: Vec<Place>,
    /// Whether that is not all, as a method reads its object.
    reads_objects: bool,
    function: Option<SymbolId>,
    /// Of a method, the local variable that `this` is.
    this: Option<u32>,
    /// The queues whose index is written, the innermost last, if they are
    /// variables.
    queues: Vec<Option<Place>>,
    /// In the constraints of a `randomize`, the object that it is called on and
    /// its class.
    randomized: Option<(Place, BodyId)>,
}

impl<'w, 'h, 'a> Writer<'w, 'h, 'a>
where
    'h: 'w,
{
    fn new(
        home: &'w mut Home<'h, 'a>,
        scope: usize,
        walked: &'w Walked<'a>,
        typed: &'w TypedBody,
        span: Span,
    ) -> Writer<'w, 'h, 'a> {
        let design = home.all.elaboration.design();
        let frame = &design[typed.file()];
        Writer {
            home,
            scope,
            walked,
            typed,
            hir: frame,
            span,
            steps: Vec::new(),
            at: Vec::new(),
            frames: vec![Frame::default()],
            leaves: Vec::new(),
            touched: Vec::new(),
            reads_objects: false,
            function: None,
            this: None,
            queues: Vec::new(),
            randomized: None,
        }
    }

    fn design(&self) -> &'a Design {
        self.home.all.elaboration.design()
    }

    fn stop<T>(&self, why: impl Into<String>) -> Made<T> {
        Err(Stop {
            why: why.into(),
            at: (self.typed.file(), self.span),
        })
    }

    fn push(&mut self, step: Step) -> usize {
        self.steps.push(step);
        self.at.push((self.typed.file(), self.span));
        self.steps.len() - 1
    }

    /// The module's scope, or the package's.
    fn own_scope(&self) -> ScopeId {
        self.home.all.elaboration.scope(self.typed.body()).1
    }

    /// Adds the code, at the place `id` if that was kept for it.
    fn finish(mut self, id: Option<CodeId>) -> CodeId {
        let scale = self.hir[self.own_scope()].timescale;
        let prefix = self.home.names.prefix(self.scope);
        let code = Code {
            steps: std::mem::take(&mut self.steps),
            at: std::mem::take(&mut self.at),
            within: prefix.trim_end_matches('.').into(),
            scale: Scale {
                unit: scale.unit,
                precision: scale.precision,
            },
            locals: self.frames[0].size,
            reads: watched(&self.touched).iter().map(|it| it.var).collect(),
            reads_objects: self.reads_objects,
        };
        let codes = &mut self.home.all.codes;
        let id = id.unwrap_or_else(|| {
            codes.push(None);
            codes.len() - 1
        });
        codes[id] = Some(code);
        id
    }

    fn process(mut self, kind: SyntaxKind, body: StmtId) -> Made<CodeId> {
        let span = self.span;
        self.stmt(body)?;
        self.span = span;
        let waits = self.steps.iter().any(|step| {
            matches!(
                step,
                Step::Delay(_)
                    | Step::Wait(_)
                    | Step::Changes(_)
                    | Step::Until(..)
                    | Step::Call(..)
            )
        });
        match kind {
            ALWAYS_KW | ALWAYS_FF_KW if !waits => {
                return self.stop("an `always` that never waits");
            }
            ALWAYS_KW | ALWAYS_FF_KW => {
                self.push(Step::Jump(0));
            }
            ALWAYS_COMB_KW | ALWAYS_LATCH_KW | ASSERT_KW | ASSUME_KW | COVER_KW => {
                self.always()?;
            }
            _ => {
                self.push(Step::End);
            }
        }
        Ok(self.finish(None))
    }

    /// Goes on from the beginning whenever what has been read changes.
    fn always(&mut self) -> Made<()> {
        let of = self.all_of(&self.touched)?;
        self.push(Step::Changes(of));
        self.push(Step::Jump(0));
        Ok(())
    }

    /// What of `touched` is waited for.
    fn all_of(&self, touched: &[Place]) -> Made<Rc<[Place]>> {
        match self.reads_objects {
            true => self.stop("a wait for what a method reads of an object"),
            false => Ok(watched(touched)),
        }
    }

    /// A continuous assignment.
    fn assigned(mut self, assign: ExprId) -> Made<CodeId> {
        let ExprKind::Assign { timing: None, .. } = self.typed[assign].kind else {
            return self.stop("a continuous assignment with a delay");
        };
        self.effect(assign)?;
        self.always()?;
        Ok(self.finish(None))
    }

    /// The net `symbol`, whose declaration says what drives it.
    fn net(mut self, symbol: SymbolId, init: ExprId) -> Made<CodeId> {
        let (var, ty) = self.declared(symbol)?;
        let init = self.expr(init)?;
        self.push(Step::Do(assign(var, ty, init)));
        self.always()?;
        Ok(self.finish(None))
    }

    /// The variable `symbol` of the scope is given `init` before all else.
    fn start(&mut self, symbol: SymbolId, init: ExprId) -> Made<()> {
        let (var, ty) = self.declared(symbol)?;
        let init = self.expr(init)?;
        self.set_first(var, ty, init);
        Ok(())
    }

    /// The net or variable that the scope declares as `symbol`, to write it.
    fn declared(&mut self, symbol: SymbolId) -> Made<(Var, Ty)> {
        let file = self.typed.file();
        let symbol = SymbolRef { file, symbol };
        let Some(signal) = self.home.names.declared(self.scope, symbol) else {
            return self.stop("this initial value");
        };
        self.home.reads.insert(signal.index() as u32);
        self.home.writes.insert(signal.index() as u32);
        let ty = self.home.module[signal].ty.clone();
        Ok((Var::Module(signal.index() as u32), ty))
    }

    fn set_first(&mut self, var: Var, ty: Ty, init: Expr) {
        let at = (self.typed.file(), self.span);
        self.home.starts.push((assign(var, ty, init), at));
    }

    // ----------------------------------------------------------- variables

    /// A variable of the code itself, which is none of the source's.
    fn hidden(&mut self) -> (usize, u32) {
        let depth = self.frames.len() - 1;
        let frame = &mut self.frames[depth];
        frame.size += 1;
        (depth, frame.size - 1)
    }

    fn local(&self, (depth, at): (usize, u32)) -> Var {
        let up = (self.frames.len() - 1 - depth) as u32;
        Var::Local { up, at }
    }

    /// Declares the variables of a block or a loop, those of a loop's header
    /// `in_loop`.
    fn locals(&mut self, locals: &[typed::Data], in_loop: bool) -> Made<()> {
        let file = self.typed.file();
        for data in locals {
            let declared = &self.hir[data.symbol];
            self.span = declared.name.span;
            let lifetime = match &declared.kind {
                SymbolKind::Variable(data) => data.lifetime,
                _ => None,
            };
            let automatic = match lifetime {
                Some(lifetime) => lifetime == AUTOMATIC_KW,
                None => in_loop || self.hir[declared.scope].automatic,
            };
            let symbol = SymbolRef {
                file,
                symbol: data.symbol,
            };
            self.usable(&data.ty)?;
            if !automatic {
                let var = self.once(symbol, &data.ty);
                if let Some(init) = data.init {
                    let init = self.expr(init)?;
                    self.set_first(var, data.ty.clone(), init);
                }
                continue;
            }
            let init = data.init.map(|init| self.expr(init)).transpose()?;
            let at = self.hidden();
            let frame = self.frames.last_mut().expect("there is one");
            frame.locals.insert(symbol, (at.1, false));
            self.push(Step::Begin(at.1, initial(&data.ty)));
            if let Some(init) = init {
                let var = self.local(at);
                self.push(Step::Do(assign(var, data.ty.clone(), init)));
            }
        }
        Ok(())
    }

    fn usable(&self, ty: &Ty) -> Made<()> {
        match ty {
            Ty::Class(class) if class.body.is_none() => {
                self.stop("a class whose parameters have no value")
            }
            _ => Ok(()),
        }
    }

    /// A variable of a process or a function that is there once.
    fn once(&mut self, symbol: SymbolRef, ty: &Ty) -> Var {
        if self.in_package(symbol) {
            return self.global(symbol, ty);
        }
        let home = &mut *self.home;
        *(home.statics.entry((self.scope, symbol))).or_insert_with(|| {
            home.cells.push(initial(ty));
            Var::Module(home.cells.len() as u32 - 1)
        })
    }

    fn global(&mut self, symbol: SymbolRef, ty: &Ty) -> Var {
        let all = &mut *self.home.all;
        let at = *all.of_global.entry(symbol).or_insert_with(|| {
            all.globals.push(initial(ty));
            all.globals.len() as u32 - 1
        });
        Var::Global(at)
    }

    /// Whether `symbol` is declared in a package, or outside everything.
    fn in_package(&self, symbol: SymbolRef) -> bool {
        let hir = &self.design()[symbol.file];
        let mut scope = Some(hir[symbol.symbol].scope);
        while let Some(at) = scope {
            if hir[at].kind == sema::ScopeKind::Definition {
                let owner = hir[at].owner.map(|owner| &hir[owner].kind);
                return matches!(
                    owner,
                    Some(SymbolKind::Definition {
                        keyword: PACKAGE_KW,
                        ..
                    })
                );
            }
            scope = hir[at].parent;
        }
        true
    }

    /// The variable that the name `expr` resolves to.
    fn variable(&mut self, symbol: SymbolRef, expr: ExprId, writes: bool) -> Made<Var> {
        let depth = self.frames.len() - 1;
        let found = (self.frames.iter().enumerate().rev())
            .find_map(|(at, frame)| Some((at, *frame.locals.get(&symbol)?)));
        if let Some((at, (place, is_ref))) = found {
            let up = (depth - at) as u32;
            let var = match is_ref {
                true => Var::Ref { up, at: place },
                false => Var::Local { up, at: place },
            };
            if !writes {
                self.touched.push(whole_of(var));
            }
            return Ok(var);
        }
        let written = self.typed[expr].hir;
        let signal = (self.home.names).signal(self.scope, self.typed.file(), written);
        let var = if let Some(signal) = signal {
            let at = signal.index() as u32;
            // What the hardware drives of it is as good as read.
            self.home.reads.insert(at);
            if writes {
                self.home.writes.insert(at);
            }
            let ty = &self.home.module[signal].ty;
            self.usable(ty)?;
            Var::Module(at)
        } else if let Some(&var) = self.home.statics.get(&(self.scope, symbol)) {
            var
        } else if self.in_package(symbol) {
            self.package_variable(symbol)?
        } else if let Some(var) = self.far(written, writes) {
            var
        } else {
            let name = &self.design().symbol(symbol).name.text;
            return self.stop(format!("`{name}`, which is of another module"));
        };
        if !writes {
            self.touched.push(whole_of(var));
        }
        Ok(var)
    }

    /// The signal of an instance below that `expr` names.
    fn far(&mut self, expr: sema::ExprId, writes: bool) -> Option<Var> {
        let path = (self.home.names).below(self.scope, self.typed.file(), expr)?;
        let all = &mut *self.home.all;
        let (mut module, mut rest) = (self.home.module, &path[..]);
        while let Some((of, after)) = (module.instances.iter()).find_map(|it| {
            let after = rest.strip_prefix(&*it.name)?;
            // Of an array it is one.
            let after = match after.strip_prefix('[') {
                Some(after) => after.split_once(']')?.1,
                None => after,
            };
            let Of::Module(of) = it.of else { return None };
            (!is_left_out(it)).then_some((of, after.strip_prefix('.')?))
        }) {
            (module, rest) = (&all.lowered[of.index()], after);
        }
        let signal = module.signals.iter().position(|it| &*it.name == rest)?;
        module.signals[signal].width()?;
        let far = Far {
            from: self.home.module.id,
            path: path.strip_suffix(rest)?.strip_suffix('.')?.into(),
            module: module.id,
            signal: SignalId::new(signal),
        };
        let at = all.far.iter().position(|it| *it == far).unwrap_or_else(|| {
            all.far.push(far);
            all.far.len() - 1
        }) as u32;
        if writes {
            all.writes_far.insert(at);
        }
        Some(Var::Far(at))
    }

    fn package_variable(&mut self, symbol: SymbolRef) -> Made<Var> {
        if let Some(&at) = self.home.all.of_global.get(&symbol) {
            return Ok(Var::Global(at));
        }
        let elaboration = self.home.all.elaboration;
        let declared = self.design().symbol(symbol);
        let SymbolKind::Variable(data) = &declared.kind else {
            return self.stop(format!("`{}`, which is no variable", declared.name.text));
        };
        let body = elaboration.body_at(symbol.file, declared.scope);
        let ty = elaboration.type_of(body, symbol.symbol);
        self.usable(&ty)?;
        let var = self.global(symbol, &ty);
        if let (Some(init), Var::Global(at)) = (data.init, var) {
            let value = ops::convert(elaboration.eval(body, init), &ty);
            if value.reason().is_some() {
                let name = &declared.name.text;
                return self.stop(format!("the initial value of `{name}`, no constant"));
            }
            self.home.all.globals[at as usize] = value;
        }
        Ok(var)
    }

    // ---------------------------------------------------------- statements

    fn maybe(&mut self, stmt: Option<StmtId>) -> Made<()> {
        stmt.map_or(Ok(()), |stmt| self.stmt(stmt))
    }

    /// Whether `stmt` holds a `fork`, whose processes may outlive a round of a
    /// loop, and with that its variables.
    fn forks(&self, stmt: StmtId) -> bool {
        let mut found = false;
        let mut look = |it: StmtId| found |= self.forks(it);
        match &self.typed[stmt].kind {
            StmtKind::Block { join, stmts, .. } => {
                if join.is_some() {
                    return true;
                }
                stmts.iter().copied().for_each(look);
            }
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => then_branch
                .iter()
                .chain(else_branch)
                .copied()
                .for_each(look),
            StmtKind::Case { items, .. } => {
                items.iter().filter_map(|it| it.body).for_each(look);
            }
            StmtKind::For { body, .. }
            | StmtKind::Foreach { body, .. }
            | StmtKind::Loop { body, .. }
            | StmtKind::Timed { body, .. }
            | StmtKind::Wait { body, .. } => body.iter().copied().for_each(look),
            StmtKind::Assertion { pass, fail, .. } => {
                pass.iter().chain(fail).copied().for_each(&mut look);
            }
            _ => {}
        }
        found
    }

    /// What `write` writes, in a frame of its own if `own` is set.
    fn framed(&mut self, own: bool, write: impl FnOnce(&mut Self) -> Made<()>) -> Made<()> {
        if !own {
            return write(self);
        }
        let begins = self.push(Step::Enter(0));
        self.frames.push(Frame::default());
        write(self)?;
        let frame = self.frames.pop().expect("it was pushed");
        self.steps[begins] = Step::Enter(frame.size);
        self.push(Step::Leave(1));
        Ok(())
    }

    /// Writes what may be left before its end, `write` giving where a
    /// `continue` goes.
    fn left(
        &mut self,
        block: Option<SymbolId>,
        is_loop: bool,
        write: impl FnOnce(&mut Self) -> Made<()>,
    ) -> Made<()> {
        self.leaves.push(Leaves {
            block,
            is_loop,
            frames: self.frames.len(),
            breaks: Vec::new(),
            continues: Vec::new(),
        });
        write(self)?;
        let leaves = self.leaves.pop().expect("it was pushed");
        let end = self.steps.len();
        for jump in leaves.breaks {
            self.steps[jump] = Step::Jump(end);
        }
        Ok(())
    }

    /// Where a `continue` of the loop goes: here.
    fn goes_on(&mut self) {
        let here = self.steps.len();
        let leaves = self.leaves.last_mut().expect("in a loop");
        for jump in std::mem::take(&mut leaves.continues) {
            self.steps[jump] = Step::Jump(here);
        }
    }

    fn leave(&mut self, place: usize, is_break: bool) {
        let over = self.frames.len() - self.leaves[place].frames;
        if over > 0 {
            self.push(Step::Leave(over as u32));
        }
        let jump = self.push(Step::Jump(0));
        let leaves = &mut self.leaves[place];
        match is_break {
            true => leaves.breaks.push(jump),
            false => leaves.continues.push(jump),
        }
    }

    /// Runs `body` for as long as `condition` holds.
    fn repeated(
        &mut self,
        condition: Option<Expr>,
        step: impl FnOnce(&mut Self) -> Made<()>,
        body: impl FnOnce(&mut Self) -> Made<()>,
    ) -> Made<()> {
        self.left(None, true, |it| {
            let begins = it.steps.len();
            let ends = condition.map(|condition| it.push(Step::Unless(condition, 0)));
            body(it)?;
            it.goes_on();
            step(it)?;
            it.push(Step::Jump(begins));
            let end = it.steps.len();
            if let Some(at) = ends
                && let Step::Unless(_, to) = &mut it.steps[at]
            {
                *to = end;
            }
            Ok(())
        })
    }

    fn unless(&mut self, condition: Expr) -> usize {
        self.push(Step::Unless(condition, 0))
    }

    /// Has the jump at `at` go here.
    fn here(&mut self, at: usize) {
        let here = self.steps.len();
        match &mut self.steps[at] {
            Step::Unless(_, to) | Step::Jump(to) | Step::Assert(to) => *to = here,
            _ => unreachable!("it is a jump"),
        }
    }

    fn stmt(&mut self, id: StmtId) -> Made<()> {
        let typed = self.typed;
        let stmt = &typed[id];
        let written = &self.hir[stmt.hir];
        let span = written.span;
        self.span = span;
        match &stmt.kind {
            StmtKind::Empty => {}
            StmtKind::Expr(expr) => self.effect(*expr)?,
            StmtKind::Block {
                join,
                locals,
                stmts,
            } => {
                let block = match &written.kind {
                    sema::StmtKind::Block { scope, .. } => self.hir[*scope].owner,
                    _ => None,
                };
                let own = !locals.is_empty() && self.forks(id);
                self.left(block, false, |it| {
                    it.framed(own, |it| {
                        it.locals(locals, false)?;
                        match join {
                            Some(join) => it.fork(*join, stmts),
                            None => stmts.iter().try_for_each(|&stmt| it.stmt(stmt)),
                        }
                    })
                })?;
            }
            StmtKind::If {
                locals,
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                if !locals.is_empty() {
                    return self.stop("a condition with a pattern");
                }
                let condition = self.expr(*condition)?;
                let other = self.unless(condition);
                self.maybe(*then_branch)?;
                if else_branch.is_some() {
                    let end = self.push(Step::Jump(0));
                    self.here(other);
                    self.maybe(*else_branch)?;
                    self.here(end);
                } else {
                    self.here(other);
                }
            }
            StmtKind::Case {
                keyword,
                inside,
                matches,
                selector,
                items,
                ..
            } => {
                let Some(selector) = selector.filter(|_| !matches) else {
                    return self.stop("this kind of `case`");
                };
                self.case(*keyword, *inside, selector, items)?;
            }
            StmtKind::For {
                locals,
                init,
                condition,
                step,
                body,
            } => {
                let own = !locals.is_empty() && body.is_some_and(|body| self.forks(body));
                self.framed(own, |it| {
                    it.locals(locals, true)?;
                    init.iter().try_for_each(|&init| it.effect(init))?;
                    it.span = span;
                    let condition = condition.map(|it_| it.expr(it_)).transpose()?;
                    it.repeated(
                        condition,
                        |it| step.iter().try_for_each(|&step| it.effect(step)),
                        |it| it.maybe(*body),
                    )
                })?;
            }
            StmtKind::Foreach {
                array,
                locals,
                body,
            } => {
                let own = body.is_some_and(|body| self.forks(body));
                self.framed(own, |it| {
                    it.locals(locals, true)?;
                    it.left(None, true, |it| it.foreach(*array, locals, *body))
                })?;
            }
            StmtKind::Loop {
                keyword,
                condition,
                body,
            } => self.looped(*keyword, *condition, *body)?,
            StmtKind::Timed { timing, body } => self.timed(timing, *body)?,
            StmtKind::Wait { condition, body } => {
                match condition {
                    Some(condition) => {
                        let (condition, of) = self.watching(*condition)?;
                        self.push(Step::Until(condition, of));
                    }
                    None => {
                        self.push(Step::WaitFork);
                    }
                }
                self.maybe(*body)?;
            }
            StmtKind::Disable(None) => {
                self.push(Step::DisableFork);
            }
            StmtKind::Disable(Some(of)) => {
                let ExprKind::Name(Some(named)) = typed[*of].kind else {
                    return self.stop("this `disable`");
                };
                if Some(named.symbol) == self.function {
                    self.push(Step::Return);
                    return Ok(());
                }
                let around = (self.leaves.iter()).rposition(|it| it.block == Some(named.symbol));
                match around {
                    Some(around) => self.leave(around, true),
                    None => return self.stop("a `disable` of a block it is not in"),
                }
            }
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    let ty = typed[*value].ty.clone();
                    let value = self.expr(*value)?;
                    let var = self.local((0, 0));
                    self.push(Step::Do(assign(var, ty, value)));
                }
                self.push(Step::Return);
            }
            StmtKind::Break | StmtKind::Continue => {
                let Some(around) = self.leaves.iter().rposition(|it| it.is_loop) else {
                    return self.stop("a `break` outside a loop");
                };
                self.leave(around, matches!(stmt.kind, StmtKind::Break));
            }
            StmtKind::Trigger(event) => {
                match self.place(*event, true)? {
                    Some(place) => self.push(Step::Trigger(place)),
                    None => return self.stop("this event"),
                };
            }
            StmtKind::Constraint { .. } => return self.stop("a constraint here"),
            StmtKind::ProceduralAssign { .. } => {
                return self.stop("a `force`, a `release` or an `assign` in a process");
            }
            StmtKind::Assertion {
                keyword,
                condition,
                pass,
                fail,
            } => {
                let off = self.push(Step::Assert(0));
                let condition = self.expr(*condition)?;
                let failed = self.unless(condition);
                self.maybe(*pass)?;
                let end = self.push(Step::Jump(0));
                self.here(failed);
                match fail {
                    Some(fail) => self.stmt(*fail)?,
                    None if *keyword != COVER_KW => {
                        self.span = span;
                        let text = Value::String((*b"Assertion failed").into());
                        let text = Argument {
                            value: Expr::Const(text),
                            is_text: true,
                        };
                        let report = Task::Report(Severity::Error);
                        self.push(Step::Task(report, vec![text]));
                    }
                    None => {}
                }
                self.here(end);
                self.here(off);
            }
            StmtKind::ConcurrentAssertion { .. } => self.home.all.left_out.assertions += 1,
            StmtKind::Opaque(_) => return self.stop("a statement astli does not read"),
        }
        Ok(())
    }

    fn fork(&mut self, join: SyntaxKind, stmts: &[StmtId]) -> Made<()> {
        let fork = self.push(Step::End);
        let mut begins = Vec::new();
        let around = std::mem::take(&mut self.leaves);
        for &stmt in stmts {
            begins.push(self.steps.len());
            let enters = self.push(Step::Enter(0));
            self.frames.push(Frame::default());
            self.stmt(stmt)?;
            let frame = self.frames.pop().expect("it was pushed");
            self.steps[enters] = Step::Enter(frame.size);
            self.push(Step::End);
        }
        self.leaves = around;
        let join = match join {
            JOIN_KW => Join::All,
            JOIN_ANY_KW => Join::Any,
            _ => Join::None,
        };
        self.steps[fork] = Step::Fork(begins, join, self.steps.len());
        Ok(())
    }

    fn case(
        &mut self,
        keyword: SyntaxKind,
        inside: bool,
        selector: ExprId,
        items: &[typed::CaseItem],
    ) -> Made<()> {
        let ty = self.typed[selector].ty.clone();
        let value = self.expr(selector)?;
        let held = self.hidden();
        let var = self.local(held);
        self.push(Step::Begin(held.1, initial(&ty)));
        self.push(Step::Do(assign(var, ty.clone(), value)));
        let held = Expr::Read(Box::new(Place {
            var,
            walk: Vec::new(),
            ty: ty.clone(),
        }));
        let mut ends = Vec::new();
        let mut other = None;
        for item in items {
            if item.labels.is_empty() {
                other = Some(item.body);
                continue;
            }
            let mut any: Option<Expr> = None;
            for &label in &item.labels {
                let matches = match inside {
                    true => {
                        let among = vec![self.among(label)?];
                        Expr::Inside(Box::new(held.clone()), among, ty.clone())
                    }
                    false => Expr::Matches(keyword, Box::new([held.clone(), self.expr(label)?])),
                };
                any = Some(match any {
                    Some(any) => Expr::Logical(PIPE_PIPE, Box::new([any, matches])),
                    None => matches,
                });
            }
            let next = self.unless(any.expect("it has a label"));
            self.maybe(item.body)?;
            ends.push(self.push(Step::Jump(0)));
            self.here(next);
        }
        if let Some(other) = other {
            self.maybe(other)?;
        }
        ends.into_iter().for_each(|end| self.here(end));
        Ok(())
    }

    /// The loops over the dimensions of `array` that `locals` walk.
    fn foreach(&mut self, array: ExprId, locals: &[typed::Data], body: Option<StmtId>) -> Made<()> {
        let Some((data, rest)) = locals.split_first() else {
            return self.maybe(body);
        };
        let symbol = SymbolRef {
            file: self.typed.file(),
            symbol: data.symbol,
        };
        let SymbolKind::Variable(written) = &self.hir[data.symbol].kind else {
            return self.stop("this `foreach`");
        };
        let TypeKind::Index { dim, .. } = written.ty.kind else {
            return self.stop("this `foreach`");
        };
        let var = {
            let (at, (place, _)) = (self.frames.iter().enumerate().rev())
                .find_map(|(at, frame)| Some((at, *frame.locals.get(&symbol)?)))
                .expect("it is declared");
            self.local((at, place))
        };
        let ty = self.typed[array].ty.clone();
        if let Ty::Associative(_) = ty {
            if dim > 0 || !rest.is_empty() {
                return self.stop("a `foreach` over an associative array of arrays");
            }
            let of = self.expr(array)?;
            let key = Place {
                ty: data.ty.clone(),
                ..whole_of(var)
            };
            let goes =
                |to: &str| Expr::Goes(to.into(), Box::new(of.clone()), Box::new(key.clone()));
            let none = self.unless(goes("first"));
            let begins = self.steps.len();
            self.maybe(body)?;
            self.goes_on();
            let ends = self.unless(goes("next"));
            self.push(Step::Jump(begins));
            self.here(ends);
            self.here(none);
            return Ok(());
        }
        let (left, right) = match &ty {
            Ty::Dynamic(_) if dim == 0 => {
                let Some(place) = self.place(array, false)? else {
                    return self.stop("this `foreach`");
                };
                (Expr::Const(number(0)), Expr::Last(Box::new(place)))
            }
            ty => match ty.dimension(dim as u32 + 1) {
                Some((left, right)) => (Expr::Const(number(left)), Expr::Const(number(right))),
                None => return self.stop("a `foreach` over an array of no fixed size"),
            },
        };
        let (up, compare) = match (&left, &right) {
            (Expr::Const(left), Expr::Const(right)) if whole(left) > whole(right) => {
                (MINUS_MINUS, GT_EQ)
            }
            _ => (PLUS_PLUS, LT_EQ),
        };
        let index = Place {
            var,
            walk: Vec::new(),
            ty: Ty::INT,
        };
        self.push(Step::Do(assign(var, Ty::INT, left)));
        let read = Expr::Read(Box::new(index.clone()));
        let condition = Expr::Binary(compare, Box::new([read, right]));
        let begins = self.steps.len();
        let ends = self.unless(condition);
        match rest {
            // A `continue` goes on with the innermost.
            [] => {
                self.maybe(body)?;
                self.goes_on();
            }
            rest => self.foreach(array, rest, body)?,
        }
        self.push(Step::Do(Expr::Count(up, true, Box::new(index))));
        self.push(Step::Jump(begins));
        self.here(ends);
        Ok(())
    }

    fn looped(
        &mut self,
        keyword: SyntaxKind,
        condition: Option<ExprId>,
        body: Option<StmtId>,
    ) -> Made<()> {
        let given = condition.map(|it| self.expr(it)).transpose()?;
        match keyword {
            REPEAT_KW => {
                let count = given.expect("a `repeat` has a count");
                let held = self.hidden();
                let left = Place {
                    var: self.local(held),
                    walk: Vec::new(),
                    ty: Ty::Packed(Packed::vector(64, true, true)),
                };
                // An unknown count is none.
                self.push(Step::Begin(held.1, number(0)));
                let count = Expr::Given(Box::new(count), left.ty.clone());
                self.push(Step::Do(assign(left.var, left.ty.clone(), count)));
                let read = Expr::Read(Box::new(left.clone()));
                let zero = Expr::Const(ops::convert(number(0), &left.ty));
                let condition = Expr::Binary(GT, Box::new([read, zero]));
                let step = Expr::Count(MINUS_MINUS, true, Box::new(left));
                self.repeated(
                    Some(condition),
                    |it| {
                        it.push(Step::Do(step));
                        Ok(())
                    },
                    |it| it.maybe(body),
                )
            }
            DO_KW => self.left(None, true, |it| {
                let begins = it.steps.len();
                it.maybe(body)?;
                it.goes_on();
                let ends = it.unless(given.expect("a `do` has a condition"));
                it.push(Step::Jump(begins));
                it.here(ends);
                Ok(())
            }),
            _ => self.repeated(given, |_| Ok(()), |it| it.maybe(body)),
        }
    }

    fn timed(&mut self, timing: &Timing, body: Option<StmtId>) -> Made<()> {
        match timing {
            Timing::Star => {
                let wait = self.push(Step::End);
                let ((), of) = self.asking(|it| it.maybe(body))?;
                self.steps[wait] = Step::Changes(of);
                Ok(())
            }
            Timing::Delay(..) => {
                let delay = self.delay(timing)?;
                self.push(Step::Delay(delay));
                self.maybe(body)
            }
            Timing::Events(events) => {
                let events = self.events(events)?;
                self.push(Step::Wait(events));
                self.maybe(body)
            }
            Timing::Repeat(..) => self.stop("a `repeat` of an event"),
        }
    }

    fn delay(&mut self, timing: &Timing) -> Made<Expr> {
        match timing {
            Timing::Delay(HASH, delays) if delays.len() == 1 => self.expr(delays[0]),
            _ => self.stop("this delay"),
        }
    }

    /// What `write` gives, and what it reads.
    fn asking<T>(&mut self, write: impl FnOnce(&mut Self) -> Made<T>) -> Made<(T, Rc<[Place]>)> {
        let outer = std::mem::take(&mut self.touched);
        let read_objects = std::mem::take(&mut self.reads_objects);
        let made = write(self)?;
        let watched = self.all_of(&self.touched)?;
        self.touched.extend(outer);
        self.reads_objects |= read_objects;
        Ok((made, watched))
    }

    /// `expr`, and what has to change for it to.
    fn watching(&mut self, expr: ExprId) -> Made<(Expr, Rc<[Place]>)> {
        let (made, watched) = self.asking(|it| it.expr(expr))?;
        if watched.is_empty() && !matches!(made, Expr::Const(_)) {
            return self.stop("a wait for what only the process itself can change");
        }
        Ok((made, watched))
    }

    fn events(&mut self, events: &[typed::Event]) -> Made<Rc<[Event]>> {
        let mut made = Vec::new();
        for event in events {
            let typed = &self.typed[event.expr];
            let named = match typed.kind {
                ExprKind::Name(Some(_)) | ExprKind::Member { .. } => self.is_event(event.expr),
                _ => false,
            };
            let iff = event.iff.map(|iff| self.expr(iff)).transpose()?;
            let (expr, of) = match named {
                true => match self.place(event.expr, false)? {
                    Some(place) => (Expr::Const(number(0)), vec![place]),
                    None => return self.stop("this event"),
                },
                false => {
                    let (expr, of) = self.watching(event.expr)?;
                    (expr, of.to_vec())
                }
            };
            made.push(Event {
                edge: event.edge,
                expr,
                iff,
                of,
                named,
            });
        }
        Ok(made.into())
    }

    /// Whether `id` names an event, which has no value.
    fn is_event(&self, id: ExprId) -> bool {
        matches!(self.typed[id].own, Ty::Unknown(_))
    }

    /// An expression that stands as a statement.
    fn effect(&mut self, id: ExprId) -> Made<()> {
        let typed = self.typed;
        let expr = &typed[id];
        self.span = self.hir[expr.hir].span;
        match &expr.kind {
            ExprKind::Assign {
                op,
                lhs,
                rhs,
                timing,
            } if *op == LT_EQ || timing.is_some() => {
                let value = self.expr(*rhs)?;
                let delay = timing.as_ref().map(|it| self.delay(it)).transpose()?;
                if *op == LT_EQ {
                    let target = self.target(*lhs)?;
                    self.push(Step::Later(target, value, delay));
                    return Ok(());
                }
                if compound(*op).is_some() {
                    return self.stop("this delay");
                }
                let ty = typed[*lhs].ty.clone();
                let held = self.hidden();
                let var = self.local(held);
                self.push(Step::Begin(held.1, number(0)));
                self.push(Step::Do(assign(var, ty.clone(), value)));
                self.push(Step::Delay(delay.expect("it has one")));
                let read = Expr::Read(Box::new(Place {
                    var,
                    walk: Vec::new(),
                    ty: ty.clone(),
                }));
                let target = self.target(*lhs)?;
                let set = Expr::Assign(Box::new((target, ty)), None, Box::new(read));
                self.push(Step::Do(set));
            }
            ExprKind::Cast(inner) | ExprKind::Convert { operand: inner, .. } => {
                self.effect(*inner)?;
            }
            ExprKind::System(name) => self.task(name, &[])?,
            ExprKind::Call { callee, args, .. }
                if matches!(typed[*callee].kind, ExprKind::System(_)) =>
            {
                let ExprKind::System(name) = &typed[*callee].kind else {
                    unreachable!("it is one")
                };
                let sema::ExprKind::Call { args: written, .. } = &self.hir[expr.hir].kind else {
                    return self.stop("this call");
                };
                // Nothing may stand between two commas.
                let mut args = args.iter().map(|arg| arg.value);
                let args: Vec<Option<ExprId>> = (written.iter())
                    .map(|arg| match arg {
                        sema::Arg::Positional(None) => None,
                        _ => args.next(),
                    })
                    .collect();
                self.task(name, &args)?;
            }
            _ => {
                let made = self.any(id)?;
                match made {
                    Expr::Call(callee, given) if self.home.all.is_task(&callee) => {
                        self.push(Step::Call(callee, given));
                    }
                    made => {
                        self.push(Step::Do(made));
                    }
                }
            }
        }
        Ok(())
    }

    fn task(&mut self, name: &str, args: &[Option<ExprId>]) -> Made<()> {
        let radix = |name: &str| match name.as_bytes().last() {
            Some(b'b') => 2,
            Some(b'h') => 16,
            Some(b'o') => 8,
            _ => 10,
        };
        let task = match name {
            "$display" | "$displayb" | "$displayh" | "$displayo" => {
                Task::Display(true, radix(name))
            }
            "$write" | "$writeb" | "$writeh" | "$writeo" => Task::Display(false, radix(name)),
            "$strobe" | "$strobeb" | "$strobeh" | "$strobeo" => Task::Strobe(radix(name)),
            "$info" => Task::Report(Severity::Info),
            "$warning" => Task::Report(Severity::Warning),
            "$error" => Task::Report(Severity::Error),
            "$fatal" => Task::Report(Severity::Fatal),
            "$finish" | "$exit" => Task::Finish,
            "$stop" => Task::Stop,
            "$timeformat" => Task::TimeFormat,
            // Waves and buffers, of which there are none, and the assertions
            // that are left out.
            "$dumpfile" | "$dumpvars" | "$dumpon" | "$dumpoff" | "$dumpall" | "$dumpflush"
            | "$dumplimit" | "$fflush" | "$asserton" | "$assertoff" | "$assertkill" => {
                return Ok(());
            }
            _ => {
                let args: Vec<ExprId> = args.iter().flatten().copied().collect();
                let made = self.system(name, &args)?;
                if name != "$cast" {
                    self.push(Step::Do(made));
                    return Ok(());
                }
                // As a task it has no other way to say that it failed.
                let failed = self.unless(made);
                let end = self.push(Step::Jump(0));
                self.here(failed);
                let why = "the object is not of the class it is cast to";
                let why = Argument {
                    value: Expr::Const(Value::String(why.as_bytes().into())),
                    is_text: true,
                };
                self.push(Step::Task(Task::Report(Severity::Error), vec![why]));
                self.here(end);
                return Ok(());
            }
        };
        let mut given = Vec::new();
        for (place, &arg) in args.iter().enumerate() {
            let Some(arg) = arg else {
                let value = Expr::Const(Value::String(Box::from(&b" "[..])));
                given.push(Argument {
                    value,
                    is_text: true,
                });
                continue;
            };
            let is_text = self.hir[self.typed[arg].hir].kind.is_string();
            // How much is said at the end.
            if matches!(task, Task::Report(Severity::Fatal)) && place == 0 && !is_text {
                continue;
            }
            if matches!(task, Task::Finish | Task::Stop) {
                continue;
            }
            let value = self.expr(arg)?;
            given.push(Argument { value, is_text });
        }
        self.push(Step::Task(task, given));
        Ok(())
    }
}

/// `var = value`, all of it.
fn assign(var: Var, ty: Ty, value: Expr) -> Expr {
    let target = Target::Place(Place {
        var,
        walk: Vec::new(),
        ty: ty.clone(),
    });
    Expr::Assign(Box::new((target, ty)), None, Box::new(value))
}

/// What `id` always is, if that is known: a value, or `null`.
fn constant(walked: &Walked, typed: &TypedBody, id: ExprId) -> Option<Value> {
    if let ExprKind::Convert { operand, .. } = typed[id].kind
        && matches!(typed[id].ty, Ty::Class(_) | Ty::Interface(_))
    {
        return constant(walked, typed, operand);
    }
    let hir = &walked.elaboration().design()[typed.file()];
    match hir[typed[id].hir].kind {
        sema::ExprKind::Keyword(NULL_KW) => Some(Value::Handle(None)),
        _ => (typed.value(walked, id)).filter(|value| value.reason().is_none()),
    }
}

fn number(value: i64) -> Value {
    Value::Bits(sema::Bits::from_i64(32, true, value))
}

pub fn whole(value: &Value) -> Option<i64> {
    value.bits()?.to_i64()
}

/// Of these, what others than a process itself may change, each once.
fn watched(of: &[Place]) -> Rc<[Place]> {
    let mut seen = FxHashSet::default();
    (of.iter())
        .filter(|it| match &it.walk[..] {
            [] => !matches!(it.var, Var::Local { .. }) && seen.insert(it.var),
            _ => true,
        })
        .cloned()
        .collect()
}

/// A variable, to wait for it.
fn whole_of(var: Var) -> Place {
    Place {
        var,
        walk: Vec::new(),
        ty: Ty::Null,
    }
}

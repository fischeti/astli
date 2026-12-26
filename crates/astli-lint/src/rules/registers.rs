//! What `always_ff` holds: registers, and nothing that computes their next
//! value.
//!
//! Read in the design, so a flop a macro writes, `` `FF(q, d, '0) ``, is
//! judged as a written one, and a constant from parameters is known to be
//! one. What a macro writes is reported at its call: the call put it in
//! the `always_ff`.

use astli_sema::{
    BodyId, Elaboration, Event, ExprId, ExprKind, Hir, Literal, Member, Names, Node, Resolution,
    Scope, StmtId, StmtKind, SymbolKind, Timing, Value, is_constant_function, is_type_query,
};
use astli_syntax::SyntaxKind::{
    ALWAYS_FF_KW, AMP_AMP, BANG, BANG_EQ, EQ, EQ_EQ, LT_EQ, PIPE_PIPE, TILDE,
};
use astli_text::Span;

use crate::rule::DesignCx;

/// A register's next value computed in `always_comb` leaves `always_ff` a
/// list of flops, each loaded from a name, as a library's flop takes it: a
/// reset, a synchronous clear, and an enable, in that order, at most one of
/// each. It puts all of the logic where `always_comb` holds it to the rules
/// of combinational logic.
///
/// An asynchronous reset is a signal the process waits for. Any other reset
/// or enable is told by what it loads: a condition one of whose branches
/// loads constants, and holds no condition, is a reset, or a clear, and
/// one that loads data on one side and nothing on the other is an enable.
/// Past the enable, any condition is a second signal it is combined with;
/// data on both sides of a condition is a mux, as is a clear on the side of
/// an enable that holds; and a register two statements load is a mux in
/// which the last one wins. A `?:` is judged as the `if` it could be
/// written as, and a condition that is a constant chooses no value, as a
/// `generate` `if` does not. A constant is one whatever the parameters, so
/// a genvar is one in any branch, and a constant that `&&` or `||` combines
/// a condition with is the configuration's choice, not logic.
pub(crate) fn always_ff_registers_only(cx: &mut DesignCx) {
    let hir = cx.hir();
    let flops = |scope: &Scope| {
        (scope.members.iter()).any(
            |member| matches!(member, Member::Process(process) if process.kind == ALWAYS_FF_KW),
        )
    };
    for (scope, it) in hir.scopes() {
        if !flops(it) {
            continue;
        }
        // At the defaults, in a generate block too, whether they build it or
        // not: what is a constant does not depend on the parameters, and
        // only an index or a function's call is evaluated.
        let body = cx.elaboration.body_at(cx.file, scope);
        for member in &it.members {
            let Member::Process(process) = member else {
                continue;
            };
            if process.kind != ALWAYS_FF_KW {
                continue;
            }
            let resets = match &hir[process.body].kind {
                StmtKind::Timed {
                    timing: Timing::Events(events),
                    ..
                } if events.len() > 1 => &events[..],
                _ => &[],
            };
            let mut walk = Walk {
                hir,
                names: cx.names,
                elaboration: cx.elaboration,
                body,
                resets,
                found: Vec::new(),
            };
            walk.stmt(process.body, Path::default());
            walk.registers(process.body, &mut Vec::new());
            for (at, message, pointing) in walk.found {
                cx.report(cx.diagnostic(at, message).pointing(pointing));
            }
        }
    }
}

const ENABLE: &str = "compute the enable in `always_comb`";
const REGISTER: &str = "compute it in `always_comb`, and register the result";
const SELECT: &str = "select in `always_comb`, and register the result";

/// What a statement, or a value, loads into the registers it assigns.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Load {
    /// Nothing, or a register's own value back.
    Nothing,
    /// Constants alone, on no condition: what a reset loads.
    Constant,
    /// Anything else, constants on a condition among it.
    Data,
}

/// The conditions a statement stands under, as a flop takes them.
#[derive(Clone, Copy, Default)]
struct Path {
    /// How many resets and clears.
    resets: u8,
    /// Whether an enable.
    enabled: bool,
}

struct Walk<'a> {
    hir: &'a Hir,
    names: &'a Names,
    elaboration: &'a Elaboration,
    /// The definition's body at its defaults, where an index and a function's
    /// call are evaluated.
    body: BodyId,
    /// What the process waits for, if it waits for more than its clock:
    /// the signals it may reset on asynchronously.
    resets: &'a [Event],
    found: Vec<(Span, &'static str, &'static str)>,
}

/// One step on the way to a register an assignment loads: its name, a
/// member, or a select by the index it evaluates to, if it is a constant.
#[derive(PartialEq)]
enum Step<'a> {
    Name(&'a str),
    Index(Option<u64>),
}

impl<'a> Walk<'a> {
    /// Judges `id`, standing under `path`.
    fn stmt(&mut self, id: StmtId, path: Path) {
        let hir = self.hir;
        let stmt = &hir[id];
        match &stmt.kind {
            StmtKind::Expr(expr) => match hir[*expr].kind {
                ExprKind::Assign { op, lhs, rhs, .. } => {
                    if !matches!(op, EQ | LT_EQ) {
                        let at = hir[*expr].span;
                        self.found
                            .push((at, "compound assignment in `always_ff`", REGISTER));
                    }
                    self.assigned(lhs, rhs, path);
                }
                // A step, `cnt_q++`, or a task's call.
                _ => self.value(*expr, REGISTER),
            },
            StmtKind::Block { scope, stmts, .. } => {
                for member in &hir[*scope].members {
                    if let Member::Declare(symbol) = member
                        && let SymbolKind::Variable(data) = &hir[*symbol].kind
                        && let Some(init) = data.init
                    {
                        self.value(init, REGISTER);
                    }
                }
                for &stmt in stmts {
                    self.stmt(stmt, path);
                }
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let reset = signal_tested(hir, *condition)
                    .is_some_and(|signal| self.resets.iter().any(|it| same(hir, it.expr, signal)));
                let then = then_branch.map_or(Load::Nothing, |it| self.loads(it));
                let otherwise = else_branch.map_or(Load::Nothing, |it| self.loads(it));
                let path = match reset {
                    true => Path {
                        resets: path.resets + 1,
                        ..path
                    },
                    false => self.choice(*condition, then, otherwise, path),
                };
                for &branch in then_branch.iter().chain(else_branch) {
                    self.stmt(branch, path);
                }
            }
            StmtKind::Case { selector, .. } => {
                let at = selector.map_or(stmt.span, |it| hir[it].span);
                self.found.push((at, "`case` in `always_ff`", SELECT));
            }
            // A loop's header is not judged: it repeats registers.
            StmtKind::For { body, .. }
            | StmtKind::Foreach { body, .. }
            | StmtKind::Timed { body, .. } => {
                if let Some(body) = *body {
                    self.stmt(body, path);
                }
            }
            // An assertion, a wait, a `disable` computes no register.
            _ => {}
        }
    }

    /// Judges `lhs` loaded with `rhs`, a `?:` in which is judged as the
    /// `if` it could be written as: `FFSRN` writes its reset as one.
    fn assigned(&mut self, lhs: ExprId, rhs: ExprId, path: Path) {
        match self.hir[rhs].kind {
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } if !self.constant(rhs) => {
                let then = self.loads_value(lhs, then_value);
                let otherwise = self.loads_value(lhs, else_value);
                let path = self.choice(condition, then, otherwise, path);
                self.assigned(lhs, then_value, path);
                self.assigned(lhs, else_value, path);
            }
            _ if same(self.hir, lhs, rhs) => {}
            _ => self.value(rhs, REGISTER),
        }
    }

    /// Judges a choice on `condition` between branches that load `then`
    /// and `otherwise`, under `path`, and returns the path they stand
    /// under. A finding leaves its branches to be judged as if past no
    /// enable, so that one structure is reported once.
    fn choice(&mut self, condition: ExprId, then: Load, otherwise: Load, path: Path) -> Path {
        let condition = self.chosen(condition);
        if self.constant(condition) {
            return path;
        }
        let found = self.found.len();
        self.value(self.tested(condition), ENABLE);
        let at = self.hir[condition].span;
        let judged = Path {
            enabled: false,
            ..path
        };
        if self.found.len() > found {
            return judged;
        }
        if path.enabled {
            if then.max(otherwise) != Load::Nothing {
                let message = "condition under an enable in `always_ff`";
                self.found.push((at, message, ENABLE));
            }
            return judged;
        }
        match (then, otherwise) {
            (Load::Nothing, Load::Nothing) => path,
            (Load::Data, Load::Data) => {
                self.found.push((at, "mux in `always_ff`", SELECT));
                judged
            }
            (Load::Data, Load::Nothing) | (Load::Nothing, Load::Data) => Path {
                enabled: true,
                ..path
            },
            // A reset, or a clear, and what is loaded when it is not.
            _ => {
                if path.resets > 1 {
                    let message = "second clear in `always_ff`";
                    self.found.push((at, message, REGISTER));
                }
                Path {
                    resets: path.resets + 1,
                    ..path
                }
            }
        }
    }

    /// What `id` loads into the registers it assigns, all of its branches
    /// together.
    fn loads(&self, id: StmtId) -> Load {
        let hir = self.hir;
        let branch = |it: &Option<StmtId>| it.map_or(Load::Nothing, |it| self.loads(it));
        match &hir[id].kind {
            StmtKind::Expr(expr) => match hir[*expr].kind {
                ExprKind::Assign { lhs, rhs, .. } => self.loads_value(lhs, rhs),
                ExprKind::Call { .. } => Load::Nothing,
                _ => Load::Data,
            },
            StmtKind::Block { stmts, .. } => (stmts.iter().map(|&it| self.loads(it)))
                .max()
                .unwrap_or(Load::Nothing),
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => conditional(
                self.constant(*condition),
                branch(then_branch).max(branch(else_branch)),
            ),
            StmtKind::Case { .. } => Load::Data,
            StmtKind::For { body, .. }
            | StmtKind::Foreach { body, .. }
            | StmtKind::Timed { body, .. } => branch(body),
            _ => Load::Nothing,
        }
    }

    /// What `lhs` loaded with `rhs` loads, each value of a `?:` in it
    /// together.
    fn loads_value(&self, lhs: ExprId, rhs: ExprId) -> Load {
        match self.hir[rhs].kind {
            _ if same(self.hir, lhs, rhs) => Load::Nothing,
            _ if self.fixed(rhs) => Load::Constant,
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => conditional(
                self.constant(condition),
                (self.loads_value(lhs, then_value)).max(self.loads_value(lhs, else_value)),
            ),
            _ => Load::Data,
        }
    }

    /// Pushes the registers `id` loads, each with where it is assigned, and
    /// reports one a statement loads that an earlier statement of its block
    /// loads too. Only a nonblocking assignment loads a register: a variable
    /// a blocking one writes holds a value the process computes.
    fn registers(&mut self, id: StmtId, out: &mut Vec<(Vec<Step<'a>>, Span)>) {
        let hir = self.hir;
        match &hir[id].kind {
            StmtKind::Expr(expr) => match hir[*expr].kind {
                ExprKind::Assign {
                    op: LT_EQ,
                    lhs,
                    rhs,
                    ..
                } if !same(hir, lhs, rhs) => self.targets(lhs, out),
                _ => {}
            },
            StmtKind::Block { stmts, .. } => {
                let start = out.len();
                for &stmt in stmts {
                    let earlier = out.len();
                    self.registers(stmt, out);
                    let (earlier, written) = out[start..].split_at(earlier - start);
                    let again = (written.iter())
                        .find(|(register, _)| earlier.iter().any(|(it, _)| overlap(it, register)));
                    if let Some(&(_, at)) = again {
                        self.found
                            .push((at, "register loaded again in `always_ff`", SELECT));
                    }
                }
            }
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                for &branch in then_branch.iter().chain(else_branch) {
                    self.registers(branch, out);
                }
            }
            StmtKind::Case { items, .. } => {
                for body in items.iter().filter_map(|it| it.body) {
                    self.registers(body, out);
                }
            }
            StmtKind::For { body, .. }
            | StmtKind::Foreach { body, .. }
            | StmtKind::Timed { body, .. } => {
                if let Some(body) = *body {
                    self.registers(body, out);
                }
            }
            _ => {}
        }
    }

    /// Pushes the registers `lhs` names, each by the steps to it.
    fn targets(&self, lhs: ExprId, out: &mut Vec<(Vec<Step<'a>>, Span)>) {
        let hir = self.hir;
        let mut steps = Vec::new();
        let mut at = lhs;
        loop {
            match &hir[at].kind {
                ExprKind::Name(name) => {
                    steps.push(Step::Name(name));
                    break;
                }
                ExprKind::Member { base, name } => {
                    steps.push(Step::Name(&name.text));
                    at = *base;
                }
                ExprKind::Select { base, index, range } => {
                    let index = match range {
                        None => (self.elaboration.eval(self.body, *index).bits())
                            .and_then(|it| it.to_u64()),
                        Some(_) => None,
                    };
                    steps.push(Step::Index(index));
                    at = *base;
                }
                ExprKind::Concat(parts) => {
                    for &part in parts {
                        self.targets(part, out);
                    }
                    return;
                }
                _ => return,
            }
        }
        steps.reverse();
        out.push((steps, hir[lhs].span));
    }

    /// Reports the outermost logic in `id`: an operator, a conditional, a
    /// call, that is not a constant. What only connects bits passes, and so
    /// does what the rule does not know. A select's index is not judged:
    /// picking a register by address, or writing one, is what a register
    /// file does.
    fn value(&mut self, id: ExprId, pointing: &'static str) {
        let hir = self.hir;
        let expr = &hir[id];
        match &expr.kind {
            ExprKind::Unary { .. }
            | ExprKind::Postfix { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Call { .. }
            | ExprKind::Inside { .. }
            | ExprKind::Stream { .. }
            | ExprKind::With { .. } => {
                if !self.constant(id) {
                    self.found
                        .push((expr.span, "logic in `always_ff`", pointing));
                }
            }
            ExprKind::Select { base, .. }
            | ExprKind::Member { base, .. }
            | ExprKind::Cast { operand: base, .. } => self.value(*base, pointing),
            ExprKind::Replication { concat, .. } => self.value(*concat, pointing),
            ExprKind::Concat(parts) => {
                for &part in parts {
                    self.value(part, pointing);
                }
            }
            ExprKind::Pattern { items, .. } => {
                for item in items {
                    self.value(item.value, pointing);
                }
            }
            _ => {}
        }
    }

    /// What `condition` chooses by, past the constants `&&` and `||`
    /// combine it with: `Enable && en_i` chooses by `en_i` where the
    /// parameter lets it, and by nothing where not.
    fn chosen(&self, condition: ExprId) -> ExprId {
        match self.hir[condition].kind {
            ExprKind::Binary {
                op: AMP_AMP | PIPE_PIPE,
                lhs,
                rhs,
            } if self.constant(lhs) => self.chosen(rhs),
            ExprKind::Binary {
                op: AMP_AMP | PIPE_PIPE,
                lhs,
                rhs,
            } if self.constant(rhs) => self.chosen(lhs),
            _ => condition,
        }
    }

    /// What `condition` tests: one `!` or `~` on it is the low level of a
    /// reset or an enable.
    fn tested(&self, condition: ExprId) -> ExprId {
        match self.hir[condition].kind {
            ExprKind::Unary {
                op: BANG | TILDE,
                operand,
            } => operand,
            _ => condition,
        }
    }

    /// Whether `id` is a constant whatever the parameters: it reads no
    /// net, variable or port, as `Width - 1` and `4'(Depth)` do not, and
    /// calls only what computes from its arguments alone. A query of a
    /// type, `$bits(q)`, is one whatever it asks of. A function's call is
    /// one where it evaluates, as only a constant function's does; a name
    /// sema cannot resolve is none, as it may be a signal.
    fn constant(&self, id: ExprId) -> bool {
        let hir = self.hir;
        // A member that names no symbol is a struct's, read with its base.
        match self.names.expr(id) {
            Some(Resolution::Declared(at)) => {
                return !matches!(
                    self.elaboration.design().symbol(at).kind,
                    SymbolKind::Net(_) | SymbolKind::Variable(_) | SymbolKind::Port(_)
                );
            }
            Some(_) => return false,
            None => {}
        }
        if let ExprKind::Call { callee, .. } = &hir[id].kind {
            match &hir[*callee].kind {
                ExprKind::System(name) if is_type_query(name) => return true,
                ExprKind::System(name) if !is_constant_function(name) => return false,
                ExprKind::System(_) => {}
                _ => return !matches!(self.elaboration.eval(self.body, id), Value::Unknown(_)),
            }
        }
        let mut constant = true;
        hir.expr_children(id, |child| {
            if let Node::Expr(child) = child {
                constant = constant && self.constant(child);
            }
        });
        constant
    }

    /// Whether `id` is a value a reset loads: a constant, or a pattern or
    /// a concatenation of them, which evaluate only once their type is
    /// known, as `'{default: '0}` does.
    fn fixed(&self, id: ExprId) -> bool {
        match &self.hir[id].kind {
            _ if self.constant(id) => true,
            ExprKind::Pattern { items, .. } => items.iter().all(|it| self.fixed(it.value)),
            ExprKind::Concat(parts) => parts.iter().all(|&it| self.fixed(it)),
            ExprKind::Replication { concat, .. } => self.fixed(*concat),
            ExprKind::Cast { operand, .. } => self.fixed(*operand),
            _ => false,
        }
    }
}

/// Whether two registers may be one: unless a member, or a constant index,
/// tells them apart, as `q[0]` and `q[1]` are.
fn overlap(a: &[Step], b: &[Step]) -> bool {
    a.iter().zip(b).all(|(a, b)| match (a, b) {
        (Step::Index(Some(i)), Step::Index(Some(j))) => i == j,
        (Step::Index(_), Step::Index(_)) => true,
        _ => a == b,
    })
}

/// What a choice loads, on a condition that is a `constant` or not, between
/// branches that together load `load`: constants a condition picks are no
/// longer what a reset loads.
fn conditional(constant: bool, load: Load) -> Load {
    match load {
        Load::Constant if !constant => Load::Data,
        _ => load,
    }
}

/// The signal `condition` tests alone, at either level: under `!` or `~`,
/// or compared with 0 or 1.
fn signal_tested(hir: &Hir, condition: ExprId) -> Option<ExprId> {
    match hir[condition].kind {
        ExprKind::Unary {
            op: BANG | TILDE,
            operand,
        } => signal_tested(hir, operand),
        ExprKind::Binary {
            op: EQ_EQ | BANG_EQ,
            lhs,
            rhs,
        } => match (is_bit(hir, lhs), is_bit(hir, rhs)) {
            (false, true) => signal_tested(hir, lhs),
            (true, false) => signal_tested(hir, rhs),
            _ => None,
        },
        ExprKind::Name(_) | ExprKind::Member { .. } | ExprKind::Select { .. } => Some(condition),
        _ => None,
    }
}

/// Whether `expr` is a literal of 0 or 1.
fn is_bit(hir: &Hir, expr: ExprId) -> bool {
    let ExprKind::Literal { value, .. } = &hir[expr].kind else {
        return false;
    };
    matches!(&**value, Literal::Bits(bits)
        if !bits.has_unknown() && matches!(bits.to_u64(), Some(0 | 1)))
}

/// Whether `a` and `b` name the same signal: a name, a member of one, or a
/// select of one by the same index.
fn same(hir: &Hir, a: ExprId, b: ExprId) -> bool {
    match (&hir[a].kind, &hir[b].kind) {
        (ExprKind::Name(a), ExprKind::Name(b))
        | (ExprKind::Literal { text: a, .. }, ExprKind::Literal { text: b, .. }) => a == b,
        (ExprKind::Member { base: a, name: x }, ExprKind::Member { base: b, name: y }) => {
            x.text == y.text && same(hir, *a, *b)
        }
        (
            ExprKind::Select {
                base: a,
                index: i,
                range: None,
            },
            ExprKind::Select {
                base: b,
                index: j,
                range: None,
            },
        ) => same(hir, *a, *b) && same(hir, *i, *j),
        _ => false,
    }
}

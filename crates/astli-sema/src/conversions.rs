//! Each place in a frame of what is built where a value is given to
//! something of a type, or two are compared: what typing checks the
//! conversion of, and the width rules the widths of.

use astli_syntax::SyntaxKind::{self, *};

use crate::design::SymbolRef;
use crate::elab::Operator;
use crate::hir::SymbolId;
use crate::typed::{
    Connected, Connection, Data, ExprId, ExprKind, Instance, Member, Parameter, Stands, StmtId,
    StmtKind, Subroutine, Timing, TypedBody,
};

/// A value given to something of a type, or two values compared.
#[derive(Debug, Clone, Copy)]
pub struct Conversion<'a> {
    pub kind: ConversionKind<'a>,
    /// What keeps the frame from evaluating it: typing reads what stands
    /// in a class or in a branch ruled out, and the width rules do not.
    pub stands: Stands,
}

#[derive(Debug, Clone, Copy)]
pub enum ConversionKind<'a> {
    /// `lhs = rhs` or `<=`, or a compound assignment, by its operator.
    Assign {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    },
    /// A net's or a variable's initialiser.
    Init { data: &'a Data, value: ExprId },
    /// A parameter's default, where the frame's body is given no other.
    Default {
        parameter: &'a Parameter,
        value: ExprId,
    },
    /// An override of a parameter of the instance's definition.
    Override {
        instance: &'a Instance,
        parameter: SymbolId,
        value: ExprId,
    },
    /// A connection of the instance to an input or an output of its
    /// definition.
    Connection {
        instance: &'a Instance,
        connection: &'a Connection,
        output: bool,
    },
    /// An argument of a call to an input of the subroutine.
    Argument {
        subroutine: SymbolRef,
        formal: SymbolRef,
        value: ExprId,
    },
    /// What a function returns.
    Return {
        function: &'a Subroutine,
        value: ExprId,
    },
    /// A comparison's operands, by its operator.
    Compare {
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    },
}

impl TypedBody {
    /// Gives `f` each conversion in the frame, in the order of its members,
    /// each before what it holds. What a property's operators, a type and
    /// constraints hold is not typed, and an instance's overrides and
    /// connections give only the arguments of calls.
    pub fn conversions<'a>(&'a self, f: impl FnMut(Conversion<'a>)) {
        let mut walk = Walk {
            body: self,
            arguments_only: false,
            function: None,
            f,
        };
        walk.members(self.members());
    }
}

struct Walk<'a, F> {
    body: &'a TypedBody,
    /// Whether what is walked is an instance's override or connection, of
    /// which only the arguments of calls are given.
    arguments_only: bool,
    /// The function whose body is walked, if it returns a value.
    function: Option<&'a Subroutine>,
    f: F,
}

impl<'a, F: FnMut(Conversion<'a>)> Walk<'a, F> {
    /// Gives `kind`, which stands as `expr` does.
    fn give(&mut self, kind: ConversionKind<'a>, expr: ExprId) {
        let stands = self.body[expr].stands;
        (self.f)(Conversion { kind, stands });
    }

    fn members(&mut self, members: &'a [Member]) {
        for member in members {
            match member {
                Member::Assign(assignments) => self.exprs(assignments),
                Member::Process(process) => self.stmt(process.body),
                Member::Data(data) => self.data(data),
                // An override replaces the default, which is then never
                // evaluated, and may not fit the parameters the instance
                // gives the rest. The override is given where it stands.
                Member::Parameter(parameter) => {
                    if let Some(value) = parameter.default
                        && !self.body[value].stands.beside
                    {
                        self.give(ConversionKind::Default { parameter, value }, value);
                        self.expr(value);
                    }
                }
                Member::Instance(instance) => self.instance(instance),
                Member::Leaf {
                    overrides,
                    connections,
                    ..
                } => self.arguments(overrides.iter().chain(connections).copied()),
                Member::Subroutine(subroutine) => {
                    let returns = subroutine.returns.as_ref().map(|_| subroutine);
                    let outer = std::mem::replace(&mut self.function, returns);
                    self.locals(&subroutine.locals);
                    self.stmts(&subroutine.body);
                    self.function = outer;
                }
                Member::Class { members, .. } => self.members(members),
                _ => {}
            }
        }
    }

    fn data(&mut self, data: &'a Data) {
        if let Some(value) = data.init {
            self.give(ConversionKind::Init { data, value }, value);
            self.expr(value);
        }
    }

    fn locals(&mut self, locals: &'a [Data]) {
        for data in locals {
            self.data(data);
        }
    }

    /// Each override of `instance` and, if it is a single one, each of its
    /// connections to an input or an output. A connection of an array of
    /// instances may be split across them.
    fn instance(&mut self, instance: &'a Instance) {
        for &(parameter, value) in &instance.overrides {
            let kind = ConversionKind::Override {
                instance,
                parameter,
                value,
            };
            self.give(kind, value);
        }
        let connected = |connection: &Connection| match connection.value {
            Connected::Expr(value) => Some(value),
            _ => None,
        };
        for connection in instance.connections.iter().filter(|_| !instance.array) {
            let Some(direction @ (INPUT_KW | OUTPUT_KW)) = connection.direction else {
                continue;
            };
            let stands = match connection.value {
                Connected::Nothing => continue,
                Connected::Expr(value) => self.body[value].stands,
                Connected::Wildcard { .. } => Stands::default(),
            };
            let kind = ConversionKind::Connection {
                instance,
                connection,
                output: direction == OUTPUT_KW,
            };
            (self.f)(Conversion { kind, stands });
        }
        self.arguments(instance.overrides.iter().map(|it| it.1));
        self.arguments(instance.connections.iter().filter_map(connected));
    }

    /// The arguments of the calls in `exprs`, alone.
    fn arguments(&mut self, exprs: impl Iterator<Item = ExprId>) {
        let outer = std::mem::replace(&mut self.arguments_only, true);
        exprs.for_each(|expr| self.expr(expr));
        self.arguments_only = outer;
    }

    fn stmts(&mut self, stmts: &'a [StmtId]) {
        for &stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: StmtId) {
        let body = self.body;
        match &body[stmt].kind {
            StmtKind::Empty | StmtKind::Break | StmtKind::Continue | StmtKind::Opaque(_) => {}
            StmtKind::Expr(expr)
            | StmtKind::Trigger(expr)
            | StmtKind::ProceduralAssign { expr, .. } => self.expr(*expr),
            StmtKind::Disable(expr) => self.exprs(expr.as_slice()),
            StmtKind::Return(value) => {
                if let Some(value) = *value {
                    if let Some(function) = self.function {
                        self.give(ConversionKind::Return { function, value }, value);
                    }
                    self.expr(value);
                }
            }
            StmtKind::Constraint { exprs, .. } => exprs.iter().for_each(|&it| self.expr(it)),
            StmtKind::Block { locals, stmts, .. } => {
                self.locals(locals);
                self.stmts(stmts);
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(*condition);
                self.stmts(then_branch.as_slice());
                self.stmts(else_branch.as_slice());
            }
            StmtKind::Case {
                selector, items, ..
            } => {
                self.exprs(selector.as_slice());
                for item in items {
                    self.exprs(&item.labels);
                    self.stmts(item.body.as_slice());
                }
            }
            StmtKind::For {
                locals,
                init,
                condition,
                step,
                body,
            } => {
                self.locals(locals);
                self.exprs(init);
                self.exprs(condition.as_slice());
                self.exprs(step);
                self.stmts(body.as_slice());
            }
            StmtKind::Foreach { array, body, .. } => {
                self.expr(*array);
                self.stmts(body.as_slice());
            }
            StmtKind::Loop {
                condition, body, ..
            }
            | StmtKind::Wait { condition, body } => {
                self.exprs(condition.as_slice());
                self.stmts(body.as_slice());
            }
            StmtKind::Timed { timing, body } => {
                self.timing(timing);
                self.stmts(body.as_slice());
            }
            StmtKind::Assertion {
                condition,
                pass,
                fail,
                ..
            } => {
                self.expr(*condition);
                self.stmts(pass.as_slice());
                self.stmts(fail.as_slice());
            }
            // Its clock and `disable iff` stand beside what is evaluated.
            StmtKind::ConcurrentAssertion { pass, fail, .. } => {
                self.stmts(pass.as_slice());
                self.stmts(fail.as_slice());
            }
        }
    }

    fn timing(&mut self, timing: &'a Timing) {
        let events = match timing {
            Timing::Delay(_, values) => return self.exprs(values),
            Timing::Star => return,
            Timing::Repeat(count, events) => {
                self.expr(*count);
                events
            }
            Timing::Events(events) => events,
        };
        for event in events {
            self.expr(event.expr);
            self.exprs(event.iff.as_slice());
        }
    }

    fn exprs(&mut self, exprs: &'a [ExprId]) {
        for &expr in exprs {
            self.expr(expr);
        }
    }

    fn expr(&mut self, expr: ExprId) {
        let body = self.body;
        match &body[expr].kind {
            &ExprKind::Assign { op, lhs, rhs, .. } if !self.arguments_only => {
                self.give(ConversionKind::Assign { op, lhs, rhs }, expr);
            }
            &ExprKind::Binary { op, lhs, rhs }
                if !self.arguments_only && Operator::of(op) == Some(Operator::Compare) =>
            {
                self.give(ConversionKind::Compare { op, lhs, rhs }, expr);
            }
            ExprKind::Call {
                subroutine: Some(subroutine),
                args,
                ..
            } => {
                for arg in args {
                    if let (Some(formal), true) = (arg.formal, arg.input) {
                        let kind = ConversionKind::Argument {
                            subroutine: *subroutine,
                            formal,
                            value: arg.value,
                        };
                        self.give(kind, arg.value);
                    }
                }
            }
            _ => {}
        }
        body.operands(expr, |operand| self.expr(operand));
        if let ExprKind::Assign {
            timing: Some(timing),
            ..
        } = &body[expr].kind
        {
            self.timing(timing);
        }
    }
}

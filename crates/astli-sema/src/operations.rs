//! Each operation in a frame of what is built: an operator and its
//! operands, a select, an edge, an enum's members. What typing checks
//! besides conversions, and the lint rules on selects and operands read.

use astli_syntax::SyntaxKind::{self, *};

use crate::built::Frame;
use crate::elab::{Elaboration, Walked};
use crate::hir::*;

/// An operation, with where it stands.
#[derive(Debug, Clone)]
pub struct Operation {
    pub kind: OperationKind,
    /// Whether it stands in a class, where nothing is evaluated.
    pub in_class: bool,
    /// Whether a branch around it that a constant condition rules out
    /// never evaluates it, as one parameter's value or another's decides.
    pub unevaluated: bool,
}

#[derive(Debug, Clone)]
pub enum OperationKind {
    /// `expr`, a binary operator `op` and its operands.
    Binary {
        expr: ExprId,
        op: SyntaxKind,
        lhs: ExprId,
        rhs: ExprId,
    },
    /// `expr`, a unary operator `op` and its operand.
    Unary {
        expr: ExprId,
        op: SyntaxKind,
        operand: ExprId,
    },
    /// `expr`, `condition ? then_value : else_value`.
    Conditional {
        expr: ExprId,
        condition: ExprId,
        then_value: ExprId,
        else_value: ExprId,
    },
    /// `expr`, `base[index]`, or with `range` a part-select, `base[index:end]`
    /// or `+:` or `-:` a width, by its operator.
    Select {
        expr: ExprId,
        base: ExprId,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    },
    /// An event that waits for an edge, `posedge` or another, of `expr`.
    Edge { edge: SyntaxKind, expr: ExprId },
    /// A member of an enum the frame declares.
    EnumMember(SymbolId),
}

impl Elaboration {
    /// Gives `f` each operation in `frame`, in the order of a walk of its
    /// members, each before what it holds. A property's operators, a type,
    /// a pattern's keys, what `::` follows and constraints are not walked,
    /// nor an instance's overrides, as one given to a type parameter may
    /// read as a select of a type's name. Which branches a constant
    /// condition rules out is read through `walked`, the frame body's.
    pub fn operations(&self, frame: &Frame, walked: &Walked, f: impl FnMut(Operation)) {
        let mut walk = Walk {
            elaboration: self,
            frame,
            walked,
            hir: &self.design()[frame.file],
            unevaluated: 0,
            in_class: false,
            f,
        };
        walk.scope(frame.scope);
    }
}

struct Walk<'a, F> {
    elaboration: &'a Elaboration,
    frame: &'a Frame,
    walked: &'a Walked<'a>,
    hir: &'a Hir,
    /// How many branches around what is walked a constant condition rules
    /// out.
    unevaluated: u32,
    in_class: bool,
    f: F,
}

impl<F: FnMut(Operation)> Walk<'_, F> {
    fn give(&mut self, kind: OperationKind) {
        let (in_class, unevaluated) = (self.in_class, self.unevaluated > 0);
        (self.f)(Operation {
            kind,
            in_class,
            unevaluated,
        });
    }

    /// Walks what `walk` does as a branch that is `evaluated`, or not.
    fn branch(&mut self, evaluated: bool, walk: impl FnOnce(&mut Self)) {
        self.unevaluated += u32::from(!evaluated);
        walk(self);
        self.unevaluated -= u32::from(!evaluated);
    }

    fn scope(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for member in &hir[scope].members {
            match member {
                Member::Assign(assignments) => {
                    for &assignment in assignments {
                        self.expr(assignment);
                    }
                }
                Member::Process(process) => self.stmt(process.body),
                Member::Declare(symbol) => self.declared(*symbol),
                _ => {}
            }
        }
    }

    fn declared(&mut self, symbol: SymbolId) {
        let hir = self.hir;
        match &hir[symbol].kind {
            SymbolKind::Net(data) | SymbolKind::Variable(data) => {
                if let Some(init) = data.init {
                    self.expr(init);
                }
            }
            SymbolKind::Parameter(Parameter {
                is_type: false,
                value: Some(value),
                ..
            }) => {
                // An overridden default is never evaluated.
                if !self.elaboration.is_given(self.frame.body, symbol) {
                    self.expr(*value);
                }
            }
            SymbolKind::EnumMember { .. } => self.give(OperationKind::EnumMember(symbol)),
            // A connection is evaluated where the instance stands.
            SymbolKind::Instance(instance) => {
                for connection in &instance.connections {
                    let value = match connection {
                        Arg::Positional(value) | Arg::Named { value, .. } => *value,
                        Arg::Implicit { value, .. } => Some(*value),
                        Arg::Wildcard(_) => None,
                    };
                    if let Some(value) = value {
                        self.expr(value);
                    }
                }
            }
            SymbolKind::Subroutine { scope, body, .. } => {
                self.locals(*scope);
                for &stmt in body {
                    self.stmt(stmt);
                }
            }
            SymbolKind::Class(class) => {
                let outer = std::mem::replace(&mut self.in_class, true);
                self.scope(class.scope);
                self.in_class = outer;
            }
            _ => {}
        }
    }

    /// The initialisers of the variables a block, a loop or a function
    /// declares.
    fn locals(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for member in &hir[scope].members {
            if let Member::Declare(symbol) = member
                && let SymbolKind::Variable(_) = hir[*symbol].kind
            {
                self.declared(*symbol);
            }
        }
    }

    fn stmt(&mut self, stmt: StmtId) {
        let hir = self.hir;
        match &hir[stmt].kind {
            StmtKind::Block { scope, .. } => self.locals(*scope),
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(*condition);
                let taken = self.walked.taken(*condition);
                for (stmt, way) in [(then_branch, true), (else_branch, false)] {
                    if let Some(stmt) = stmt {
                        self.branch(taken != Some(!way), |walk| walk.stmt(*stmt));
                    }
                }
                return;
            }
            StmtKind::For { header, .. } => self.locals(header.scope),
            StmtKind::Timed { timing, .. } => self.timing(timing),
            // What a property's operators build is not walked.
            StmtKind::ConcurrentAssertion { pass, fail, .. } => {
                for stmt in [pass, fail].into_iter().flatten() {
                    self.stmt(*stmt);
                }
                return;
            }
            _ => {}
        }
        hir.stmt_children(stmt, |child| self.child(child));
    }

    fn expr(&mut self, expr: ExprId) {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Assign {
                timing: Some(timing),
                ..
            } => self.timing(timing),
            // The right of `&&`, `&&&`, `||` or `->` is not evaluated where
            // the left decides.
            ExprKind::Binary {
                op: op @ (AMP_AMP | AMP_AMP_AMP | PIPE_PIPE | MINUS_GT),
                lhs,
                rhs,
            } => {
                let (op, lhs, rhs) = (*op, *lhs, *rhs);
                self.give(OperationKind::Binary { expr, op, lhs, rhs });
                self.expr(lhs);
                let decides = self.walked.taken(lhs) == Some(op == PIPE_PIPE);
                self.branch(!decides, |walk| walk.expr(rhs));
                return;
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let (op, lhs, rhs) = (*op, *lhs, *rhs);
                self.give(OperationKind::Binary { expr, op, lhs, rhs });
            }
            ExprKind::Unary { op, operand } => {
                let (op, operand) = (*op, *operand);
                self.give(OperationKind::Unary { expr, op, operand });
            }
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => {
                let (condition, then_value, else_value) = (*condition, *then_value, *else_value);
                self.give(OperationKind::Conditional {
                    expr,
                    condition,
                    then_value,
                    else_value,
                });
                self.expr(condition);
                let taken = self.walked.taken(condition);
                self.branch(taken != Some(false), |walk| walk.expr(then_value));
                self.branch(taken != Some(true), |walk| walk.expr(else_value));
                return;
            }
            ExprKind::Select { base, index, range } => {
                let (base, index, range) = (*base, *index, *range);
                self.give(OperationKind::Select {
                    expr,
                    base,
                    index,
                    range,
                });
            }
            // A type is not walked, as a declaration's is not, and neither is
            // what a pattern's key names.
            ExprKind::Pattern { items, .. } => {
                for item in items {
                    self.expr(item.value);
                }
                return;
            }
            ExprKind::Cast { operand, .. } => return self.expr(*operand),
            // What `::` follows names a package or a class; a property's
            // operators are not walked, nor are constraints, as a class's
            // are not.
            ExprKind::Type(_)
            | ExprKind::Scoped { .. }
            | ExprKind::Property(_)
            | ExprKind::Constrained { .. } => return,
            _ => {}
        }
        hir.expr_children(expr, |child| self.child(child));
    }

    fn child(&mut self, child: Node) {
        match child {
            Node::Expr(expr) => self.expr(expr),
            Node::Stmt(stmt) => self.stmt(stmt),
        }
    }

    /// Each event of `timing` that waits for an edge.
    fn timing(&mut self, timing: &Timing) {
        let (Timing::Events(events) | Timing::Repeat(_, events)) = timing else {
            return;
        };
        for event in events {
            if let Some(edge) = event.edge {
                let expr = event.expr;
                self.give(OperationKind::Edge { edge, expr });
            }
        }
    }
}

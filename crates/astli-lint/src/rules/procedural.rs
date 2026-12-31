//! Procedural blocks: how they are opened, and the assignments inside.

use std::collections::BTreeMap;

use astli_sema::{Member, StmtId};
use astli_syntax::SyntaxKind::{
    ALWAYS_COMB_KW, ALWAYS_FF_KW, ALWAYS_KW, ALWAYS_LATCH_KW, AT, BEGIN_KW, COMMA, DELAY_CONTROL,
    EDGE_KW, EVENT_CONTROL, IDENT, L_PAREN, LT_EQ, MINUS_MINUS, NEGEDGE_KW, OR_KW, PAREN_EXPR,
    PLUS_PLUS, POSEDGE_KW, PROCEDURAL_BLOCK, R_PAREN, STAR, WAIT_ORDER_STMT, WAIT_STMT,
};
use astli_syntax::ast::{
    Assignment, AstNode, Block, Declarator, DisableStmt, EventControl, Expr, ExprStmt, LabeledStmt,
    ProceduralBlock,
};
use astli_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, significant_tokens};
use astli_text::Span;
use rowan::TextRange;
use rustc_hash::{FxHashMap, FxHashSet};

use super::drivers::{described, listed, parts};
use super::generate::label;
use crate::hardware::Unlisted;
use crate::rule::{Cx, DesignCx};

/// In sequential logic, a blocking assignment to a variable another process
/// reads races with that process: which value it sees depends on the order
/// the simulator runs them in. A variable declared inside the block is read
/// by no other process, so it may be assigned either way.
///
/// An `always` that waits for edges is sequential logic as `always_ff` is,
/// whichever keyword says so.
pub(crate) fn always_ff_non_blocking(cx: &mut Cx) {
    for block in cx.nodes::<ProceduralBlock>() {
        let in_what = match block.keyword().map(|it| it.kind()) {
            Some(ALWAYS_FF_KW) => "`always_ff`",
            Some(ALWAYS_KW) if edge_triggered(&block) => "an edge-triggered `always`",
            _ => continue,
        };
        let locals = declared(block.syntax());
        for (op, target) in writes(block.syntax()) {
            if op.kind() == LT_EQ || target.is_some_and(|target| local(&target, &locals)) {
                continue;
            }
            let diagnostic = cx
                .diagnostic(op.text_range(), format!("blocking assignment in {in_what}"))
                .pointing("use `<=`")
                .note("another process reading this variable sees the old or the new value, depending on the order the two run in");
            cx.report(diagnostic);
        }
    }
}

/// A variable written with `=` and with `<=` in one block is written at two
/// times: the blocking write at once, the non-blocking one after the block.
/// A read between or after them sees the one or the other, and the later
/// write in the text is not always the one that wins. A part of a variable
/// is the variable, but a member of it is not.
///
/// An `initial` block, and an `always` that waits again inside, are left
/// out: a testbench sets a signal up with `=` and drives it with `<=` after
/// each clock edge, and the wait between them keeps the two apart.
pub(crate) fn mixed_assignment(cx: &mut Cx) {
    let always = [ALWAYS_KW, ALWAYS_FF_KW, ALWAYS_COMB_KW, ALWAYS_LATCH_KW];
    for block in cx.nodes::<ProceduralBlock>() {
        let Some(body) = block.body().filter(|_| {
            block
                .keyword()
                .is_some_and(|it| always.contains(&it.kind()))
        }) else {
            continue;
        };
        let leading = (body.syntax().first_child()).filter(|it| it.kind() == EVENT_CONTROL);
        if waits_again(body.syntax(), leading.as_ref()) {
            continue;
        }
        // Each variable written, with how it was first and where.
        let mut first: FxHashMap<String, (bool, TextRange)> = FxHashMap::default();
        let mut reported = FxHashSet::default();
        for (op, target) in writes(block.syntax()) {
            let non_blocking = op.kind() == LT_EQ;
            let mut names = Vec::new();
            if let Some(target) = target {
                roots(&target, &mut names);
            }
            for name in names {
                let (before, at) = *first
                    .entry(name.text().to_string())
                    .or_insert((non_blocking, name.text_range()));
                if before == non_blocking || !reported.insert(name.text().to_string()) {
                    continue;
                }
                let (now, earlier) = match non_blocking {
                    true => ("`<=`", "`=`"),
                    false => ("`=`", "`<=`"),
                };
                let diagnostic = cx
                    .diagnostic(
                        name.text_range(),
                        format!(
                            "`{}` is written with {now} after it was written with {earlier} in one block",
                            name.text()
                        ),
                    )
                    .label(cx.span(at), format!("written with {earlier} here"))
                    .note("the two writes take effect at different times, so what a read sees depends on where it stands");
                cx.report(diagnostic);
            }
        }
    }
}

/// In combinational logic, a non-blocking assignment takes effect only after
/// the block, so a read later in it sees the old value, and the block runs
/// again when the new one lands.
pub(crate) fn always_comb_blocking(cx: &mut Cx) {
    for block in blocks(cx, ALWAYS_COMB_KW) {
        for (op, _) in writes(block.syntax()) {
            if op.kind() != LT_EQ {
                continue;
            }
            let diagnostic = cx
                .diagnostic(op.text_range(), "non-blocking assignment in `always_comb`")
                .pointing("use `=`")
                .note("a read later in the block sees the old value, not this one");
            cx.report(diagnostic);
        }
    }
}

/// `always @*` is combinational logic by intent, which `always_comb` says
/// outright: it also runs once at time zero, and a tool can check that the
/// block infers no latch and that nothing else drives what it assigns.
pub(crate) fn always_comb(cx: &mut Cx) {
    for block in blocks(cx, ALWAYS_KW) {
        let control = (block.body())
            .and_then(|body| body.syntax().first_child())
            .and_then(EventControl::cast);
        let starred = control.is_some_and(|control| {
            let kinds: Vec<_> = significant_tokens(control.syntax())
                .map(|token| token.kind())
                .collect();
            kinds == [AT, STAR] || kinds == [AT, L_PAREN, STAR, R_PAREN]
        });
        let Some(keyword) = block.keyword().filter(|_| starred) else {
            continue;
        };
        let diagnostic = cx
            .diagnostic(keyword.text_range(), "`always @*` instead of `always_comb`")
            .pointing("write `always_comb`, without the `@*`");
        cx.report(diagnostic);
    }
}

/// An `always` that waits only for edges is sequential logic by intent,
/// which `always_ff` says outright: a tool can then check that nothing else
/// writes what it assigns. A block that waits again inside, as a
/// testbench's may, cannot be `always_ff`, and is left alone.
pub(crate) fn always_ff(cx: &mut Cx) {
    for block in blocks(cx, ALWAYS_KW) {
        let Some(keyword) = block.keyword().filter(|_| edge_triggered(&block)) else {
            continue;
        };
        let diagnostic = cx
            .diagnostic(
                keyword.text_range(),
                "edge-triggered `always` instead of `always_ff`",
            )
            .pointing("write `always_ff`");
        cx.report(diagnostic);
    }
}

/// Whether the `always` block waits for edges, and only once.
fn edge_triggered(block: &ProceduralBlock) -> bool {
    let Some(body) = block.body() else {
        return false;
    };
    let control = body.syntax().first_child().and_then(EventControl::cast);
    control.is_some_and(|control| {
        edges(&control) && !waits_again(body.syntax(), Some(control.syntax()))
    })
}

/// Whether `control` waits for edges alone: each event it lists, between
/// `or` and `,`, is a `posedge`, `negedge` or `edge`.
fn edges(control: &EventControl) -> bool {
    let Some(list) = (control.syntax().first_child()).filter(|it| it.kind() == PAREN_EXPR) else {
        return false;
    };
    // The parentheses around a nested expression are inside its node, so
    // the only ones among the list's own children are its own.
    let elements: Vec<_> = (list.children_with_tokens())
        .filter(|it| !it.kind().is_trivia() && !matches!(it.kind(), L_PAREN | R_PAREN))
        .collect();
    !elements.is_empty()
        && (elements.split(|it| matches!(it.kind(), OR_KW | COMMA))).all(|event| {
            (event.first()).is_some_and(|it| matches!(it.kind(), POSEDGE_KW | NEGEDGE_KW | EDGE_KW))
        })
}

/// Whether `body` holds a timing control that blocks, besides the `control`
/// it starts with, if any: a `wait`, or a delay or event control before a statement
/// or in a blocking assignment. One in a non-blocking assignment only delays
/// the update, which `always_ff` allows.
fn waits_again(body: &SyntaxNode, control: Option<&SyntaxNode>) -> bool {
    body.descendants().any(|node| match node.kind() {
        WAIT_STMT | WAIT_ORDER_STMT => true,
        DELAY_CONTROL | EVENT_CONTROL if Some(&node) != control => !(node.ancestors())
            .find_map(Assignment::cast)
            .and_then(|assignment| assignment.op())
            .is_some_and(|op| op.kind() == LT_EQ),
        _ => false,
    })
}

/// The procedural blocks in the file that `keyword` opens.
fn blocks<'a>(cx: &Cx<'a>, keyword: SyntaxKind) -> impl Iterator<Item = ProceduralBlock> + use<'a> {
    cx.nodes::<ProceduralBlock>()
        .filter(move |block| block.keyword().is_some_and(|it| it.kind() == keyword))
}

/// Each statement under `body` that writes a variable: its operator, and the
/// expression written. An increment's operator is its `++` or `--`.
///
/// Only statements count, so a `for` header's `i = 0` and `i++` do not.
fn writes(body: &SyntaxNode) -> impl Iterator<Item = (SyntaxToken, Option<Expr>)> {
    body.descendants()
        .filter_map(ExprStmt::cast)
        .filter_map(
            |statement| match (statement.assignment(), statement.expr()) {
                (Some(assignment), _) => Some((assignment.op()?, assignment.lhs())),
                (None, Some(Expr::PostfixExpr(step))) => step_of(step.op()?, step.expr()),
                (None, Some(Expr::UnaryExpr(step))) => step_of(step.op()?, step.expr()),
                _ => None,
            },
        )
}

fn step_of(op: SyntaxToken, operand: Option<Expr>) -> Option<(SyntaxToken, Option<Expr>)> {
    matches!(op.kind(), PLUS_PLUS | MINUS_MINUS).then_some((op, operand))
}

/// The names of the variables declared under `body`, loop variables among
/// them.
///
/// Names are not scoped: one declared in one `begin`-`end` counts across the
/// block. Shadowing a module's signal with a local of the same name, in a
/// sibling block, is rare enough not to pay for scopes here.
fn declared(body: &SyntaxNode) -> FxHashSet<String> {
    body.descendants()
        .filter_map(Declarator::cast)
        .filter_map(|declarator| declarator.name())
        .map(|name| name.text().to_string())
        .collect()
}

/// The names of the variables `target` writes: those of the name, the part
/// of one a select reaches, or the concatenation of such. A member is none:
/// `h.f` writes a field of the object a handle holds, not `h`, and without
/// types it cannot be told from a struct's.
fn roots(target: &Expr, names: &mut Vec<SyntaxToken>) {
    match target {
        Expr::NameRef(name) => names.extend(name.name()),
        Expr::IndexExpr(select) => select.base().iter().for_each(|it| roots(it, names)),
        Expr::ConcatExpr(concat) => concat.exprs().for_each(|it| roots(&it, names)),
        _ => {}
    }
}

/// Whether `target` writes only variables in `locals`: a name, a part of
/// one, or a concatenation of such.
fn local(target: &Expr, locals: &FxHashSet<String>) -> bool {
    match target {
        Expr::NameRef(name) => name.name().is_some_and(|it| locals.contains(it.text())),
        Expr::IndexExpr(select) => select.base().is_some_and(|it| local(&it, locals)),
        Expr::FieldExpr(field) => field.expr().is_some_and(|it| local(&it, locals)),
        Expr::ConcatExpr(concat) => concat.exprs().all(|it| local(&it, locals)),
        _ => false,
    }
}

/// `disable name` stops the block it names, which reads plainly only when
/// that is a `begin` block around the statement: to stop what a `fork`
/// started, `disable fork` says so, and a block elsewhere or a task is
/// stopped from afar. A block that is a process's whole body is not named
/// either: a `begin` inside it is.
pub(crate) fn disable_statement(cx: &mut Cx) {
    for stmt in cx.nodes::<DisableStmt>() {
        let name = match stmt.expr() {
            Some(Expr::NameRef(name)) if stmt.fork_token().is_none() => name.name(),
            _ => None,
        };
        let Some(name) = name.filter(|it| it.kind() == IDENT) else {
            continue;
        };
        let around = stmt.syntax().ancestors().filter_map(Block::cast);
        let mut whole_process = false;
        let mut found = false;
        for block in around.filter(|block| block.open().is_some_and(|it| it.kind() == BEGIN_KW)) {
            let Some(label) = label(&block) else {
                continue;
            };
            let mut parent = block.syntax().parent();
            if let Some(labelled) = parent.clone().and_then(LabeledStmt::cast) {
                parent = labelled.syntax().parent();
            }
            if parent.is_some_and(|it| it.kind() == PROCEDURAL_BLOCK) {
                whole_process = true;
                break;
            }
            if label.text() == name.text() {
                found = true;
                break;
            }
        }
        if found {
            continue;
        }
        let range = Cx::range(stmt.syntax());
        let diagnostic = match whole_process {
            true => cx
                .diagnostic(
                    range,
                    format!("`disable {}` names a process's whole body", name.text()),
                )
                .note("label a `begin` block inside the process, and disable that"),
            false => cx
                .diagnostic(
                    range,
                    format!("`disable {}` names no `begin` block around it", name.text()),
                )
                .pointing("to stop what a `fork` started, use `disable fork`"),
        };
        cx.report(diagnostic);
    }
}

/// Where the keyword of each process stands, by its body.
fn processes(cx: &DesignCx) -> FxHashMap<StmtId, Span> {
    let members = cx.hir().scopes().flat_map(|(_, scope)| &scope.members);
    members
        .filter_map(|member| match member {
            Member::Process(process) => Some((process.body, process.span)),
            _ => None,
        })
        .collect()
}

/// A process that waits for a list of signals runs when one of them
/// changes, while the hardware it describes follows every signal it reads:
/// where the list leaves one out, a simulation shows an old value that the
/// hardware does not have.
pub(crate) fn incomplete_sensitivity(cx: &mut DesignCx) {
    if cx.hardware.unlisted.is_empty() {
        return;
    }
    let processes = processes(cx);
    let mut found: BTreeMap<StmtId, Vec<&Unlisted>> = BTreeMap::new();
    for unlisted in &cx.hardware.unlisted {
        found.entry(unlisted.process).or_default().push(unlisted);
    }
    for (process, unlisted) in found {
        let missed: Vec<String> = (unlisted.iter())
            .flat_map(|it| {
                let name = &cx.design().symbol(it.signal).name.text;
                parts(name, &it.ty, &it.bits)
            })
            .collect();
        let Some(what) = listed(&missed, "signals") else {
            continue;
        };
        let message = format!("{what} read but missing from the sensitivity list");
        let diagnostic = (cx.diagnostic(processes[&process], message))
            .pointing("list every signal it reads, or use `always_comb`")
            .note("simulation runs the process only when a signal in the list changes, while synthesis builds logic that follows every signal it reads");
        cx.report(diagnostic);
    }
}

/// A variable an `always_comb` or `always @*` assigns on some paths keeps
/// its value on a path that does not assign it: a latch, in the hardware of
/// what the tops build. One nothing reads is none, as a temporary declared
/// outside the process that reads it only where it has assigned it.
pub(crate) fn inferred_latch(cx: &mut DesignCx) {
    if cx.hardware.latches.is_empty() {
        return;
    }
    let processes = processes(cx);
    for latch in &cx.hardware.latches {
        let name = &cx.design().symbol(latch.variable).name.text;
        let Some(what) = described(name, &latch.ty, &latch.bits) else {
            continue;
        };
        let at = processes[&latch.process];
        let diagnostic = (cx.diagnostic(at, format!("{what} not assigned on every path")))
            .pointing("assign a value before the first branch, or on every path")
            .note("a combinational process keeps the old value of what it does not assign, which synthesis builds as a latch");
        cx.report(diagnostic);
    }
}

/// An `always_comb` does not wait for what it assigns itself, so one that
/// reads a variable before it assigns it reads what its last run left there,
/// while the hardware has one value of it, the new one.
pub(crate) fn read_before_write(cx: &mut DesignCx) {
    if cx.hardware.early.is_empty() {
        return;
    }
    let processes = processes(cx);
    for early in &cx.hardware.early {
        let name = &cx.design().symbol(early.variable).name.text;
        let Some(what) = described(name, &early.ty, &early.bits) else {
            continue;
        };
        let message = format!("{what} read before the `always_comb` assigns it");
        let process = processes[&early.process];
        let mut diagnostic = (cx.diagnostic(early.at.unwrap_or(process), message))
            .pointing("assign it before it is read")
            .note("an `always_comb` does not run again when a variable it assigns changes, so simulation reads the old value, while the hardware reads the new one");
        if early.at.is_some() {
            diagnostic = diagnostic.label(process, "in this process");
        }
        cx.report(diagnostic);
    }
}

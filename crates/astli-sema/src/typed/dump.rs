//! A typed body written out, a line for each member and statement, and for
//! each expression below them, indented under what holds it.

use std::fmt::Write;

use super::*;

impl TypedBody {
    /// Its frame's path, then each member, each expression as `text: type`
    /// with its own type where that differs, its value where it is a
    /// constant and the place a name resolves to, and each conversion with
    /// what it changes.
    pub fn dump(&self, walked: &Walked, built: &Built) -> String {
        let elaboration = walked.elaboration();
        let mut dump = Dump {
            typed: self,
            walked,
            elaboration,
            built,
            hir: &elaboration.design()[self.file],
            out: String::new(),
        };
        let frame = &built.frames()[self.frame];
        writeln!(dump.out, "{} (frame {})", frame.path, self.frame).unwrap();
        for member in &self.members {
            dump.member(member, 1);
        }
        dump.out
    }
}

struct Dump<'a> {
    typed: &'a TypedBody,
    walked: &'a Walked<'a>,
    elaboration: &'a Elaboration,
    built: &'a Built,
    hir: &'a Hir,
    out: String,
}

impl Dump<'_> {
    fn line(&mut self, depth: usize, text: impl std::fmt::Display) {
        writeln!(self.out, "{:width$}{text}", "", width = depth * 2).unwrap();
    }

    fn name(&self, symbol: SymbolId) -> &str {
        let file = self.typed.file;
        &(self.elaboration.design().symbol(SymbolRef { file, symbol }))
            .name
            .text
    }

    fn frame(&self, frame: Option<usize>) -> String {
        match frame {
            Some(frame) => format!("frame {frame}"),
            None => "no frame".to_string(),
        }
    }

    fn member(&mut self, member: &Member, depth: usize) {
        match member {
            Member::Data(data) if data.implicit => self.data("implicit", data, depth),
            Member::Data(data) => self.data("data", data, depth),
            Member::Parameter(parameter) => {
                let name = self.name(parameter.symbol);
                let line = match &self.hir[parameter.symbol].kind {
                    SymbolKind::Parameter(hir::Parameter { is_type: true, .. }) => {
                        format!("parameter type {name} = {}", self.ty(&parameter.ty))
                    }
                    _ => {
                        let ty = self.ty(&parameter.ty);
                        format!("parameter {name}: {ty} = {}", self.held(parameter.symbol))
                    }
                };
                self.line(depth, line);
                if let Some(default) = parameter.default {
                    self.expr(default, depth + 1);
                }
            }
            Member::Declare { symbol, ty, value } => {
                let mut line = format!("declare {}", self.name(*symbol));
                if let Some(ty) = ty {
                    write!(line, ": {}", self.ty(ty)).unwrap();
                }
                if let Some(value) = value {
                    write!(line, " = {}", self.value(value)).unwrap();
                } else if let SymbolKind::EnumMember { .. } = self.hir[*symbol].kind {
                    write!(line, " = {}", self.held(*symbol)).unwrap();
                }
                self.line(depth, line);
            }
            Member::Instance(instance) => {
                let design = self.elaboration.design();
                let line = format!(
                    "instance {}{} of {} ({})",
                    self.name(instance.symbol),
                    if instance.array { " (array)" } else { "" },
                    design.symbol(instance.definition).name.text,
                    self.frame(instance.frame)
                );
                self.line(depth, line);
                for (parameter, value) in &instance.overrides {
                    let name = &design[instance.definition.file][*parameter].name.text;
                    self.line(depth + 1, format!("override {name}"));
                    self.expr(*value, depth + 2);
                }
                for connection in &instance.connections {
                    let name = &design[instance.definition.file][connection.port].name.text;
                    let direction = (connection.direction)
                        .and_then(|it| it.keyword_text())
                        .map(|it| format!("{it} "))
                        .unwrap_or_default();
                    let line = format!("port {direction}{name}: {}", self.ty(&connection.ty));
                    match &connection.value {
                        Connected::Nothing => self.line(depth + 1, format!("{line} unconnected")),
                        Connected::Expr(value) => {
                            self.line(depth + 1, line);
                            self.expr(*value, depth + 2);
                        }
                        Connected::Wildcard { place, .. } => {
                            let place = self.place(place.as_ref());
                            self.line(depth + 1, format!("{line} by .* {place}"));
                        }
                    }
                }
            }
            Member::Leaf {
                symbol,
                overrides,
                connections,
            } => {
                self.line(depth, format!("leaf {}", self.name(*symbol)));
                for value in overrides {
                    self.line(depth + 1, "override");
                    self.expr(*value, depth + 2);
                }
                for connection in connections {
                    self.expr(*connection, depth + 1);
                }
            }
            Member::Added(added) => {
                // Written in the `bind`'s file, and read with a walk for it.
                let walked = self.elaboration.walk_in(added.body, added.file);
                let mut dump = Dump {
                    typed: added,
                    walked: &walked,
                    elaboration: self.elaboration,
                    built: self.built,
                    hir: &self.elaboration.design()[added.file],
                    out: String::new(),
                };
                self.line(depth, "added");
                for member in &added.members {
                    dump.member(member, depth + 1);
                }
                self.out.push_str(&dump.out);
            }
            Member::Assign(assigns) => {
                self.line(depth, "assign");
                for assign in assigns {
                    self.expr(*assign, depth + 1);
                }
            }
            Member::Process(process) => {
                let keyword = process.kind.keyword_text().unwrap_or("process");
                self.line(depth, keyword);
                self.stmt(process.body, depth + 1);
            }
            Member::Subroutine(subroutine) => {
                let mut line = format!("subroutine {}", self.name(subroutine.symbol));
                if let Some(returns) = &subroutine.returns {
                    write!(line, ": {}", self.ty(returns)).unwrap();
                }
                self.line(depth, line);
                for formal in &subroutine.formals {
                    let direction = formal.direction.keyword_text().unwrap_or("?");
                    let (name, ty) = (self.name(formal.symbol), self.ty(&formal.ty));
                    self.line(depth + 1, format!("formal {direction} {name}: {ty}"));
                    if let Some(default) = formal.default {
                        self.expr(default, depth + 2);
                    }
                }
                for local in &subroutine.locals {
                    self.data("local", local, depth + 1);
                }
                for stmt in &subroutine.body {
                    self.stmt(*stmt, depth + 1);
                }
            }
            Member::Class { symbol, members } => {
                self.line(depth, format!("class {}", self.name(*symbol)));
                for member in members {
                    self.member(member, depth + 1);
                }
            }
            Member::Constraint { symbol, body } => {
                self.line(depth, format!("constraint {}", self.name(*symbol)));
                if let Some(body) = body {
                    self.stmt(*body, depth + 1);
                }
            }
            Member::Block(block) => {
                let line = format!("block {} ({})", block.name, self.frame(block.frame));
                self.line(depth, line);
            }
            Member::Undecided(scopes) => {
                self.line(depth, format!("undecided, {} arms", scopes.len()));
            }
            Member::Alias(nets) => {
                self.line(depth, "alias");
                for net in nets {
                    self.expr(*net, depth + 1);
                }
            }
            Member::DefaultDisable(expr) => {
                self.line(depth, "default disable iff");
                self.expr(*expr, depth + 1);
            }
            Member::DefaultClocking(expr) => {
                self.line(depth, "default clocking");
                self.expr(*expr, depth + 1);
            }
            Member::ElaborationTask(expr) => {
                self.line(depth, "elaboration task");
                self.expr(*expr, depth + 1);
            }
            Member::Opaque(opaque) => {
                self.line(depth, format!("opaque {}", self.hir[*opaque].construct));
            }
        }
    }

    fn data(&mut self, what: &str, data: &Data, depth: usize) {
        self.line(
            depth,
            format!("{what} {}: {}", self.name(data.symbol), self.ty(&data.ty)),
        );
        if let Some(delay) = &data.delay {
            self.timing(delay, depth + 1);
        }
        if let Some(init) = data.init {
            self.expr(init, depth + 1);
        }
    }

    fn stmt(&mut self, id: StmtId, depth: usize) {
        let branch = |dump: &mut Self, what: &str, stmt: Option<StmtId>| {
            if let Some(stmt) = stmt {
                dump.line(depth + 1, what);
                dump.stmt(stmt, depth + 2);
            }
        };
        match &self.typed[id].kind {
            StmtKind::Empty => self.line(depth, ";"),
            StmtKind::Expr(expr) => self.expr(*expr, depth),
            StmtKind::Constraint { keyword, exprs } => {
                self.line(depth, keyword.keyword_text().unwrap_or("constraint"));
                for expr in exprs {
                    self.expr(*expr, depth + 1);
                }
            }
            StmtKind::Block {
                join,
                locals,
                stmts,
            } => {
                let keyword = match join {
                    Some(join) => format!("fork … {}", join.keyword_text().unwrap_or("join")),
                    None => "begin".to_string(),
                };
                self.line(depth, keyword);
                for local in locals {
                    self.data("local", local, depth + 1);
                }
                for stmt in stmts {
                    self.stmt(*stmt, depth + 1);
                }
            }
            StmtKind::If {
                locals,
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                self.line(depth, "if");
                for local in locals {
                    self.data("local", local, depth + 1);
                }
                self.expr(*condition, depth + 1);
                branch(self, "then", *then_branch);
                branch(self, "else", *else_branch);
            }
            StmtKind::Case {
                keyword,
                selector,
                items,
                ..
            } => {
                self.line(depth, keyword.keyword_text().unwrap_or("case"));
                if let Some(selector) = selector {
                    self.expr(*selector, depth + 1);
                }
                for item in items {
                    match item.labels.is_empty() {
                        true => self.line(depth + 1, "default"),
                        false => {
                            self.line(depth + 1, "item");
                            for local in &item.locals {
                                self.data("local", local, depth + 2);
                            }
                            for label in &item.labels {
                                self.expr(*label, depth + 2);
                            }
                        }
                    }
                    if let Some(body) = item.body {
                        self.stmt(body, depth + 2);
                    }
                }
            }
            StmtKind::For {
                locals,
                init,
                condition,
                step,
                body,
            } => {
                self.line(depth, "for");
                for local in locals {
                    self.data("local", local, depth + 1);
                }
                for expr in init.iter().chain(condition).chain(step) {
                    self.expr(*expr, depth + 1);
                }
                branch(self, "do", *body);
            }
            StmtKind::Foreach {
                array,
                locals,
                body,
            } => {
                self.line(depth, "foreach");
                self.expr(*array, depth + 1);
                for local in locals {
                    self.data("local", local, depth + 1);
                }
                branch(self, "do", *body);
            }
            StmtKind::Loop {
                keyword,
                condition,
                body,
            } => {
                self.line(depth, keyword.keyword_text().unwrap_or("loop"));
                if let Some(condition) = condition {
                    self.expr(*condition, depth + 1);
                }
                branch(self, "do", *body);
            }
            StmtKind::Timed { timing, body } => {
                self.timing(timing, depth);
                branch(self, "then", *body);
            }
            StmtKind::Wait { condition, body } => {
                self.line(depth, "wait");
                if let Some(condition) = condition {
                    self.expr(*condition, depth + 1);
                }
                branch(self, "then", *body);
            }
            StmtKind::Disable(name) => {
                self.line(depth, "disable");
                if let Some(name) = name {
                    self.expr(*name, depth + 1);
                }
            }
            StmtKind::Return(value) => {
                self.line(depth, "return");
                if let Some(value) = value {
                    self.expr(*value, depth + 1);
                }
            }
            StmtKind::Break => self.line(depth, "break"),
            StmtKind::Continue => self.line(depth, "continue"),
            StmtKind::Trigger(event) => {
                self.line(depth, "->");
                self.expr(*event, depth + 1);
            }
            StmtKind::ProceduralAssign { keyword, expr } => {
                self.line(depth, keyword.keyword_text().unwrap_or("assign"));
                self.expr(*expr, depth + 1);
            }
            StmtKind::Assertion {
                keyword,
                condition,
                pass,
                fail,
            } => {
                self.line(depth, keyword.keyword_text().unwrap_or("assert"));
                self.expr(*condition, depth + 1);
                branch(self, "pass", *pass);
                branch(self, "fail", *fail);
            }
            StmtKind::ConcurrentAssertion {
                keyword,
                clock,
                disable,
                property,
                pass,
                fail,
            } => {
                let text = self.hir.expr_text(property.hir);
                let keyword = keyword.keyword_text().unwrap_or("assert");
                self.line(depth, format!("{keyword} property {text}"));
                if let Some(clock) = clock {
                    self.timing(clock, depth + 1);
                }
                if let Some(disable) = disable {
                    self.line(depth + 1, "disable iff");
                    self.expr(*disable, depth + 2);
                }
                self.property(property, depth + 1);
                branch(self, "pass", *pass);
                branch(self, "fail", *fail);
            }
            StmtKind::Opaque(opaque) => {
                self.line(depth, format!("opaque {}", self.hir[*opaque].construct));
            }
        }
    }

    fn property(&mut self, property: &Property, depth: usize) {
        let part = |dump: &mut Self, label: &str, part: &Property| {
            dump.line(depth + 1, label);
            dump.property(part, depth + 2);
        };
        match &property.kind {
            PropertyKind::Expr(expr) => self.expr(*expr, depth),
            PropertyKind::Implication {
                overlapped,
                antecedent,
                consequent,
            } => {
                self.line(depth, if *overlapped { "|->" } else { "|=>" });
                part(self, "antecedent", antecedent);
                part(self, "consequent", consequent);
            }
            PropertyKind::Delay { lhs, cycles, rhs } => {
                let high = cycles.high.map_or("$".to_string(), |it| it.to_string());
                self.line(depth, format!("##[{}:{high}]", cycles.low));
                if let Some(lhs) = lhs {
                    part(self, "before", lhs);
                }
                part(self, "after", rhs);
            }
            PropertyKind::And(lhs, rhs) | PropertyKind::Or(lhs, rhs) => {
                let op = if matches!(property.kind, PropertyKind::And(..)) {
                    "and"
                } else {
                    "or"
                };
                self.line(depth, op);
                self.property(lhs, depth + 1);
                self.property(rhs, depth + 1);
            }
            PropertyKind::Not(operand) => {
                self.line(depth, "not");
                self.property(operand, depth + 1);
            }
            PropertyKind::Clocked { clock, property } => {
                self.line(depth, "clocked");
                self.timing(clock, depth + 1);
                self.property(property, depth + 1);
            }
            PropertyKind::Unsupported => {
                let text = self.hir.expr_text(property.hir);
                self.line(depth, format!("unsupported {text}"));
            }
        }
    }

    fn timing(&mut self, timing: &Timing, depth: usize) {
        match timing {
            Timing::Delay(_, values) => {
                self.line(depth, "#");
                for value in values {
                    self.expr(*value, depth + 1);
                }
            }
            Timing::Events(events) => {
                self.line(depth, "@");
                self.events(events, depth + 1);
            }
            Timing::Star => self.line(depth, "@*"),
            Timing::Repeat(count, events) => {
                self.line(depth, "repeat");
                self.expr(*count, depth + 1);
                self.line(depth, "@");
                self.events(events, depth + 1);
            }
        }
    }

    fn events(&mut self, events: &[Event], depth: usize) {
        for event in events {
            if let Some(edge) = event.edge.and_then(|it| it.keyword_text()) {
                self.line(depth, edge);
            }
            self.expr(event.expr, depth);
            if let Some(iff) = event.iff {
                self.line(depth, "iff");
                self.expr(iff, depth + 1);
            }
        }
    }

    fn expr(&mut self, id: ExprId, depth: usize) {
        let typed = self.typed;
        let expr = &typed[id];
        let mut line = match &expr.kind {
            ExprKind::Convert { change, how, .. } => {
                let mut changes = Vec::new();
                for (changed, what) in [
                    (change.width, "width"),
                    (change.sign, "sign"),
                    (change.states, "states"),
                    (change.ty, "type"),
                ] {
                    if changed {
                        changes.push(what);
                    }
                }
                let verb = match how {
                    How::Operand => "convert",
                    How::Given => "give",
                    How::Stream => "give stream",
                    How::Unpacked => "unpack",
                };
                // Between packed types, the same bits read as another.
                if changes.is_empty() {
                    changes.push("shape");
                }
                format!("{verb} {} to {}", changes.join(", "), self.ty(&expr.ty))
            }
            _ => {
                let mut line = format!("{}: {}", self.hir.expr_text(expr.hir), self.ty(&expr.ty));
                if expr.own != expr.ty {
                    write!(line, ", own {}", self.ty(&expr.own)).unwrap();
                }
                line
            }
        };
        if let Some(value) = typed.value(self.walked, id) {
            write!(line, " = {}", self.value(&value)).unwrap();
        }
        match &expr.kind {
            ExprKind::Name(_) => {
                let place = typed.place(self.walked, self.built, id);
                write!(line, " at {}", self.place(place.as_ref())).unwrap();
            }
            ExprKind::Call { args, .. } => {
                match typed.sampled(self.walked, id) {
                    Some(Ok(sampled)) => {
                        let gate = if sampled.gate.is_some() {
                            ", gated"
                        } else {
                            ""
                        };
                        let (function, cycles) = (sampled.function, sampled.cycles);
                        write!(line, ", sampled {function:?} by {cycles}{gate}").unwrap();
                    }
                    Some(Err(unread)) => write!(line, ", sampled, not read: {unread:?}").unwrap(),
                    None => {}
                }
                let formals: Vec<&str> = (args.iter())
                    .filter_map(|arg| arg.formal)
                    .map(|formal| &*self.elaboration.design().symbol(formal).name.text)
                    .collect();
                if !formals.is_empty() {
                    write!(line, " to {}", formals.join(", ")).unwrap();
                }
            }
            _ => {}
        }
        self.line(depth, line);
        let mut operands = Vec::new();
        typed.operands(id, |operand| operands.push(operand));
        // Its operands' lines follow, so these go first.
        match &expr.kind {
            ExprKind::Assign {
                timing: Some(timing),
                ..
            } => self.timing(timing, depth + 1),
            ExprKind::Conditional { locals, .. } => {
                for local in locals {
                    self.data("local", local, depth + 1);
                }
            }
            _ => {}
        }
        for operand in operands {
            self.expr(operand, depth + 1);
        }
        if let ExprKind::Constrained { constraints, .. } = expr.kind {
            self.stmt(constraints, depth + 1);
        }
    }

    fn place(&self, place: Option<&Place>) -> String {
        let design = self.elaboration.design();
        match place {
            Some(Place::Frame { frame, symbol }) => {
                let path = &self.built.frames()[*frame].path;
                format!("{path}.{}", design.symbol(*symbol).name.text)
            }
            Some(Place::Shared { symbol, .. }) => {
                let declared = design.symbol(*symbol);
                let scope = &design[symbol.file][declared.scope];
                match scope.owner {
                    Some(owner) => format!(
                        "{}::{}",
                        design[symbol.file][owner].name.text, declared.name.text
                    ),
                    None => format!("$unit::{}", declared.name.text),
                }
            }
            None => "nowhere".to_string(),
        }
    }

    /// The value of the frame's `symbol`, a parameter or an enum's member.
    fn held(&self, symbol: SymbolId) -> String {
        self.value(&self.elaboration.value(self.typed.body, symbol))
    }

    fn value(&self, value: &Value) -> String {
        match value.reason() {
            Some(reason) => self.unknown(reason),
            None => value.to_string(),
        }
    }

    fn ty(&self, ty: &Ty) -> String {
        match ty.reason() {
            Some(reason) => self.unknown(reason),
            None => ty.to_string(),
        }
    }

    fn unknown(&self, reason: Reason) -> String {
        let design = self.elaboration.design();
        let why = match reason {
            Reason::Opaque(file, opaque) => format!("opaque {}", design[file][opaque].construct),
            Reason::Unmodelled(construct) => format!("not modelled: {construct}"),
            Reason::Twice(package) => {
                format!("declared twice: {}", design.symbol(package).name.text)
            }
            reason => format!("{reason:?}").to_lowercase(),
        };
        format!("unknown ({why})")
    }
}

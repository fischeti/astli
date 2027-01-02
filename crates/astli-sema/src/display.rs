//! The HIR written out, a line per member or statement and expressions as
//! SystemVerilog with every operation parenthesised.

use std::fmt::{self, Display, Write};

use astli_syntax::SyntaxKind::{self, *};

use crate::hir::*;

impl Display for Hir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut printer = Printer {
            hir: self,
            out: String::new(),
            depth: 0,
            qualifiers: String::new(),
        };
        printer.members(self.root());
        f.write_str(&printer.out)
    }
}

impl Hir {
    /// `expr` written out as [`Display`] writes it, every operation
    /// parenthesised.
    pub(crate) fn expr_text(&self, expr: ExprId) -> String {
        let printer = Printer {
            hir: self,
            out: String::new(),
            depth: 0,
            qualifiers: String::new(),
        };
        printer.expr(expr)
    }
}

struct Printer<'a> {
    hir: &'a Hir,
    out: String,
    depth: usize,
    /// The qualifiers of the member whose line is next.
    qualifiers: String,
}

impl Printer<'_> {
    fn line(&mut self, text: impl Display) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        let qualifiers = std::mem::take(&mut self.qualifiers);
        writeln!(self.out, "{qualifiers}{text}").unwrap();
    }

    fn nested(&mut self, body: impl FnOnce(&mut Self)) {
        self.depth += 1;
        body(self);
        self.depth -= 1;
    }

    fn members(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for member in &hir[scope].members {
            self.member(member);
        }
    }

    /// The attributes written on `on`, a line before it.
    fn attributes(&mut self, on: Attributed) {
        let hir = self.hir;
        let attributes = hir.attributes(on);
        if attributes.is_empty() {
            return;
        }
        let attributes = attributes.iter().map(|it| match it.value {
            Some(value) => format!("{} = {}", it.name.text, self.expr(value)),
            None => it.name.text.to_string(),
        });
        self.line(format_args!("(* {} *)", list(attributes)));
    }

    /// A scope a generate construct holds, headed by its label.
    fn generate(&mut self, scope: ScopeId) {
        if self.hir[scope].kind == ScopeKind::Nested {
            return self.nested(|printer| printer.members(scope));
        }
        self.nested(|printer| {
            printer.line(format_args!("generate{}", printer.label(scope)));
            printer.nested(|printer| printer.members(scope));
        });
    }

    fn label(&self, scope: ScopeId) -> String {
        match self.hir[scope].owner {
            Some(owner) => format!(" : {}", self.hir[owner].name.text),
            None => String::new(),
        }
    }

    fn member(&mut self, member: &Member) {
        match member {
            Member::Declare(symbol) => self.symbol(*symbol),
            Member::Import(import) => {
                let keyword = if import.export { "export" } else { "import" };
                let item = import.item.as_ref().map_or("*", |item| &item.text);
                self.line(format_args!("{keyword} {}::{item}", import.package.text));
            }
            Member::Assign(assignments) => {
                let assignments = list(assignments.iter().map(|&it| self.expr(it)));
                self.line(format_args!("assign {assignments}"));
            }
            // An assertion is written as the statement it is.
            Member::Process(process) => match self.hir[process.body].kind {
                StmtKind::ConcurrentAssertion { .. } => self.stmt(process.body),
                _ => {
                    self.attributes(Attributed::Process(process.body));
                    self.line(spelling(process.kind));
                    self.nested(|printer| printer.stmt(process.body));
                }
            },
            Member::GenerateIf(arms) => {
                for (i, arm) in arms.iter().enumerate() {
                    let head = match (i, arm.conditions.first()) {
                        (0, Some(&condition)) => format!("if ({})", self.expr(condition)),
                        (_, Some(&condition)) => format!("else if ({})", self.expr(condition)),
                        (_, None) => "else".to_string(),
                    };
                    self.line(head);
                    self.generate(arm.body);
                }
            }
            Member::GenerateCase { selector, arms } => {
                self.line(format_args!("case ({})", self.expr(*selector)));
                self.nested(|printer| {
                    for arm in arms {
                        let labels = match arm.conditions.as_slice() {
                            [] => "default".to_string(),
                            labels => list(labels.iter().map(|&it| printer.expr(it))),
                        };
                        printer.line(format_args!("{labels}:"));
                        printer.generate(arm.body);
                    }
                });
            }
            Member::GenerateFor { header, body } => {
                self.line(format_args!("for ({})", self.for_header(header)));
                self.generate(*body);
            }
            Member::Generate(scope) => {
                self.line(format_args!("generate{}", self.label(*scope)));
                self.nested(|printer| printer.members(*scope));
            }
            Member::Bind(bind) => {
                let bind = &self.hir[*bind];
                let target = bind.target.as_ref().map_or("a path", |it| &it.text);
                let chosen = match bind.chosen {
                    false => String::new(),
                    true => {
                        let paths = list(bind.paths.iter().map(|&it| self.expr(it)));
                        format!(": {paths}")
                    }
                };
                self.line(format_args!("bind into {target}{chosen}"));
                self.nested(|printer| {
                    for &instance in &bind.instances {
                        printer.symbol(instance);
                    }
                });
            }
            Member::Defparam(assignments) => {
                let assignments = list(assignments.iter().map(|&it| self.expr(it)));
                self.line(format_args!("defparam {assignments}"));
            }
            Member::Alias(nets) => {
                let nets: Vec<String> = nets.iter().map(|&it| self.expr(it)).collect();
                self.line(format_args!("alias {}", nets.join(" = ")));
            }
            Member::DefaultDisable(condition) => {
                self.line(format_args!(
                    "default disable iff {}",
                    self.expr(*condition)
                ));
            }
            Member::DefaultClocking(clocking) => {
                self.line(format_args!("default clocking {}", self.expr(*clocking)));
            }
            Member::ElaborationTask(call) => self.line(self.expr(*call)),
            Member::Opaque(opaque) => self.line(opaque_text(self.hir, opaque)),
        }
    }

    fn symbol(&mut self, id: SymbolId) {
        let hir = self.hir;
        self.attributes(Attributed::Symbol(id));
        let symbol = &hir[id];
        let name = &symbol.name.text;
        let class = hir[symbol.scope].owner.map(|owner| &hir[owner].kind);
        if let Some(SymbolKind::Class(class)) = class {
            let written = class.qualifiers.iter().filter(|(member, _)| *member == id);
            self.qualifiers = written
                .map(|(_, it)| format!("{} ", spelling(*it)))
                .collect();
        }
        match &symbol.kind {
            SymbolKind::Definition {
                keyword: kw,
                scope,
                implicit_nets,
                prototype,
                ..
            } => {
                let none = if *implicit_nets {
                    ""
                } else {
                    " (no implicit nets)"
                };
                let prototype = if *prototype { "extern " } else { "" };
                self.line(format_args!("{prototype}{} {name}{none}", spelling(*kw)));
                self.nested(|printer| printer.members(*scope));
            }
            SymbolKind::Class(class) => {
                let extends = match &class.extends {
                    Some((base, args)) if args.is_empty() => format!(" extends {}", self.ty(base)),
                    Some((base, args)) => {
                        format!(" extends {}({})", self.ty(base), self.args(args))
                    }
                    None => String::new(),
                };
                let implements = match class.implements.is_empty() {
                    true => String::new(),
                    false => {
                        let types = class.implements.iter().map(|ty| self.ty(ty));
                        format!(" implements {}", list(types))
                    }
                };
                let qualifier =
                    (class.qualifier).map_or_else(String::new, |it| format!("{} ", spelling(it)));
                self.line(format_args!("{qualifier}class {name}{extends}{implements}"));
                self.nested(|printer| printer.members(class.scope));
            }
            SymbolKind::Constraint(body) => {
                self.line(format_args!("constraint {name}"));
                if let Some(body) = body {
                    self.nested(|printer| printer.stmt(*body));
                }
            }
            SymbolKind::Port(port) => {
                let direction = port.direction.map_or("?", spelling);
                let net = port
                    .keyword
                    .map(|kw| format!("{} ", spelling(kw)))
                    .unwrap_or_default();
                let default = self.init(port.default);
                self.line(format_args!(
                    "port {direction} {net}{name}: {}{default}",
                    self.ty(&port.ty)
                ));
            }
            SymbolKind::Parameter(parameter) => {
                let kw = if parameter.is_local() {
                    "localparam"
                } else {
                    "parameter"
                };
                let ty = match parameter.is_type {
                    true => "type ".to_string(),
                    false => String::new(),
                };
                let value = self.init(parameter.value);
                self.line(format_args!(
                    "{kw} {ty}{name}: {}{value}",
                    self.ty(&parameter.ty)
                ));
            }
            SymbolKind::Net(data) => {
                let delay = match &data.delay {
                    Some(delay) => format!(" {}", self.timing(delay)),
                    None => String::new(),
                };
                let init = self.init(data.init);
                self.line(format_args!(
                    "net {name}: {}{delay}{init}",
                    self.ty(&data.ty)
                ));
            }
            SymbolKind::Variable(data) => {
                let init = self.init(data.init);
                let lifetime = match data.lifetime {
                    Some(lifetime) => format!("{} ", spelling(lifetime)),
                    None => String::new(),
                };
                let ty = self.ty(&data.ty);
                self.line(format_args!("{lifetime}var {name}: {ty}{init}"));
            }
            SymbolKind::Genvar(init) => {
                let init = self.init(*init);
                self.line(format_args!("genvar {name}{init}"));
            }
            SymbolKind::Typedef(ty) => self.line(format_args!("typedef {name}: {}", self.ty(ty))),
            SymbolKind::Forward => self.line(format_args!("typedef {name}")),
            SymbolKind::EnumMember { value, .. } => {
                let value = self.init(*value);
                self.line(format_args!("enum member {name}{value}"));
            }
            SymbolKind::Subroutine {
                keyword: kw,
                scope,
                returns,
                body,
                ..
            } => {
                let returns = match returns {
                    Some(ty) => format!(": {}", self.ty(ty)),
                    None => String::new(),
                };
                self.line(format_args!("{} {name}{returns}", spelling(*kw)));
                self.nested(|printer| {
                    printer.members(*scope);
                    for &stmt in body {
                        printer.stmt(stmt);
                    }
                });
            }
            SymbolKind::Property {
                keyword: kw,
                scope,
                spec,
                ..
            } => {
                self.line(format_args!("{} {name}", spelling(*kw)));
                self.nested(|printer| {
                    printer.members(*scope);
                    printer.line(printer.spec(spec));
                });
            }
            SymbolKind::Let { scope, expr, .. } => {
                self.line(format_args!("let {name} = {}", self.expr(*expr)));
                self.nested(|printer| printer.members(*scope));
            }
            SymbolKind::Modport(items) => {
                let items = items.iter().map(|item| {
                    let value = self.expr(item.value);
                    match value == *item.name.text {
                        true => format!("{} {value}", spelling(item.direction)),
                        false => {
                            format!("{} .{}({value})", spelling(item.direction), item.name.text)
                        }
                    }
                });
                self.line(format_args!("modport {name} ({})", list(items)));
            }
            SymbolKind::Clocking(clocking) => {
                let qualifier = clocking
                    .qualifier
                    .map(|it| format!("{} ", spelling(it)))
                    .unwrap_or_default();
                let name = match &**name {
                    "" => "(unnamed)",
                    name => name,
                };
                let event = self.timing(&clocking.event);
                self.line(format_args!("{qualifier}clocking {name} {event}"));
                self.nested(|printer| {
                    for skew in &clocking.skews {
                        printer.line(format_args!("skew {}", printer.timing(skew)));
                    }
                    for signal in &clocking.signals {
                        let value = printer.expr(signal.signal);
                        let direction = spelling(signal.direction);
                        match value == *signal.name.text {
                            true => printer.line(format_args!("{direction} {value}")),
                            false => printer
                                .line(format_args!("{direction} {} = {value}", signal.name.text)),
                        }
                    }
                    printer.members(clocking.scope);
                });
            }
            SymbolKind::Covergroup(covergroup) => {
                let event = match &covergroup.event {
                    Some(event) => format!(" {}", self.timing(event)),
                    None => String::new(),
                };
                self.line(format_args!("covergroup {name}{event}"));
                self.nested(|printer| {
                    printer.members(covergroup.scope);
                    printer.options(&covergroup.options);
                    printer.members(covergroup.points);
                });
            }
            SymbolKind::Coverpoint(point) => {
                let ty = match &point.ty {
                    Some(ty) => format!(" {}", self.ty(ty)),
                    None => String::new(),
                };
                let name = match &**name {
                    "" => "(unnamed)",
                    name => name,
                };
                let exprs = list(point.exprs.iter().map(|&expr| self.expr(expr)));
                let iff = match point.iff {
                    Some(iff) => format!(" iff {}", self.expr(iff)),
                    None => String::new(),
                };
                let kw = spelling(point.keyword);
                self.line(format_args!("{kw}{ty} {name}: {exprs}{iff}"));
                self.nested(|printer| {
                    for bins in &point.bins {
                        let values = list(bins.values.iter().map(|&value| printer.expr(value)));
                        let with = match &bins.with {
                            Some(with) => format!(" {}", printer.with(with)),
                            None => String::new(),
                        };
                        let iff = match bins.iff {
                            Some(iff) => format!(" iff {}", printer.expr(iff)),
                            None => String::new(),
                        };
                        let values = match values.as_str() {
                            "" => String::new(),
                            values => format!(" = {values}"),
                        };
                        printer.line(format_args!(
                            "{} {}{values}{with}{iff}",
                            spelling(bins.keyword),
                            bins.name.text
                        ));
                    }
                    printer.options(&point.options);
                });
            }
            SymbolKind::Iterator(_) => self.line(format_args!("iterator {name}")),
            SymbolKind::Instance(instance) => {
                let parameters = match instance.parameters.as_slice() {
                    [] => String::new(),
                    args => format!(" #({})", self.args(args)),
                };
                let delay = match &instance.delay {
                    Some(delay) => format!(" {}", self.timing(delay)),
                    None => String::new(),
                };
                let dims = self.dims(&instance.dims);
                let connections = self.args(&instance.connections);
                let definition = &instance.definition.text;
                let name = match &**name {
                    "" => "(unnamed)",
                    name => name,
                };
                self.line(format_args!(
                    "instance {name}{dims}: {definition}{parameters}{delay} ({connections})"
                ));
            }
            // Written where the block is.
            SymbolKind::Block(_) => {}
            SymbolKind::Label(_) => self.line(format_args!("label {name}")),
            SymbolKind::Other(body) => {
                self.line(format_args!("other {name} {}", opaque_text(self.hir, body)))
            }
        }
    }

    fn init(&self, value: Option<ExprId>) -> String {
        match value {
            Some(value) => format!(" = {}", self.expr(value)),
            None => String::new(),
        }
    }

    fn for_header(&self, header: &For) -> String {
        let mut init = Vec::new();
        for member in &self.hir[header.scope].members {
            let Member::Declare(symbol) = member else {
                continue;
            };
            let symbol = &self.hir[*symbol];
            let (keyword, value) = match &symbol.kind {
                SymbolKind::Genvar(value) => ("genvar".to_string(), *value),
                SymbolKind::Variable(data) => (self.ty(&data.ty), data.init),
                _ => continue,
            };
            init.push(format!(
                "{keyword} {}{}",
                symbol.name.text,
                self.init(value)
            ));
        }
        init.extend(header.init.iter().map(|&it| self.expr(it)));
        let condition = header.condition.map(|it| self.expr(it)).unwrap_or_default();
        let step = list(header.step.iter().map(|&it| self.expr(it)));
        format!("{}; {condition}; {step}", init.join(", "))
    }

    fn stmt(&mut self, id: StmtId) {
        let hir = self.hir;
        self.attributes(Attributed::Stmt(id));
        match &hir[id].kind {
            StmtKind::Empty => self.line(";"),
            StmtKind::Constraint { .. } => self.line(self.constraint(id)),
            StmtKind::Expr(expr) => self.line(self.expr(*expr)),
            StmtKind::Block { scope, join, stmts } => {
                let open = if join.is_some() { "fork" } else { "begin" };
                self.line(format_args!("{open}{}", self.label(*scope)));
                self.nested(|printer| {
                    printer.members(*scope);
                    for &stmt in stmts {
                        printer.stmt(stmt);
                    }
                });
                if let Some(join) = join {
                    self.line(spelling(*join));
                }
            }
            StmtKind::If {
                qualifier,
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let qualifier = match qualifier {
                    Some(qualifier) => format!("{} ", spelling(*qualifier)),
                    None => String::new(),
                };
                self.line(format_args!("{qualifier}if ({})", self.expr(*condition)));
                self.branch(*then_branch);
                if let Some(else_branch) = else_branch {
                    self.line("else");
                    self.branch(Some(*else_branch));
                }
            }
            StmtKind::Case {
                qualifier,
                keyword: kw,
                inside,
                matches,
                selector,
                items,
            } => {
                let qualifier = match qualifier {
                    Some(qualifier) => format!("{} ", spelling(*qualifier)),
                    None => String::new(),
                };
                let selector = match selector {
                    Some(selector) => format!(" ({})", self.expr(*selector)),
                    None => String::new(),
                };
                let inside = if *inside { " inside" } else { "" };
                let matches = if *matches { " matches" } else { "" };
                self.line(format_args!(
                    "{qualifier}{}{selector}{inside}{matches}",
                    spelling(*kw)
                ));
                self.nested(|printer| {
                    for item in items {
                        let labels = match item.labels.as_slice() {
                            [] => "default".to_string(),
                            labels => list(labels.iter().map(|&it| printer.expr(it))),
                        };
                        printer.line(format_args!("{labels}:"));
                        printer.branch(item.body);
                    }
                });
            }
            StmtKind::For { header, body } => {
                self.line(format_args!("for ({})", self.for_header(header)));
                self.branch(*body);
            }
            StmtKind::Foreach { scope, array, body } => {
                // A position left empty stays empty: `a[i, , k]`.
                let mut positions: Vec<String> = Vec::new();
                for member in &self.hir[*scope].members {
                    let Member::Declare(symbol) = member else {
                        continue;
                    };
                    let symbol = &self.hir[*symbol];
                    if let SymbolKind::Variable(Data {
                        ty:
                            Type {
                                kind: TypeKind::Index { dim, .. },
                                ..
                            },
                        ..
                    }) = &symbol.kind
                    {
                        positions.resize(*dim, String::new());
                    }
                    positions.push(symbol.name.text.to_string());
                }
                let variables = positions.join(", ");
                self.line(format_args!("foreach ({}[{variables}])", self.expr(*array)));
                self.branch(*body);
            }
            StmtKind::Loop {
                keyword: kw,
                condition,
                body,
            } => {
                let condition = match condition {
                    Some(condition) => format!(" ({})", self.expr(*condition)),
                    None => String::new(),
                };
                let kw = if *kw == DO_KW {
                    "do while"
                } else {
                    spelling(*kw)
                };
                self.line(format_args!("{kw}{condition}"));
                self.branch(*body);
            }
            StmtKind::Timed { timing, body } => {
                self.line(self.timing(timing));
                self.branch(*body);
            }
            StmtKind::Wait { condition, body } => match condition {
                Some(condition) => {
                    self.line(format_args!("wait ({})", self.expr(*condition)));
                    self.branch(*body);
                }
                None => self.line("wait fork"),
            },
            StmtKind::Disable(target) => match target {
                Some(target) => self.line(format_args!("disable {}", self.expr(*target))),
                None => self.line("disable fork"),
            },
            StmtKind::Return(value) => match value {
                Some(value) => self.line(format_args!("return {}", self.expr(*value))),
                None => self.line("return"),
            },
            StmtKind::Break => self.line("break"),
            StmtKind::Continue => self.line("continue"),
            StmtKind::Trigger(event) => self.line(format_args!("-> {}", self.expr(*event))),
            StmtKind::ProceduralAssign { keyword: kw, expr } => {
                self.line(format_args!("{} {}", spelling(*kw), self.expr(*expr)));
            }
            StmtKind::Assertion {
                keyword: kw,
                condition,
                pass,
                fail,
            } => {
                self.line(format_args!(
                    "{} ({})",
                    spelling(*kw),
                    self.expr(*condition)
                ));
                self.branch(*pass);
                if let Some(fail) = fail {
                    self.line("else");
                    self.branch(Some(*fail));
                }
            }
            StmtKind::ConcurrentAssertion {
                keyword: kw,
                spec,
                pass,
                fail,
            } => {
                self.line(format_args!("{} ({})", spelling(*kw), self.spec(spec)));
                self.branch(*pass);
                if let Some(fail) = fail {
                    self.line("else");
                    self.branch(Some(*fail));
                }
            }
            StmtKind::Opaque(opaque) => self.line(opaque_text(self.hir, opaque)),
        }
    }

    fn branch(&mut self, stmt: Option<StmtId>) {
        self.nested(|printer| match stmt {
            Some(stmt) => printer.stmt(stmt),
            None => printer.line(";"),
        });
    }

    fn spec(&self, spec: &PropertySpec) -> String {
        let mut out = String::new();
        if let Some(clock) = &spec.clock {
            write!(out, "{} ", self.timing(clock)).unwrap();
        }
        if let Some(disable) = spec.disable {
            write!(out, "disable iff ({}) ", self.expr(disable)).unwrap();
        }
        out.push_str(&self.expr(spec.property));
        out
    }

    fn property(&self, property: &Property) -> String {
        let expr = |id: &ExprId| self.expr(*id);
        let bounds = |bounds: &Option<Bounds>| match bounds {
            Some(Bounds {
                low,
                high: Some(high),
            }) => format!("{}:{}", expr(low), expr(high)),
            Some(Bounds { low, high: None }) => expr(low),
            None => String::new(),
        };
        match property {
            Property::Binary { op, lhs, rhs } => {
                format!("({} {} {})", expr(lhs), spelling(*op), expr(rhs))
            }
            Property::Unary {
                op,
                bounds: range,
                condition,
                operand,
            } => {
                let range = match range {
                    Some(_) => format!(" [{}]", bounds(range)),
                    None => String::new(),
                };
                let condition = condition
                    .map(|condition| format!(" ({})", expr(&condition)))
                    .unwrap_or_default();
                format!("({}{range}{condition} {})", spelling(*op), expr(operand))
            }
            Property::Delay {
                lhs,
                op,
                bounds: range,
                rhs,
            } => {
                let lhs = lhs
                    .map(|lhs| format!("{} ", expr(&lhs)))
                    .unwrap_or_default();
                let cycles = match (op, range) {
                    (Some(op), _) => format!("[{}]", spelling(*op)),
                    (None, Some(Bounds { high: Some(_), .. })) => format!("[{}]", bounds(range)),
                    (None, _) => bounds(range),
                };
                format!("({lhs}##{cycles} {})", expr(rhs))
            }
            Property::Repetition {
                op,
                operand,
                bounds: range,
            } => format!("({} [{}{}])", expr(operand), spelling(*op), bounds(range)),
            Property::Match { sequence, items } => {
                format!("({}, {})", expr(sequence), list(items.iter().map(expr)))
            }
            Property::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let else_branch = else_branch
                    .map(|it| format!(" else {}", expr(&it)))
                    .unwrap_or_default();
                format!(
                    "(if ({}) {}{else_branch})",
                    expr(condition),
                    expr(then_branch)
                )
            }
            Property::Case { selector, arms } => {
                let arms = arms.iter().map(|arm| {
                    let labels = match &arm.labels[..] {
                        [] => "default".to_string(),
                        labels => list(labels.iter().map(expr)),
                    };
                    format!(" {labels}: {};", expr(&arm.property))
                });
                format!(
                    "(case ({}){} endcase)",
                    expr(selector),
                    arms.collect::<String>()
                )
            }
            Property::Clocked { clock, property } => {
                format!("({} {})", self.timing(clock), expr(property))
            }
        }
    }

    fn timing(&self, timing: &Timing) -> String {
        match timing {
            Timing::Delay(op, values) => match &values[..] {
                [value] => format!("{}{}", spelling(*op), self.expr(*value)),
                values => {
                    let values: Vec<String> = values.iter().map(|it| self.expr(*it)).collect();
                    format!("{}({})", spelling(*op), values.join(", "))
                }
            },
            Timing::Events(events) => format!("@({})", self.events(events)),
            Timing::Star => "@*".to_string(),
            Timing::Repeat(count, events) => {
                format!("repeat ({}) @({})", self.expr(*count), self.events(events))
            }
        }
    }

    fn events(&self, events: &[Event]) -> String {
        let events = events.iter().map(|event| {
            let edge = event
                .edge
                .map(|edge| format!("{} ", spelling(edge)))
                .unwrap_or_default();
            let iff = match event.iff {
                Some(iff) => format!(" iff {}", self.expr(iff)),
                None => String::new(),
            };
            format!("{edge}{}{iff}", self.expr(event.expr))
        });
        events.collect::<Vec<_>>().join(" or ")
    }

    fn ty(&self, ty: &Type) -> String {
        let kind = match &ty.kind {
            TypeKind::Implicit { signing } => match signing {
                Some(signing) => format!("implicit {}", spelling(*signing)),
                None => "implicit".to_string(),
            },
            TypeKind::Builtin {
                keyword: kw,
                signing,
            } => match signing {
                Some(signing) => format!("{} {}", spelling(*kw), spelling(*signing)),
                None => spelling(*kw).to_string(),
            },
            TypeKind::Named(name) => self.expr(*name),
            TypeKind::Enum(id) => {
                let Enum { base, members, .. } = &self.hir[*id];
                let members = list(
                    members
                        .iter()
                        .map(|&member| self.hir[member].name.text.to_string()),
                );
                format!("enum {} {{{members}}}", self.ty(base))
            }
            TypeKind::Struct {
                keyword: kw,
                packed,
                signing,
                fields,
            } => {
                let fields = fields.iter().map(|field| {
                    let default = (field.default)
                        .map(|it| format!(" = {}", self.expr(it)))
                        .unwrap_or_default();
                    format!("{}: {}{default}", field.name.text, self.ty(&field.ty))
                });
                let packed = if *packed { " packed" } else { "" };
                let signing = signing.map(|it| format!(" {}", spelling(it)));
                format!(
                    "{}{packed}{} {{{}}}",
                    spelling(*kw),
                    signing.unwrap_or_default(),
                    fields.collect::<Vec<_>>().join("; ")
                )
            }
            TypeKind::TypeOf(expr) => format!("type({})", self.expr(*expr)),
            TypeKind::Matched { value, path } => {
                let path = path.iter().map(|step| match step {
                    PatternStep::Tagged(member) => format!(" tagged {member}"),
                    PatternStep::Member(member) => format!(" .{member}"),
                    PatternStep::Position(at) => format!(" #{at}"),
                });
                format!("matched({}{})", self.expr(*value), path.collect::<String>())
            }
            TypeKind::Index { array, dim } => format!("index({}, {dim})", self.expr(*array)),
            TypeKind::Opaque(opaque) => opaque_text(self.hir, opaque),
        };
        format!("{kind}{}", self.dims(&ty.dims))
    }

    fn dims(&self, dims: &[Dim]) -> String {
        let mut out = String::new();
        for dim in dims {
            match dim {
                Dim::Range(hi, lo) => write!(out, " [{}:{}]", self.expr(*hi), self.expr(*lo)),
                Dim::Single(size) => write!(out, " [{}]", self.expr(*size)),
                Dim::Empty => write!(out, " []"),
                Dim::Wildcard => write!(out, " [*]"),
            }
            .unwrap();
        }
        out
    }

    fn args(&self, args: &[Arg]) -> String {
        list(args.iter().map(|arg| match arg {
            Arg::Positional(value) => value.map(|value| self.expr(value)).unwrap_or_default(),
            Arg::Named { name, value } => {
                let value = value.map(|value| self.expr(value)).unwrap_or_default();
                format!(".{}({value})", name.text)
            }
            Arg::Implicit { name, .. } => format!(".{}", name.text),
            Arg::Wildcard(_) => ".*".to_string(),
        }))
    }

    fn expr(&self, id: ExprId) -> String {
        let expr = |id: &ExprId| self.expr(*id);
        match &self.hir[id].kind {
            ExprKind::Name(text)
            | ExprKind::Loose(text)
            | ExprKind::System(text)
            | ExprKind::Literal { text, .. } => text.to_string(),
            ExprKind::Time { text, value } => match value {
                Some(value) => format!("{text} ({value:?})"),
                None => format!("{text} (?)"),
            },
            ExprKind::Keyword(kw) => spelling(*kw).to_string(),
            ExprKind::Unary {
                op: NEW_KW,
                operand,
            } => format!("new {}", expr(operand)),
            ExprKind::Unary { op, operand } => format!("{}{}", spelling(*op), expr(operand)),
            ExprKind::Postfix { op, operand } => format!("{}{}", expr(operand), spelling(*op)),
            ExprKind::Binary { op, lhs, rhs } => {
                format!("({} {} {})", expr(lhs), spelling(*op), expr(rhs))
            }
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => format!(
                "({} ? {} : {})",
                expr(condition),
                expr(then_value),
                expr(else_value)
            ),
            ExprKind::Select { base, index, range } => match range {
                Some((op, end)) => format!(
                    "{}[{}{}{}]",
                    expr(base),
                    expr(index),
                    spelling(*op),
                    expr(end)
                ),
                None => format!("{}[{}]", expr(base), expr(index)),
            },
            ExprKind::Member { base, name } => format!("{}.{}", expr(base), name.text),
            ExprKind::Scoped { base, name } => format!("{}::{}", expr(base), name.text),
            ExprKind::Call { callee, args } => format!("{}({})", expr(callee), self.args(args)),
            ExprKind::Concat(parts) => format!("{{{}}}", list(parts.iter().map(expr))),
            ExprKind::Replication { count, concat } => {
                format!("{{{}{}}}", expr(count), expr(concat))
            }
            ExprKind::Stream { op, slice, concat } => {
                let slice = slice
                    .map(|slice| format!(" {}", self.expr(slice)))
                    .unwrap_or_default();
                format!("{{{}{slice} {}}}", spelling(*op), expr(concat))
            }
            ExprKind::Pattern { ty, items } => {
                let ty = ty.map(|ty| self.expr(ty)).unwrap_or_default();
                let items = items.iter().map(|item| match item.key {
                    Some(key) => format!("{}: {}", self.expr(key), self.expr(item.value)),
                    None => self.expr(item.value),
                });
                format!("{ty}'{{{}}}", list(items))
            }
            ExprKind::Cast { ty, operand } => format!("{}'({})", expr(ty), expr(operand)),
            ExprKind::Range { op, lo, hi } => {
                format!("[{}{}{}]", expr(lo), spelling(*op), expr(hi))
            }
            ExprKind::Inside { expr: tested, set } => {
                format!(
                    "({} inside {{{}}})",
                    expr(tested),
                    list(set.iter().map(expr))
                )
            }
            ExprKind::Assign {
                op,
                lhs,
                rhs,
                timing,
            } => {
                let timing = timing
                    .as_ref()
                    .map(|timing| format!("{} ", self.timing(timing)))
                    .unwrap_or_default();
                format!("{} {} {timing}{}", expr(lhs), spelling(*op), expr(rhs))
            }
            ExprKind::With { base, with } => format!("{} {}", expr(base), self.with(with)),
            ExprKind::Constrained {
                call,
                only,
                constraints,
            } => {
                let only = match only {
                    Some(only) => format!("({}) ", list(only.iter().map(|name| &name.text))),
                    None => String::new(),
                };
                format!(
                    "{} with {only}{}",
                    expr(call),
                    self.constraint(*constraints)
                )
            }
            ExprKind::Dist {
                expr: tested,
                set,
                weights,
            } => {
                let items = set.iter().zip(weights).map(|(item, weight)| match weight {
                    Some(weight) => {
                        let op = if weight.shared { ":/" } else { ":=" };
                        format!("{} {op} {}", expr(item), expr(&weight.value))
                    }
                    None => expr(item),
                });
                format!("({} dist {{{}}})", expr(tested), list(items))
            }
            ExprKind::Binsof { bins, intersect } => match intersect.as_slice() {
                [] => format!("binsof({})", expr(bins)),
                set => format!(
                    "binsof({}) intersect {{{}}}",
                    expr(bins),
                    list(set.iter().map(expr))
                ),
            },
            ExprKind::Tagged { member, value } => match value {
                Some(value) => format!("tagged {} {}", member.text, expr(value)),
                None => format!("tagged {}", member.text),
            },
            ExprKind::Bind(symbol) => match symbol {
                Some(symbol) => format!(".{}", self.hir[*symbol].name.text),
                None => ".*".to_string(),
            },
            ExprKind::Type(ty) => self.ty(ty),
            ExprKind::Property(property) => self.property(property),
            ExprKind::Opaque(opaque) => opaque_text(self.hir, opaque),
        }
    }
}

impl Printer<'_> {
    /// `with`, the names it declares, and its expression.
    fn with(&self, with: &With) -> String {
        let names: Vec<&str> = (self.hir[with.scope].members.iter())
            .filter_map(|member| match member {
                Member::Declare(symbol) => Some(&*self.hir[*symbol].name.text),
                _ => None,
            })
            .collect();
        format!("with {} {}", names.join(", "), self.expr(with.expr))
    }

    /// A constraint on one line: a block of them, an expression, an
    /// implication, an `if` or a `foreach`.
    fn constraint(&self, id: StmtId) -> String {
        let hir = self.hir;
        let inner = |stmt: &Option<StmtId>| stmt.map(|it| self.constraint(it)).unwrap_or_default();
        match &hir[id].kind {
            StmtKind::Block { stmts, .. } => {
                let stmts = stmts
                    .iter()
                    .map(|&stmt| format!("{}; ", self.constraint(stmt)));
                format!("{{ {}}}", stmts.collect::<String>())
            }
            StmtKind::Expr(expr) => self.expr(*expr),
            StmtKind::Constraint { keyword: kw, exprs } => {
                let exprs = list(exprs.iter().map(|it| self.expr(*it)));
                match kw {
                    UNIQUE_KW => format!("unique {{{exprs}}}"),
                    kw => format!("{} {exprs}", kw.keyword_text().unwrap_or("?")),
                }
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } => format!("{} -> {}", self.expr(*condition), inner(then_branch)),
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => format!(
                "if ({}) {} else {}",
                self.expr(*condition),
                inner(then_branch),
                inner(else_branch)
            ),
            StmtKind::Foreach { array, body, .. } => {
                format!("foreach ({}) {}", self.expr(*array), inner(body))
            }
            StmtKind::Opaque(opaque) => opaque_text(self.hir, opaque),
            StmtKind::Empty => String::new(),
            _ => "?".to_string(),
        }
    }

    fn options(&mut self, options: &[CoverOption]) {
        for option in options {
            let kind = if option.shared {
                "type_option"
            } else {
                "option"
            };
            let value = self.expr(option.value);
            self.line(format_args!("{kind}.{} = {value}", option.name.text));
        }
    }
}

fn list(items: impl Iterator<Item = impl Display>) -> String {
    items
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn opaque_text(hir: &Hir, opaque: &OpaqueId) -> String {
    format!(
        "opaque {}({})",
        hir[*opaque].construct,
        hir.spelled(*opaque).collect::<Vec<_>>().join(" ")
    )
}

fn spelling(kind: SyntaxKind) -> &'static str {
    (kind.keyword_text().or_else(|| kind.punctuation_text())).unwrap_or("?")
}

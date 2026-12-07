//! Calls: the system functions a constant may call, and constant functions,
//! run statement by statement, each run with variables of its own.

use std::cell::Cell;

use astli_syntax::SyntaxKind::{self, *};
use rustc_hash::FxHashMap;

use super::expr::{initial, truth};
use super::format::sformatf;
use super::{Cx, Elaboration, Run};
use crate::bind::{Bound, bind};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::resolve::Resolution;
use std::sync::Arc;

use crate::types::{DynamicTy, Packed, Shape, Ty};
use crate::value::{Bit, Bits, Value};

/// How deep constant functions may call each other, recursion included.
const MAX_DEPTH: u32 = 64;

/// How many statements the outermost constant function call may take, those
/// of the functions it calls included. Enough to loop over every bit of a
/// wide vector many times over, and soon reached by a loop that never ends.
const MAX_STEPS: u32 = 1_000_000;

thread_local! {
    /// How deep the constant functions this thread runs are calling each
    /// other, through the queries they ask too, as each takes the thread's
    /// stack. A run is one thread's, however many share the elaboration.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// How a statement ends.
enum Flow {
    Next,
    Break,
    Continue,
    /// `return`, with its value converted to the function's type.
    Return(Option<Value>),
    /// What a constant function may not do, or sema cannot run: the call is
    /// unknown.
    Stop,
}

impl Elaboration {
    pub(super) fn call_type(&self, cx: Cx, callee: ExprId, args: &[Arg]) -> Ty {
        if let Some(class) = self.constructed(cx, callee) {
            return class;
        }
        let hir = &self.design[cx.file];
        match &hir[callee].kind {
            ExprKind::System(name) => self.system_type(cx, name, args),
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match self.function(cx, callee) {
                Some(at) => self.type_in(cx, at),
                None => Ty::Unknown,
            },
            // A method of an object's class, or one of those every array,
            // string and enum has.
            ExprKind::Member { base, name } => match self.function(cx, callee) {
                Some(at) => self.type_in(cx, at),
                None => method_type(&self.self_type(cx, *base), &name.text),
            },
            _ => Ty::Unknown,
        }
    }

    /// The string `$sformatf` makes of `args`: the first a format, and the
    /// rest the values its specifiers write.
    pub(super) fn formatted(&self, cx: Cx, args: &[Arg]) -> Value {
        let format = match args.first() {
            Some(Arg::Positional(Some(first))) => self.eval_at(cx, *first, &Ty::String),
            _ => return Value::Unknown,
        };
        let Value::String(format) = format else {
            return Value::Unknown;
        };
        let mut values = Vec::new();
        for arg in &args[1..] {
            match arg {
                Arg::Positional(Some(arg)) => values.push(self.eval_self(cx, *arg)),
                _ => return Value::Unknown,
            }
        }
        match sformatf(&format, &values) {
            Some(text) => Value::String(text),
            None => Value::Unknown,
        }
    }

    pub(super) fn call(&self, cx: Cx, callee: ExprId, args: &[Arg]) -> Value {
        let hir = &self.design[cx.file];
        match &hir[callee].kind {
            ExprKind::System(name) => self.system(cx, name, args),
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match self.function(cx, callee) {
                Some(at) => self.run(cx, at, args),
                None => Value::Unknown,
            },
            // A dynamic array's or a queue's `size()`.
            ExprKind::Member { base, name } if &*name.text == "size" => {
                match self.dynamic_size(cx, *base) {
                    Some(size) => Value::Bits(Bits::from_u64(32, true, size as u64)),
                    None => Value::Unknown,
                }
            }
            ExprKind::Member { base, name } => self.enum_method(cx, *base, &name.text, args),
            _ => Value::Unknown,
        }
    }

    /// What the method `name` of `base`, a value of an enum type, returns
    /// given `args`; unknown for any other method or type. `num`, `first`
    /// and `last` ask only the type, so `base` need not be constant.
    pub(super) fn enum_method(&self, cx: Cx, base: ExprId, name: &str, args: &[Arg]) -> Value {
        let ty = self.self_type(cx, base);
        let Ty::Packed(Packed {
            shape: Shape::Enum(enum_ty),
            ..
        }) = &ty
        else {
            return Value::Unknown;
        };
        let members = &enum_ty.members;
        let value = |member: SymbolRef| self.symbol_value(cx, member);
        match name {
            "num" => return Value::Bits(Bits::from_u64(32, true, members.len() as u64)),
            "first" => return members.first().map_or(Value::Unknown, |&at| value(at)),
            "last" => return members.last().map_or(Value::Unknown, |&at| value(at)),
            "next" | "prev" | "name" => {}
            _ => return Value::Unknown,
        }
        let Value::Bits(own) = self.eval_self(cx, base) else {
            return Value::Unknown;
        };
        let mut place = None;
        for (index, &member) in members.iter().enumerate() {
            match value(member) {
                Value::Bits(bits) if bits.case_eq(&own) => {
                    place = Some(index);
                    break;
                }
                Value::Bits(_) => {}
                _ => return Value::Unknown,
            }
        }
        if name == "name" {
            return Value::String(match place {
                Some(index) => self
                    .design
                    .symbol(members[index])
                    .name
                    .text
                    .as_bytes()
                    .into(),
                None => Box::default(),
            });
        }
        let Some(place) = place else {
            return initial(&ty);
        };
        let steps = match positional(args, 0) {
            None => 1,
            Some(steps) => match self
                .eval_at(cx, steps, &Ty::Packed(Packed::vector(32, false, false)))
                .bits()
            {
                Some(bits) => match bits.to_u64() {
                    Some(steps) => steps,
                    None => return Value::Unknown,
                },
                None => return Value::Unknown,
            },
        };
        let count = members.len() as u64;
        let steps = (steps % count) as usize;
        let index = match name {
            "next" => (place + steps) % members.len(),
            _ => (place + members.len() - steps) % members.len(),
        };
        value(members[index])
    }

    /// How many elements `expr` holds, if it is a dynamic array or a queue.
    fn dynamic_size(&self, cx: Cx, expr: ExprId) -> Option<usize> {
        match (self.self_type(cx, expr), self.eval_self(cx, expr)) {
            (Ty::Dynamic(_), Value::Array(values)) => Some(values.len()),
            _ => None,
        }
    }

    /// The function `callee` names.
    fn function(&self, cx: Cx, callee: ExprId) -> Option<SymbolRef> {
        let Some(Resolution::Declared(at)) = self.resolution(cx, callee) else {
            return None;
        };
        match self.design.symbol(at).kind {
            SymbolKind::Subroutine {
                keyword: FUNCTION_KW,
                ..
            } => Some(at),
            _ => None,
        }
    }

    // ------------------------------------------------------ system functions

    pub(super) fn system_type(&self, cx: Cx, name: &str, args: &[Arg]) -> Ty {
        match name {
            "$clog2"
            | "$bits"
            | "$countones"
            | "$countbits"
            | "$size"
            | "$left"
            | "$right"
            | "$low"
            | "$high"
            | "$increment"
            | "$dimensions"
            | "$unpacked_dimensions"
            | "$random"
            | "$test$plusargs"
            | "$cast"
            | "$value$plusargs" => Ty::INT,
            "$rtoi" | "$fopen" | "$feof" | "$ferror" | "$fgetc" | "$fgets" | "$fscanf"
            | "$sscanf" => Ty::INTEGER,
            "$urandom" | "$urandom_range" | "$shortrealtobits" => {
                Ty::Packed(Packed::vector(32, false, false))
            }
            // A `time`, and the low 32 bits of one.
            "$time" => Ty::Packed(Packed::vector(64, false, true)),
            "$stime" => Ty::Packed(Packed::vector(32, false, true)),
            "$onehot" | "$onehot0" | "$isunknown" | "$isunbounded" | "$rose" | "$fell"
            | "$stable" | "$changed" => Ty::LOGIC,
            "$sampled" | "$past" => match positional(args, 0) {
                Some(it) => self.self_type(cx, it),
                None => Ty::Unknown,
            },
            "$realtime" | "$bitstoshortreal" | "$sin" | "$cos" | "$tan" | "$asin" | "$acos"
            | "$atan" | "$atan2" | "$hypot" | "$sinh" | "$cosh" | "$tanh" | "$asinh" | "$acosh"
            | "$atanh" => Ty::REAL,
            "$typename" => Ty::String,
            "$signed" | "$unsigned" => match positional(args, 0).map(|it| self.self_type(cx, it)) {
                Some(Ty::Packed(own)) => Ty::Packed(Packed {
                    signed: name == "$signed",
                    ..own
                }),
                _ => Ty::Unknown,
            },
            "$itor" | "$bitstoreal" | "$ln" | "$log10" | "$exp" | "$sqrt" | "$pow" | "$floor"
            | "$ceil" => Ty::REAL,
            "$realtobits" => Ty::Packed(Packed::vector(64, false, false)),
            "$sformatf" => Ty::String,
            _ => Ty::Unknown,
        }
    }

    fn system(&self, cx: Cx, name: &str, args: &[Arg]) -> Value {
        let int = |value: u64| Value::Bits(Bits::from_u64(32, true, value));
        let first = positional(args, 0);
        let value = || first.map_or(Value::Unknown, |arg| self.eval_self(cx, arg));
        let real = || match value() {
            Value::Real(real) => Some(real),
            Value::Bits(bits) => Some(bits.to_f64()),
            _ => None,
        };
        match name {
            "$clog2" => match value() {
                Value::Bits(bits) if bits.has_unknown() => {
                    Value::Bits(Bits::filled(32, true, Bit::X))
                }
                Value::Bits(bits) => {
                    let bits = bits.with_signed(false);
                    let one = Bits::from_u64(bits.width(), false, 1);
                    match bits.truth() == Bit::Zero || bits == one {
                        true => int(0),
                        false => int(u64::from(bits.sub(&one).needed())),
                    }
                }
                Value::Real(real) => {
                    int(Bits::from_f64(64, false, real).to_u64().map_or(0, |value| {
                        if value <= 1 {
                            0
                        } else {
                            u64::from(64 - (value - 1).leading_zeros())
                        }
                    }))
                }
                _ => Value::Unknown,
            },
            "$bits" => match first.and_then(|arg| self.type_or_expr(cx, arg).bits()) {
                Some(bits) if bits <= i32::MAX as u64 => int(bits),
                _ => Value::Unknown,
            },
            "$signed" | "$unsigned" => match value() {
                Value::Bits(bits) => Value::Bits(bits.with_signed(name == "$signed")),
                _ => Value::Unknown,
            },
            "$countones" => match value() {
                Value::Bits(bits) => int(bits.count_ones()),
                _ => Value::Unknown,
            },
            "$onehot" | "$onehot0" => match value() {
                Value::Bits(bits) if bits.has_unknown() => Value::Bits(Bits::bit_value(Bit::X)),
                Value::Bits(bits) => {
                    let ones = bits.count_ones();
                    let hot = ones == 1 || (name == "$onehot0" && ones == 0);
                    Value::Bits(Bits::bit_value(Bit::from(hot)))
                }
                _ => Value::Unknown,
            },
            "$isunknown" => match value() {
                Value::Bits(bits) => Value::Bits(Bits::bit_value(Bit::from(bits.has_unknown()))),
                _ => Value::Unknown,
            },
            "$size" | "$left" | "$right" | "$low" | "$high" | "$increment" => {
                // Of the dimension the second argument names, the first by
                // default.
                let dimension = match positional(args, 1) {
                    Some(dimension) => self
                        .integer(cx, dimension)
                        .and_then(|n| u32::try_from(n).ok()),
                    None => Some(1),
                };
                // A dynamic array or a queue counts up from 0, however
                // many elements it holds.
                let size = first.and_then(|arg| self.dynamic_size(cx, arg));
                if let (Some(1), Some(size)) = (dimension, size) {
                    let value = match name {
                        "$size" => size as i64,
                        "$left" | "$low" => 0,
                        "$right" | "$high" => size as i64 - 1,
                        _ => -1,
                    };
                    return Value::Bits(Bits::from_i64(32, true, value));
                }
                let range = (first.zip(dimension))
                    .and_then(|(arg, n)| self.type_or_expr(cx, arg).dimension(n));
                let Some((left, right)) = range else {
                    return Value::Unknown;
                };
                let value = match name {
                    "$size" => left.abs_diff(right) as i64 + 1,
                    "$left" => left,
                    "$right" => right,
                    "$low" => left.min(right),
                    "$high" => left.max(right),
                    _ => {
                        if left >= right {
                            1
                        } else {
                            -1
                        }
                    }
                };
                Value::Bits(Bits::from_i64(32, true, value))
            }
            "$sformatf" => self.formatted(cx, args),
            "$rtoi" => match real() {
                Some(real) => Value::Bits(Bits::from_f64(32, true, real.trunc())),
                None => Value::Unknown,
            },
            "$itor" => real().map_or(Value::Unknown, Value::Real),
            "$realtobits" => match real() {
                Some(real) => Value::Bits(Bits::from_u64(64, false, real.to_bits())),
                None => Value::Unknown,
            },
            "$bitstoreal" => match value() {
                Value::Bits(bits) => match bits.resize(64).to_u64() {
                    Some(raw) => Value::Real(f64::from_bits(raw)),
                    None => Value::Unknown,
                },
                _ => Value::Unknown,
            },
            "$ln" | "$log10" | "$exp" | "$sqrt" | "$floor" | "$ceil" => match real() {
                Some(real) => Value::Real(match name {
                    "$ln" => real.ln(),
                    "$log10" => real.log10(),
                    "$exp" => real.exp(),
                    "$sqrt" => real.sqrt(),
                    "$floor" => real.floor(),
                    _ => real.ceil(),
                }),
                None => Value::Unknown,
            },
            "$pow" => {
                let exponent = positional(args, 1).map(|arg| self.eval_self(cx, arg));
                let exponent = match exponent {
                    Some(Value::Real(real)) => real,
                    Some(Value::Bits(bits)) => bits.to_f64(),
                    _ => return Value::Unknown,
                };
                real().map_or(Value::Unknown, |base| Value::Real(base.powf(exponent)))
            }
            _ => Value::Unknown,
        }
    }

    // ---------------------------------------------------- constant functions

    /// Runs the function at `at`, its arguments `args` evaluated in `cx`.
    fn run(&self, cx: Cx, at: SymbolRef, args: &[Arg]) -> Value {
        let hir = &self.design[at.file];
        let SymbolKind::Subroutine {
            scope, ports, body, ..
        } = &self.design.symbol(at).kind
        else {
            return Value::Unknown;
        };
        let Some(owner) = self.owner(cx, at) else {
            return Value::Unknown;
        };
        if DEPTH.get() >= MAX_DEPTH {
            return Value::Unknown;
        }
        let run = Run {
            function: Some(at.symbol),
            locals: Default::default(),
        };
        let budget = Cell::new(MAX_STEPS);
        let callee = Cx {
            body: owner,
            file: at.file,
            run: Some(&run),
            kept: None,
            steps: Some(cx.steps.unwrap_or(&budget)),
        };

        let given = bind(hir, ports, args, self.design.names(cx.file));
        let mut bound = FxHashMap::default();
        for &port in ports {
            let SymbolKind::Port(declared) = &hir[port].kind else {
                return Value::Unknown;
            };
            // An argument a constant function writes back is not constant.
            if declared.direction.is_some_and(|it| it != INPUT_KW) {
                return Value::Unknown;
            }
            let given = given.iter().find_map(|&(it, given)| match given {
                Bound::Expr(value) if it == port => Some(value),
                _ => None,
            });
            let ty = self.type_of(owner, port);
            let value = match given {
                Some(value) => self.eval_assign(cx, value, &ty),
                None => match declared.default {
                    Some(default) => self.eval_assign(callee, default, &ty),
                    None => return Value::Unknown,
                },
            };
            bound.insert(port, value);
        }
        let returns = self.type_of(owner, at.symbol);
        bound.insert(at.symbol, initial(&returns));
        *run.locals.borrow_mut() = bound;
        self.declare(callee, *scope);

        DEPTH.set(DEPTH.get() + 1);
        let flow = self.block(callee, body);
        DEPTH.set(DEPTH.get() - 1);
        let value = match flow {
            Flow::Return(Some(value)) => value,
            Flow::Next | Flow::Return(None) => run.locals.borrow()[&at.symbol].clone(),
            Flow::Break | Flow::Continue | Flow::Stop => Value::Unknown,
        };
        self.convert(value, &returns)
    }

    /// Gives each variable `scope` declares its initial value.
    fn declare(&self, cx: Cx, scope: ScopeId) {
        let hir = &self.design[cx.file];
        let Some(run) = cx.run else {
            return;
        };
        for member in &hir[scope].members {
            let Member::Declare(symbol) = member else {
                continue;
            };
            let SymbolKind::Variable(data) = &hir[*symbol].kind else {
                continue;
            };
            let at = SymbolRef {
                file: cx.file,
                symbol: *symbol,
            };
            let ty = self.type_in(cx, at);
            let value = match data.init {
                Some(init) => self.eval_assign(cx, init, &ty),
                None => initial(&ty),
            };
            run.locals.borrow_mut().insert(*symbol, value);
        }
    }

    /// Takes a step of the run's budget; `false` once it is spent.
    fn tick(&self, cx: Cx) -> bool {
        cx.steps.is_some_and(|steps| {
            let left = steps.get();
            steps.set(left.saturating_sub(1));
            left > 0
        })
    }

    fn block(&self, cx: Cx, stmts: &[StmtId]) -> Flow {
        for &stmt in stmts {
            match self.exec(cx, stmt) {
                Flow::Next => {}
                flow => return flow,
            }
        }
        Flow::Next
    }

    fn exec_opt(&self, cx: Cx, stmt: Option<StmtId>) -> Flow {
        match stmt {
            Some(stmt) => self.exec(cx, stmt),
            None => Flow::Next,
        }
    }

    fn exec(&self, cx: Cx, stmt: StmtId) -> Flow {
        if !self.tick(cx) {
            return Flow::Stop;
        }
        let hir = &self.design[cx.file];
        match &hir[stmt].kind {
            StmtKind::Empty => Flow::Next,
            StmtKind::Expr(expr) => match self.effect(cx, *expr) {
                true => Flow::Next,
                false => Flow::Stop,
            },
            StmtKind::Block {
                scope,
                join: None,
                stmts,
            } => {
                self.declare(cx, *scope);
                self.block(cx, stmts)
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => match truth(&self.eval_self(cx, *condition)) {
                Some(Bit::One) => self.exec_opt(cx, *then_branch),
                // An unknown condition takes the `else`.
                Some(_) => self.exec_opt(cx, *else_branch),
                None => Flow::Stop,
            },
            StmtKind::Case {
                keyword,
                inside,
                matches: false,
                selector: Some(selector),
                items,
                ..
            } => self.case(cx, *keyword, *inside, *selector, items),
            StmtKind::For { header, body } => {
                self.declare(cx, header.scope);
                for &init in &header.init {
                    if !self.effect(cx, init) {
                        return Flow::Stop;
                    }
                }
                loop {
                    if let Some(condition) = header.condition {
                        match truth(&self.eval_self(cx, condition)) {
                            Some(Bit::One) => {}
                            Some(_) => return Flow::Next,
                            None => return Flow::Stop,
                        }
                    }
                    match self.iteration(cx, *body) {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => return Flow::Next,
                        flow => return flow,
                    }
                    for &step in &header.step {
                        if !self.effect(cx, step) {
                            return Flow::Stop;
                        }
                    }
                }
            }
            StmtKind::Loop {
                keyword,
                condition,
                body,
            } => self.repeat(cx, *keyword, *condition, *body),
            StmtKind::Return(value) => {
                let Some(function) = cx.run.and_then(|run| run.function) else {
                    return Flow::Stop;
                };
                let at = SymbolRef {
                    file: cx.file,
                    symbol: function,
                };
                let returns = self.type_in(cx, at);
                Flow::Return(value.map(|value| self.eval_assign(cx, value, &returns)))
            }
            StmtKind::Break => Flow::Break,
            StmtKind::Continue => Flow::Continue,
            _ => Flow::Stop,
        }
    }

    /// One pass through a loop's body, which takes a step even if empty.
    fn iteration(&self, cx: Cx, body: Option<StmtId>) -> Flow {
        if !self.tick(cx) {
            return Flow::Stop;
        }
        self.exec_opt(cx, body)
    }

    /// `while`, `do … while`, `repeat` or `forever`.
    fn repeat(
        &self,
        cx: Cx,
        keyword: SyntaxKind,
        condition: Option<ExprId>,
        body: Option<StmtId>,
    ) -> Flow {
        let mut count = match (keyword, condition) {
            (REPEAT_KW, Some(count)) => match self.eval_self(cx, count) {
                Value::Bits(bits) if bits.has_unknown() => Some(0),
                Value::Bits(bits) => match bits.is_negative() {
                    true => Some(0),
                    false => Some(bits.to_u64().unwrap_or(u64::MAX)),
                },
                _ => return Flow::Stop,
            },
            _ => None,
        };
        let holds = |cx: Cx| match condition {
            Some(condition) => truth(&self.eval_self(cx, condition)),
            None => Some(Bit::One),
        };
        let mut first = keyword == DO_KW;
        loop {
            match &mut count {
                Some(0) => return Flow::Next,
                Some(count) => *count -= 1,
                None if first => first = false,
                None => match holds(cx) {
                    Some(Bit::One) => {}
                    Some(_) => return Flow::Next,
                    None => return Flow::Stop,
                },
            }
            match self.iteration(cx, body) {
                Flow::Next | Flow::Continue => {}
                Flow::Break => return Flow::Next,
                flow => return flow,
            }
        }
    }

    fn case(
        &self,
        cx: Cx,
        keyword: SyntaxKind,
        inside: bool,
        selector: ExprId,
        items: &[CaseItem],
    ) -> Flow {
        if keyword == RANDCASE_KW {
            return Flow::Stop;
        }
        // The selector and every label are sized to the widest of them.
        let labels: Vec<ExprId> = items
            .iter()
            .flat_map(|item| &item.labels)
            .copied()
            .collect();
        let ty = self.set_type(cx, selector, &labels);
        let selector = self.eval_at(cx, selector, &ty);
        let mut default = None;
        for item in items {
            if item.labels.is_empty() {
                default = Some(item.body);
                continue;
            }
            for &label in &item.labels {
                if inside {
                    match self.in_item(cx, &selector, label, &ty) {
                        Some(Bit::One) => return self.exec_opt(cx, item.body),
                        Some(_) => continue,
                        None => return Flow::Stop,
                    }
                }
                match self.case_matches(cx, keyword, &selector, label, &ty) {
                    Some(true) => return self.exec_opt(cx, item.body),
                    Some(false) => {}
                    None => return Flow::Stop,
                }
            }
        }
        match default {
            Some(body) => self.exec_opt(cx, body),
            None => Flow::Next,
        }
    }

    /// Whether `label`, evaluated at `ty`, matches `selector` as a `case`,
    /// `casez` or `casex` compares them; `None` where sema cannot tell.
    pub(super) fn case_matches(
        &self,
        cx: Cx,
        keyword: SyntaxKind,
        selector: &Value,
        label: ExprId,
        ty: &Ty,
    ) -> Option<bool> {
        Some(match (selector, self.eval_at(cx, label, ty)) {
            (Value::Bits(selector), Value::Bits(label)) => match keyword {
                CASEZ_KW => selector.casez_eq(&label),
                CASEX_KW => selector.casex_eq(&label),
                _ => selector.case_eq(&label),
            },
            (Value::Real(selector), Value::Real(label)) => *selector == label,
            (Value::String(selector), Value::String(label)) => *selector == label,
            _ => return None,
        })
    }

    /// Runs `expr`, a statement, for its effect; `false` if a constant
    /// function may not.
    pub(super) fn effect(&self, cx: Cx, expr: ExprId) -> bool {
        let hir = &self.design[cx.file];
        match &hir[expr].kind {
            ExprKind::Assign { op, lhs, rhs, .. } => self.assign(cx, *op, *lhs, *rhs).is_some(),
            ExprKind::Unary {
                op: PLUS_PLUS | MINUS_MINUS,
                operand,
            }
            | ExprKind::Postfix { operand, .. } => {
                self.place(cx, *operand).is_some() && {
                    self.eval_self(cx, expr);
                    true
                }
            }
            ExprKind::Call { callee, args } => match &hir[*callee].kind {
                // Messages change nothing; a fatal one ends elaboration.
                ExprKind::System(name) => {
                    matches!(&**name, "$display" | "$write" | "$info" | "$warning")
                }
                _ => {
                    self.call(cx, *callee, args);
                    true
                }
            },
            _ => false,
        }
    }
}

/// The `index`th positional argument.
/// What the method `name` of a value of type `base` returns: an enum's, a
/// string's, or an unpacked array's that are functions, but for those a
/// `with` clause types.
pub(crate) fn method_type(base: &Ty, name: &str) -> Ty {
    match (base, name) {
        (
            Ty::Packed(Packed {
                shape: Shape::Enum(_),
                ..
            }),
            "first" | "last" | "next" | "prev",
        ) => base.clone(),
        (
            Ty::Packed(Packed {
                shape: Shape::Enum(_),
                ..
            }),
            "num",
        ) => Ty::INT,
        (
            Ty::Packed(Packed {
                shape: Shape::Enum(_),
                ..
            }),
            "name",
        ) => Ty::String,
        (Ty::String, "len" | "compare" | "icompare") => Ty::INT,
        (Ty::String, "getc") => Ty::Packed(Packed::vector(8, true, false)),
        (Ty::String, "toupper" | "tolower" | "substr") => Ty::String,
        (Ty::String, "atoi" | "atohex" | "atooct" | "atobin") => Ty::INTEGER,
        (Ty::String, "atoreal") => Ty::REAL,
        (Ty::Dynamic(_), "size") => Ty::INT,
        (Ty::Dynamic(dynamic), "pop_front" | "pop_back") if dynamic.queue => {
            dynamic.element.clone()
        }
        (Ty::Dynamic(dynamic), _) => array_method_type(&dynamic.element, name),
        (Ty::Array(array), _) => array_method_type(&array.element, name),
        _ => Ty::Unknown,
    }
}

/// What the method `name` of an unpacked array of `element`s returns.
fn array_method_type(element: &Ty, name: &str) -> Ty {
    let queue = |element: Ty| {
        Ty::Dynamic(Arc::new(DynamicTy {
            queue: true,
            element,
        }))
    };
    match name {
        "sum" | "product" | "and" | "or" | "xor" => element.clone(),
        "min" | "max" | "unique" | "find" | "find_first" | "find_last" => queue(element.clone()),
        "find_index" | "find_first_index" | "find_last_index" | "unique_index" => queue(Ty::INT),
        _ => Ty::Unknown,
    }
}

fn positional(args: &[Arg], index: usize) -> Option<ExprId> {
    match args.get(index)? {
        Arg::Positional(value) => *value,
        _ => None,
    }
}

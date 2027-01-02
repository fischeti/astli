//! Calls: the system functions a constant may call, and constant functions,
//! run statement by statement, each run with variables of its own.

use std::cell::Cell;

use astli_syntax::SyntaxKind::{self, *};
use rustc_hash::FxHashMap;

use super::expr::{ELEMENTS, convert, initial, truth};
use super::format::sformatf;
use super::{Body, BodyId, Cx, Elaboration, Given, Run, whole};
use crate::bind::{Bound, bind};
use crate::design::SymbolRef;
use crate::hir::*;
use crate::resolve::Resolution;
use std::sync::Arc;

use crate::types::{self, ArrayTy, AssociativeTy, DynamicTy, Packed, Shape, Ty};
use crate::unknown::Reason;
use crate::value::{self, Bit, Bits, Value};

/// How deep constant functions may call each other, recursion included.
const MAX_DEPTH: u32 = 64;

/// How many statements and calls the outermost constant function call may
/// take, those of the functions it calls included. Enough to loop over every
/// bit of a wide vector many times over, and soon reached by a loop that never
/// ends.
const MAX_STEPS: u32 = 1_000_000;

thread_local! {
    /// How deep the constant functions this thread runs are calling each
    /// other, through the queries they ask too, as each takes the thread's
    /// stack. A run is one thread's, however many share the elaboration.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// What `job` gives, run one call deeper.
fn deeper<T>(job: impl FnOnce() -> T) -> T {
    DEPTH.set(DEPTH.get() + 1);
    let gives = job();
    DEPTH.set(DEPTH.get() - 1);
    gives
}

/// How a statement ends.
enum Flow {
    Next,
    Break,
    Continue,
    /// `return`, with its value converted to the function's type.
    Return(Option<Value>),
    /// What a constant function may not do, or sema cannot run: the call is
    /// unknown, for its reason.
    Stop(Reason),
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
                Some(at) => self.type_in(self.through_class(cx, callee, at), at),
                None => match self.resolution(cx, callee) {
                    Some(Resolution::Declared(at)) => self.let_type(cx, at, args),
                    _ => Ty::unknown(self.unresolved(cx, callee)),
                },
            },
            // A method of an object's class, a function of an interface, or
            // one of those every array, string and enum has.
            ExprKind::Member { base, name } => match self.self_type(cx, *base) {
                Ty::Interface(interface) => self.interface_member(&interface, &name.text),
                base_ty => match self.member_of(cx, callee, &base_ty) {
                    Some((cx, at)) if self.is_function(at) => self.type_in(cx, at),
                    _ => match self.iterator_index(cx, *base, &name.text, args) {
                        Some(index) => index,
                        None => method_type(&base_ty, &name.text, None),
                    },
                },
            },
            // An object, or a covergroup, of the type it is given to.
            ExprKind::Keyword(NEW_KW) => Ty::unknown(Reason::Runtime),
            // `new[n](source)`, by itself a dynamic array of what `source`
            // holds.
            ExprKind::Select { base, .. }
                if matches!(hir[*base].kind, ExprKind::Keyword(NEW_KW)) =>
            {
                match positional(args, 0).map(|source| self.self_type(cx, source)) {
                    Some(Ty::Dynamic(array)) => dynamic(false, array.element.clone()),
                    Some(Ty::Array(array)) => dynamic(false, array.element.clone()),
                    source => types::derived(&source, Reason::Invalid),
                }
            }
            _ => Ty::unknown(Reason::Unmodelled(Construct::Method)),
        }
    }

    /// The type of a use of the `let` at `at`, given `args`: its expression's
    /// where each formal is of the type it is declared with, which what it
    /// is given is cast to, or if it has none, of what it is given.
    pub(super) fn let_type(&self, cx: Cx, at: SymbolRef, args: &[Arg]) -> Ty {
        match self.let_body(cx, at, args) {
            Ok(body) if DEPTH.get() < MAX_DEPTH => deeper(|| self.type_of(body, at.symbol)),
            Ok(_) => Ty::unknown(Reason::Budget),
            Err(reason) => Ty::unknown(reason),
        }
    }

    /// The body the `let` at `at` is typed in, given `args`: one for every
    /// use that gives its formals the same types, so that a `let` built of
    /// others does not type them again for each path to one.
    fn let_body(&self, cx: Cx, at: SymbolRef, args: &[Arg]) -> Result<BodyId, Reason> {
        let SymbolKind::Let { scope, ports, .. } = &self.design.symbol(at).kind else {
            return Err(self.uncallable(at));
        };
        let owner = self.owner(cx, at).ok_or_else(|| self.foreign(at))?;
        let hir = &self.design[at.file];
        let actuals = bind(hir, ports, args, self.design.names(cx.file));
        let mut types = Vec::new();
        for &port in ports {
            let SymbolKind::Port(Port { ty, default, .. }) = &hir[port].kind else {
                continue;
            };
            if !ty.is_untyped() {
                continue;
            }
            let actual = actuals.iter().find_map(|&(formal, actual)| match actual {
                Bound::Expr(actual) if formal == port => Some(actual),
                _ => None,
            });
            let ty = match (actual, default) {
                (Some(actual), _) => self.self_type(cx, actual),
                (None, Some(default)) => self.self_type(self.cx(owner), *default),
                (None, None) => return Err(Reason::Invalid),
            };
            match ty {
                Ty::Unknown(why) => return Err(why.reason()),
                ty => types.push((port, ty)),
            }
        }
        let mut lets = self.lets.shard(&(owner, at.symbol));
        let bodies = lets.entry((owner, at.symbol)).or_default();
        let same = |&body: &BodyId| {
            let given = &self.bodies.get(body.index()).given;
            (types.iter()).all(|(port, ty)| matches!(&given[port], Given::Type(it) if it == ty))
        };
        if let Some(&body) = bodies.iter().find(|body| same(body)) {
            return Ok(body);
        }
        let body = self.new_body(Body {
            file: at.file,
            scope: *scope,
            parent: Some(owner),
            given: (types.into_iter())
                .map(|(port, ty)| (port, Given::Type(ty)))
                .collect(),
            passed: Vec::new(),
        });
        bodies.push(body);
        Ok(body)
    }

    /// The body and the expression a use of a `let` stands for, if `expr`,
    /// written in `body`, is one.
    pub(crate) fn expanded(&self, body: BodyId, expr: ExprId) -> Option<(BodyId, ExprId)> {
        let cx = self.cx(body);
        let (name, args) = match &self.design[cx.file][expr].kind {
            ExprKind::Call { callee, args } => (*callee, &**args),
            _ => (expr, &[][..]),
        };
        let Some(Resolution::Declared(at)) = self.resolution(cx, name) else {
            return None;
        };
        let SymbolKind::Let { expr, .. } = self.design.symbol(at).kind else {
            return None;
        };
        Some((self.let_body(cx, at, args).ok()?, expr))
    }

    /// What `base.name(args)` returns where that is an iterator's index
    /// method: an index of the array's first dimension, or of the one
    /// `args` counts to.
    pub(super) fn iterator_index(
        &self,
        cx: Cx,
        base: ExprId,
        name: &str,
        args: &[Arg],
    ) -> Option<Ty> {
        let array = self.design.indexed(cx.file, base, name)?;
        let dimension = match positional(args, 0) {
            Some(dimension) => self.integer(cx, dimension),
            None => Ok(1),
        };
        Some(match dimension.map(|it| usize::try_from(it - 1)) {
            Ok(Ok(dimension)) => self.self_type(cx, array).index(dimension),
            Ok(Err(_)) => Ty::unknown(Reason::Invalid),
            Err(reason) => Ty::unknown(reason),
        })
    }

    /// The string `$sformatf` makes of `args`: the first a format, and the
    /// rest the values its specifiers write.
    pub(super) fn formatted(&self, cx: Cx, args: &[Arg]) -> Value {
        let format = match args.first() {
            Some(Arg::Positional(Some(first))) => self.eval_at(cx, *first, &Ty::String),
            _ => return Value::unknown(Reason::Invalid),
        };
        let Value::String(format) = format else {
            return value::derived([&format], Reason::Invalid);
        };
        let mut values = Vec::new();
        for arg in &args[1..] {
            match arg {
                Arg::Positional(Some(arg)) => values.push(self.eval_self(cx, *arg)),
                _ => return Value::unknown(Reason::Invalid),
            }
        }
        match sformatf(&format, &values) {
            Some(text) => Value::String(text),
            None => value::derived(&values, Reason::Unmodelled(Construct::FormatSpecifier)),
        }
    }

    pub(super) fn call(&self, cx: Cx, callee: ExprId, args: &[Arg]) -> Value {
        (self.called(cx, callee, args)).unwrap_or_else(Value::unknown)
    }

    /// Calls `callee`, and gives what it returns, which is unknown for a
    /// function run whose value is; why not, if sema does not run it.
    fn called(&self, cx: Cx, callee: ExprId, args: &[Arg]) -> Result<Value, Reason> {
        let hir = &self.design[cx.file];
        match &hir[callee].kind {
            ExprKind::System(name) => Ok(self.system(cx, name, args)),
            ExprKind::Name(_) | ExprKind::Scoped { .. } => match self.function(cx, callee) {
                Some(at) => {
                    let owner = self.owner(self.through_class(cx, callee, at), at);
                    self.run(cx, at, owner.ok_or_else(|| self.foreign(at))?, args)
                }
                None => Err(match self.resolution(cx, callee) {
                    Some(Resolution::Declared(at)) => self.uncallable(at),
                    _ => self.unresolved(cx, callee),
                }),
            },
            ExprKind::Member { base, name } => self.method(cx, *base, &name.text, args),
            ExprKind::Keyword(NEW_KW) => Err(Reason::Runtime),
            _ => Err(Reason::Unmodelled(Construct::Method)),
        }
    }

    /// What the built-in method `name` of `base` returns given `args`: an
    /// enum's, a dynamic array's or a queue's `size`, or one that adds or
    /// removes elements; why not, if sema does not run it.
    pub(super) fn method(
        &self,
        cx: Cx,
        base: ExprId,
        name: &str,
        args: &[Arg],
    ) -> Result<Value, Reason> {
        let ty = self.self_type(cx, base);
        match &ty {
            _ if name == "size" => match self.dynamic_size(cx, base) {
                Some(size) => Ok(Value::Bits(Bits::from_u64(32, true, size as u64))),
                None => Err(self.not_enum(ty)),
            },
            Ty::Dynamic(_) if resizes(name) => self.resized(cx, base, name, args),
            Ty::Packed(Packed {
                shape: Shape::Enum(_),
                ..
            }) => Ok(self.enum_method(cx, base, name, args)),
            _ => Err(self.not_enum(ty)),
        }
    }

    /// Runs the method `name` of `base`, a queue or a dynamic array the
    /// running function may write, that adds or removes elements, and gives
    /// what it returns, which is nothing but for a `pop`; why not, if sema
    /// does not run it.
    fn resized(&self, cx: Cx, base: ExprId, name: &str, args: &[Arg]) -> Result<Value, Reason> {
        let unmodelled = Reason::Unmodelled(Construct::Method);
        let Some(place) = self.place(cx, base) else {
            // A variable outside the function, or an element of a queue.
            return Err(self.eval_self(cx, base).reason().unwrap_or(unmodelled));
        };
        let Ty::Dynamic(dynamic) = &place.ty else {
            return Err(self.not_enum(place.ty));
        };
        // An argument may itself change the queue, `q.push_back(q.pop_front())`.
        let mut given = Vec::new();
        for (at, arg) in args.iter().enumerate() {
            let ty = match (name, at) {
                ("insert" | "delete", 0) => &Ty::INTEGER,
                _ => &dynamic.element,
            };
            match arg {
                Arg::Positional(Some(arg)) => given.push(self.eval_assign(cx, *arg, ty)),
                _ => return Err(unmodelled),
            }
        }
        let mut items = match self.read(cx, &place) {
            Value::Array(items) => items.to_vec(),
            // What was added to or removed from it, it stays unknown.
            unknown => return Ok(unknown),
        };
        let popped = resize(&mut items, dynamic, name, &given)?;
        // It is copied to be changed.
        copied(cx, items.len());
        self.write(cx, &place, Value::Array(items.into()));
        Ok(popped)
    }

    /// What `new[size](source)` gives an array of type `target`, of
    /// `element`s: what `source` holds, cut off at the size or followed by
    /// what an element holds before it is written.
    pub(super) fn new_array(
        &self,
        cx: Cx,
        size: ExprId,
        source: Option<ExprId>,
        target: &Ty,
        element: &Ty,
    ) -> Value {
        let size = match self.integer(cx, size).map(u64::try_from) {
            Ok(Ok(size @ 0..=ELEMENTS)) => size as usize,
            Ok(Ok(_)) => return Value::unknown(Reason::Budget),
            Ok(Err(_)) => return Value::unknown(Reason::Invalid),
            Err(reason) => return Value::unknown(reason),
        };
        let mut items = match source.map(|source| self.eval_assign(cx, source, target)) {
            Some(Value::Array(items)) => items.to_vec(),
            Some(source) => return value::derived([&source], Reason::Invalid),
            None => Vec::new(),
        };
        items.resize(size, initial(element));
        copied(cx, size);
        Value::Array(items.into())
    }

    /// Notes that `expr`, just evaluated to `value`, may have left a write
    /// to the running function's variables undone: it is unknown, so sema
    /// did not run all of it, and something in it writes.
    pub(super) fn lose(&self, cx: Cx, expr: ExprId, value: &Value) {
        if let (Some(run), Value::Unknown(why)) = (cx.run, value)
            && run.lost.get().is_none()
            && self.may_write(cx, expr)
        {
            run.lost.set(Some(why.reason()));
        }
    }

    /// Whether evaluating `expr` may write a variable of the running
    /// function: an assignment, an increment, a queue's `pop`, or a call
    /// that writes an argument back, as one sema does not evaluate may.
    fn may_write(&self, cx: Cx, expr: ExprId) -> bool {
        let hir = &self.design[cx.file];
        let is_let = |name: ExprId| {
            matches!(self.resolution(cx, name), Some(Resolution::Declared(at))
                if matches!(self.design.symbol(at).kind, SymbolKind::Let { .. }))
        };
        let writes = match &hir[expr].kind {
            ExprKind::Assign { .. }
            | ExprKind::Postfix { .. }
            | ExprKind::Unary {
                op: PLUS_PLUS | MINUS_MINUS,
                ..
            }
            | ExprKind::Constrained { .. } => true,
            // What a `let` stands for is not evaluated, and may write.
            ExprKind::Name(_) | ExprKind::Scoped { .. } => is_let(expr),
            // A method called without parentheses.
            ExprKind::Member { base, name } => {
                resizes(&name.text) && matches!(self.self_type(cx, *base), Ty::Dynamic(_))
            }
            ExprKind::Call { callee, .. } => match &hir[*callee].kind {
                ExprKind::System(name) => {
                    name.starts_with("$dist_")
                        || matches!(
                            &**name,
                            "$cast"
                                | "$sscanf"
                                | "$fscanf"
                                | "$fgets"
                                | "$fread"
                                | "$ferror"
                                | "$value$plusargs"
                                | "$random"
                        )
                }
                ExprKind::Member { base, name } => match self.self_type(cx, *base) {
                    Ty::Dynamic(_) => resizes(&name.text),
                    Ty::Packed(_) | Ty::Array(_) | Ty::String | Ty::Struct(_) => false,
                    // An associative array's `first`, or an object's.
                    _ => true,
                },
                // `new[n](source)`.
                ExprKind::Select { .. } => false,
                _ => (self.function(cx, *callee)).is_none_or(|at| !self.reads_only(at)),
            },
            _ => false,
        };
        let mut found = writes;
        hir.expr_children(expr, |node| {
            if let Node::Expr(child) = node {
                found = found || self.may_write(cx, child);
            }
        });
        found
    }

    /// Whether the function at `at` takes inputs alone.
    fn reads_only(&self, at: SymbolRef) -> bool {
        let hir = &self.design[at.file];
        let SymbolKind::Subroutine { ports, .. } = &hir[at.symbol].kind else {
            return false;
        };
        ports.iter().all(|&port| match &hir[port].kind {
            SymbolKind::Port(port) => port.direction.is_none_or(|it| it == INPUT_KW),
            _ => false,
        })
    }

    /// Why a call of `at`, no function sema runs, gives no value.
    fn uncallable(&self, at: SymbolRef) -> Reason {
        match self.design.symbol(at).kind {
            SymbolKind::Other(opaque) => Reason::Opaque(at.file, opaque),
            // A `let`, which is not evaluated.
            SymbolKind::Let { .. } => Reason::Unmodelled(Construct::Syntax(LET_DECL)),
            // A task, a sequence or a property, which return none.
            _ => Reason::Invalid,
        }
    }

    /// Why a method of a value of type `ty` that is no enum gives no value:
    /// an object's runs only as the design does, and sema evaluates no
    /// string's or array's but a dynamic one's `size`.
    fn not_enum(&self, ty: Ty) -> Reason {
        match ty {
            Ty::Unknown(why) => why.reason(),
            Ty::Class(_) | Ty::Interface(_) | Ty::Null => Reason::Runtime,
            _ => Reason::Unmodelled(Construct::Method),
        }
    }

    /// What the method `name` of `base`, a value of an enum type, returns
    /// given `args`; unknown for any other method or type. `num`, `first`
    /// and `last` ask only the type, so `base` need not be constant.
    fn enum_method(&self, cx: Cx, base: ExprId, name: &str, args: &[Arg]) -> Value {
        let ty = self.self_type(cx, base);
        let Ty::Packed(Packed {
            shape: Shape::Enum(enum_ty),
            ..
        }) = &ty
        else {
            return Value::unknown(self.not_enum(ty));
        };
        let members = &enum_ty.members;
        let value = |member: SymbolRef| self.symbol_value(cx, member);
        let empty = || Value::unknown(Reason::Invalid);
        match name {
            "num" => return Value::Bits(Bits::from_u64(32, true, members.len() as u64)),
            "first" => return members.first().map_or_else(empty, |&at| value(at)),
            "last" => return members.last().map_or_else(empty, |&at| value(at)),
            "next" | "prev" | "name" => {}
            _ => return Value::unknown(Reason::Invalid),
        }
        let own = self.eval_self(cx, base);
        let Value::Bits(own) = own else {
            return value::derived([&own], Reason::Invalid);
        };
        let mut place = None;
        for (index, &member) in members.iter().enumerate() {
            match value(member) {
                Value::Bits(bits) if bits.case_eq(&own) => {
                    place = Some(index);
                    break;
                }
                Value::Bits(_) => {}
                member => return value::derived([&member], Reason::Invalid),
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
            Some(steps) => {
                let steps = self.eval_at(cx, steps, &Ty::Packed(Packed::vector(32, false, false)));
                match steps.bits().map(Bits::to_u64) {
                    Some(Some(steps)) => steps,
                    _ => return value::derived([&steps], Reason::Invalid),
                }
            }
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
        match self.resolution(cx, callee) {
            Some(Resolution::Declared(at)) if self.is_function(at) => Some(at),
            _ => None,
        }
    }

    fn is_function(&self, at: SymbolRef) -> bool {
        matches!(
            self.design.symbol(at).kind,
            SymbolKind::Subroutine {
                keyword: FUNCTION_KW,
                ..
            }
        )
    }

    // ------------------------------------------------------ system functions

    pub(super) fn system_type(&self, cx: Cx, name: &str, args: &[Arg]) -> Ty {
        match name {
            _ if is_distribution(name) => Ty::INT,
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
            | "$system"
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
                None => Ty::unknown(Reason::Invalid),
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
                own => types::derived(&own, Reason::Invalid),
            },
            "$itor" | "$bitstoreal" | "$ln" | "$log10" | "$exp" | "$sqrt" | "$pow" | "$floor"
            | "$ceil" => Ty::REAL,
            "$realtobits" => Ty::Packed(Packed::vector(64, false, false)),
            "$sformatf" => Ty::String,
            _ => Ty::unknown(system_reason(name)),
        }
    }

    fn system(&self, cx: Cx, name: &str, args: &[Arg]) -> Value {
        let int = |value: u64| Value::Bits(Bits::from_u64(32, true, value));
        let first = positional(args, 0);
        match name {
            "$bits" => {
                let ty = first.map(|arg| self.type_or_expr(cx, arg));
                match ty.as_ref().and_then(Ty::bits) {
                    Some(bits) if bits <= i32::MAX as u64 => int(bits),
                    Some(_) => Value::unknown(Reason::Budget),
                    None => {
                        Value::unknown(ty.and_then(|ty| ty.reason()).unwrap_or(Reason::Invalid))
                    }
                }
            }
            "$size" | "$left" | "$right" | "$low" | "$high" | "$increment" => {
                // Of the dimension the second argument names, the first by
                // default.
                let dimension = match positional(args, 1) {
                    Some(dimension) => (self.integer(cx, dimension))
                        .and_then(|n| u32::try_from(n).map_err(|_| Reason::Invalid)),
                    None => Ok(1),
                };
                // A dynamic array or a queue counts up from 0, however
                // many elements it holds.
                let size = first.and_then(|arg| self.dynamic_size(cx, arg));
                if let (Ok(1), Some(size)) = (dimension, size) {
                    let value = match name {
                        "$size" => size as i64,
                        "$left" | "$low" => 0,
                        "$right" | "$high" => size as i64 - 1,
                        _ => -1,
                    };
                    return Value::Bits(Bits::from_i64(32, true, value));
                }
                let n = match dimension {
                    Ok(n) => n,
                    Err(reason) => return Value::unknown(reason),
                };
                let ty = first.map(|arg| self.type_or_expr(cx, arg));
                let Some((left, right)) = ty.as_ref().and_then(|ty| ty.dimension(n)) else {
                    return Value::unknown(
                        ty.and_then(|ty| ty.reason()).unwrap_or(Reason::Invalid),
                    );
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
            _ => {
                let given: Vec<Value> = (0..args.len())
                    .map_while(|at| positional(args, at))
                    .map(|arg| self.eval_self(cx, arg))
                    .collect();
                (computed(name, &given)).unwrap_or_else(|| Value::unknown(system_reason(name)))
            }
        }
    }

    // ---------------------------------------------------- constant functions

    /// Runs the function at `at`, which `owner` declares, its arguments
    /// `args` evaluated in `cx`, and gives what it returns; why not, if a
    /// constant function may not do what it does or sema cannot run it.
    fn run(&self, cx: Cx, at: SymbolRef, owner: BodyId, args: &[Arg]) -> Result<Value, Reason> {
        let hir = &self.design[at.file];
        let SymbolKind::Subroutine {
            scope,
            ports,
            body,
            prototype,
            ..
        } = &self.design.symbol(at).kind
        else {
            return Err(Reason::Invalid);
        };
        // Foreign code, which only running calls.
        if *prototype {
            return Err(Reason::Runtime);
        }
        if DEPTH.get() >= MAX_DEPTH {
            // Nor may its callers go on: with two calls in each, they would
            // soon be here again, until the budget is spent.
            if let Some(steps) = cx.steps {
                steps.set(0);
            }
            return Err(Reason::Budget);
        }
        // An argument a constant function writes back is not constant.
        if !self.reads_only(at) {
            return Err(Reason::Runtime);
        }
        let run = Run {
            function: Some(at.symbol),
            locals: Default::default(),
            lost: Default::default(),
        };
        let budget = Cell::new(MAX_STEPS);
        let callee = Cx {
            body: owner,
            file: at.file,
            run: Some(&run),
            kept: None,
            steps: Some(cx.steps.unwrap_or(&budget)),
        };
        // A function may call others before it runs a statement.
        if !self.tick(callee) {
            return Err(Reason::Budget);
        }

        let given = bind(hir, ports, args, self.design.names(cx.file));
        let mut bound = FxHashMap::default();
        for &port in ports {
            let SymbolKind::Port(declared) = &hir[port].kind else {
                return Err(Reason::Invalid);
            };
            let given = given.iter().find_map(|&(it, given)| match given {
                Bound::Expr(value) if it == port => Some(value),
                _ => None,
            });
            let ty = self.type_of(owner, port);
            let value = match given {
                Some(value) => self.eval_assign(cx, value, &ty),
                None => match declared.default {
                    Some(default) => deeper(|| self.eval_assign(callee, default, &ty)),
                    None => return Err(Reason::Invalid),
                },
            };
            bound.insert(port, value);
        }
        let returns = self.type_of(owner, at.symbol);
        bound.insert(at.symbol, initial(&returns));
        *run.locals.borrow_mut() = bound;
        let flow = deeper(|| {
            self.declare(callee, *scope)?;
            Ok(self.block(callee, body))
        })?;
        // A first value may have spent the budget, which a body without a
        // statement does not notice.
        if !self.tick(callee) {
            return Err(Reason::Budget);
        }
        if let Some(reason) = run.lost.get() {
            return Err(reason);
        }
        let value = match flow {
            Flow::Return(Some(value)) => value,
            Flow::Next | Flow::Return(None) => run.locals.borrow()[&at.symbol].clone(),
            Flow::Break | Flow::Continue => return Err(Reason::Invalid),
            Flow::Stop(reason) => return Err(reason),
        };
        Ok(convert(value, &returns))
    }

    /// Gives each variable `scope` declares its initial value; why not for
    /// an associative array, whose entries have none to write or read.
    fn declare(&self, cx: Cx, scope: ScopeId) -> Result<(), Reason> {
        let hir = &self.design[cx.file];
        let Some(run) = cx.run else {
            return Ok(());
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
            if let Ty::Associative(_) = ty {
                return Err(Reason::Unmodelled(Construct::AssociativeArray));
            }
            let value = match data.init {
                Some(init) => self.eval_assign(cx, init, &ty),
                None => initial(&ty),
            };
            run.locals.borrow_mut().insert(*symbol, value);
        }
        Ok(())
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
            return Flow::Stop(Reason::Budget);
        }
        let hir = &self.design[cx.file];
        match &hir[stmt].kind {
            StmtKind::Empty => Flow::Next,
            StmtKind::Expr(expr) => match self.effect(cx, *expr) {
                Ok(()) => Flow::Next,
                Err(reason) => Flow::Stop(reason),
            },
            StmtKind::Block {
                scope,
                join: None,
                stmts,
            } => match self.declare(cx, *scope) {
                Ok(()) => self.block(cx, stmts),
                Err(reason) => Flow::Stop(reason),
            },
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => match holds(&self.eval_self(cx, *condition)) {
                Ok(Bit::One) => self.exec_opt(cx, *then_branch),
                // An unknown condition takes the `else`.
                Ok(_) => self.exec_opt(cx, *else_branch),
                Err(reason) => Flow::Stop(reason),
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
                if let Err(reason) = self.declare(cx, header.scope) {
                    return Flow::Stop(reason);
                }
                for &init in &header.init {
                    if let Err(reason) = self.effect(cx, init) {
                        return Flow::Stop(reason);
                    }
                }
                loop {
                    if let Some(condition) = header.condition {
                        match holds(&self.eval_self(cx, condition)) {
                            Ok(Bit::One) => {}
                            Ok(_) => return Flow::Next,
                            Err(reason) => return Flow::Stop(reason),
                        }
                    }
                    match self.iteration(cx, *body) {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => return Flow::Next,
                        flow => return flow,
                    }
                    for &step in &header.step {
                        if let Err(reason) = self.effect(cx, step) {
                            return Flow::Stop(reason);
                        }
                    }
                }
            }
            StmtKind::Foreach { scope, array, body } => {
                // The variable of each dimension up to the last one walked,
                // `None` where its position is left empty.
                let mut dims = Vec::new();
                for member in &hir[*scope].members {
                    if let Member::Declare(symbol) = member
                        && let SymbolKind::Variable(Data {
                            ty:
                                Type {
                                    kind: TypeKind::Index { dim, .. },
                                    ..
                                },
                            ..
                        }) = &hir[*symbol].kind
                    {
                        dims.resize(*dim, None);
                        dims.push(Some(*symbol));
                    }
                }
                let ty = self.self_type(cx, *array);
                let value = self.eval_self(cx, *array);
                match self.foreach(cx, &ty, &value, &dims, *body) {
                    Flow::Break | Flow::Continue => Flow::Next,
                    flow => flow,
                }
            }
            StmtKind::Loop {
                keyword,
                condition,
                body,
            } => self.repeat(cx, *keyword, *condition, *body),
            StmtKind::Return(value) => {
                let Some(function) = cx.run.and_then(|run| run.function) else {
                    return Flow::Stop(Reason::Invalid);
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
            StmtKind::Opaque(opaque) => Flow::Stop(Reason::Opaque(cx.file, *opaque)),
            // A wait, a fork, an event: what a constant function may not do.
            StmtKind::Timed { .. }
            | StmtKind::Wait { .. }
            | StmtKind::Trigger(_)
            | StmtKind::Block { join: Some(_), .. } => Flow::Stop(Reason::Runtime),
            _ => Flow::Stop(Reason::Unmodelled(Construct::Statement)),
        }
    }

    /// One pass through a loop's body, which takes a step even if empty.
    fn iteration(&self, cx: Cx, body: Option<StmtId>) -> Flow {
        if !self.tick(cx) {
            return Flow::Stop(Reason::Budget);
        }
        self.exec_opt(cx, body)
    }

    /// A `foreach` over the dimensions of `ty` that `dims` walks, the first
    /// the outermost, each from its left bound to its right: `value` is the
    /// array's, whose size is a dynamic array's, a queue's or a string's
    /// bounds. A position left empty is not iterated, so what it holds has
    /// no one size.
    fn foreach(
        &self,
        cx: Cx,
        ty: &Ty,
        value: &Value,
        dims: &[Option<SymbolId>],
        body: Option<StmtId>,
    ) -> Flow {
        let Some((&variable, dims)) = dims.split_first() else {
            return self.iteration(cx, body);
        };
        let (left, right, element) = match (ty, value) {
            (Ty::Array(array), _) => (array.left, array.right, array.element.clone()),
            (Ty::Packed(packed), _) => match packed.range() {
                Some((left, right)) => (left, right, Ty::Packed(packed.element())),
                None => return Flow::Stop(Reason::Invalid),
            },
            (Ty::Dynamic(dynamic), Value::Array(items)) => {
                (0, items.len() as i64 - 1, dynamic.element.clone())
            }
            (Ty::String, Value::String(text)) => (
                0,
                text.len() as i64 - 1,
                Ty::Packed(Packed::vector(8, true, false)),
            ),
            (Ty::Unknown(unknown), _) => return Flow::Stop(unknown.reason()),
            (Ty::Dynamic(_) | Ty::Associative(_) | Ty::String, value) => {
                return Flow::Stop(value.reason().unwrap_or(Reason::Invalid));
            }
            _ => return Flow::Stop(Reason::Invalid),
        };
        let Some(variable) = variable else {
            let sizeless = Value::unknown(Reason::Unmodelled(Construct::Statement));
            return self.foreach(cx, &element, &sizeless, dims, body);
        };
        // An empty dynamic array, queue or string has its right bound -1.
        if right < left && matches!(ty, Ty::Dynamic(_) | Ty::String) {
            return Flow::Next;
        }
        let Some(run) = cx.run else {
            return Flow::Stop(Reason::Invalid);
        };
        let step = if left <= right { 1 } else { -1 };
        for at in 0..=left.abs_diff(right) {
            let index = left + step * at as i64;
            let index = Value::Bits(Bits::from_i64(32, true, index));
            run.locals.borrow_mut().insert(variable, index);
            // Only an unpacked array's elements are values of their own.
            let element_value = match value {
                Value::Array(items) => match items.get(at as usize) {
                    Some(item) => item.clone(),
                    None => Value::unknown(Reason::Invalid),
                },
                value => value.clone(),
            };
            match self.foreach(cx, &element, &element_value, dims, body) {
                Flow::Next | Flow::Continue => {}
                flow => return flow,
            }
        }
        Flow::Next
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
                count => return Flow::Stop(count.reason().unwrap_or(Reason::Invalid)),
            },
            _ => None,
        };
        let condition_holds = |cx: Cx| match condition {
            Some(condition) => holds(&self.eval_self(cx, condition)),
            None => Ok(Bit::One),
        };
        let mut first = keyword == DO_KW;
        loop {
            match &mut count {
                Some(0) => return Flow::Next,
                Some(count) => *count -= 1,
                None if first => first = false,
                None => match condition_holds(cx) {
                    Ok(Bit::One) => {}
                    Ok(_) => return Flow::Next,
                    Err(reason) => return Flow::Stop(reason),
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
            return Flow::Stop(Reason::Runtime);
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
                        Ok(Bit::One) => return self.exec_opt(cx, item.body),
                        Ok(_) => continue,
                        Err(reason) => return Flow::Stop(reason),
                    }
                }
                match self.case_matches(cx, keyword, &selector, label, &ty) {
                    Ok(true) => return self.exec_opt(cx, item.body),
                    Ok(false) => {}
                    Err(reason) => return Flow::Stop(reason),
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
    ) -> Result<bool, Reason> {
        let label = self.eval_at(cx, label, ty);
        Ok(match (selector, &label) {
            (Value::Bits(selector), Value::Bits(label)) => match keyword {
                CASEZ_KW => selector.casez_eq(label),
                CASEX_KW => selector.casex_eq(label),
                _ => selector.case_eq(label),
            },
            (Value::Real(selector), Value::Real(label)) => selector == label,
            (Value::String(selector), Value::String(label)) => selector == label,
            _ => return Err(value::cause([selector, &label], Reason::Invalid)),
        })
    }

    /// Runs `expr`, a statement, for its effect; why not, if a constant
    /// function may not or sema cannot.
    pub(super) fn effect(&self, cx: Cx, expr: ExprId) -> Result<(), Reason> {
        let hir = &self.design[cx.file];
        // What writes outside the function, or what sema cannot place.
        let placed = |placed: bool| placed.then_some(()).ok_or(Reason::Runtime);
        match &hir[expr].kind {
            ExprKind::Assign { op, lhs, rhs, .. } => {
                placed(self.assign(cx, *op, *lhs, *rhs).is_some())
            }
            ExprKind::Unary {
                op: op @ (PLUS_PLUS | MINUS_MINUS),
                operand,
            }
            | ExprKind::Postfix { op, operand } => {
                placed(self.step(cx, *operand, *op, true).is_some())
            }
            ExprKind::Call { callee, args } => match &hir[*callee].kind {
                // Messages change nothing; a fatal one ends elaboration.
                ExprKind::System(name) => {
                    if !matches!(&**name, "$display" | "$write" | "$info" | "$warning") {
                        return Err(system_reason(name));
                    }
                    for arg in args {
                        if let Arg::Positional(Some(arg)) = arg {
                            self.eval_self(cx, *arg);
                        }
                    }
                    Ok(())
                }
                _ => self.called(cx, *callee, args).map(drop),
            },
            // A method called without parentheses, `q.delete;`.
            ExprKind::Member { base, name } => self.method(cx, *base, &name.text, &[]).map(drop),
            // A call for its effect alone, `void'(f())`.
            ExprKind::Cast { ty, operand }
                if matches!(hir[*ty].kind, ExprKind::Keyword(VOID_KW))
                    && matches!(
                        hir[*operand].kind,
                        ExprKind::Call { .. } | ExprKind::Member { .. }
                    ) =>
            {
                self.effect(cx, *operand)
            }
            ExprKind::Opaque(opaque) => Err(Reason::Opaque(cx.file, *opaque)),
            _ => Err(Reason::Unmodelled(Construct::Statement)),
        }
    }
}

/// Takes what copying an array of `count` elements costs out of the running
/// function's budget, which a loop that fills a long one pays each time.
fn copied(cx: Cx, count: usize) {
    if let Some(steps) = cx.steps {
        steps.set(steps.get().saturating_sub(count as u32 / 16));
    }
}

/// Runs the method `name` of `items`, what a dynamic array or a queue of type
/// `dynamic` holds, that adds or removes some, and gives the one it removes,
/// or for any other method what an element holds at first.
pub fn resize(
    items: &mut Vec<Value>,
    dynamic: &DynamicTy,
    name: &str,
    given: &[Value],
) -> Result<Value, Reason> {
    // An index outside the queue, or with an unknown bit, changes nothing.
    let index = |index: &Value, end: usize| match index {
        Value::Unknown(why) => Err(why.reason()),
        index => Ok((whole(index).ok())
            .and_then(|index| usize::try_from(index).ok())
            .filter(|&index| index < end)),
    };
    let unmodelled = Reason::Unmodelled(Construct::Method);
    let mut popped = None;
    match (name, given) {
        ("delete", []) => items.clear(),
        _ if !dynamic.queue => return Err(unmodelled),
        ("delete", [at]) => {
            if let Some(at) = index(at, items.len())? {
                items.remove(at);
            }
        }
        ("insert", [at, item]) => {
            if let Some(at) = index(at, items.len() + 1)? {
                items.insert(at, item.clone());
            }
        }
        ("push_front", [item]) => items.insert(0, item.clone()),
        ("push_back", [item]) => items.push(item.clone()),
        ("pop_front", []) if !items.is_empty() => popped = Some(items.remove(0)),
        ("pop_back", []) => popped = items.pop(),
        ("pop_front", []) => {}
        _ => return Err(unmodelled),
    }
    items.truncate(dynamic.limit.unwrap_or(items.len()));
    if items.len() as u64 > ELEMENTS {
        return Err(Reason::Budget);
    }
    // An empty queue gives what reading past its end does.
    Ok(popped.unwrap_or_else(|| initial(&dynamic.element)))
}

/// Whether the method `name` of a queue or a dynamic array adds or removes
/// elements.
fn resizes(name: &str) -> bool {
    matches!(
        name,
        "push_front" | "push_back" | "pop_front" | "pop_back" | "insert" | "delete"
    )
}

/// What the built-in method `name` of a value of type `base` returns: an
/// enum's, a string's or an unpacked array's, whose `with` expression, if
/// it has one, is of type `with`.
pub(crate) fn method_type(base: &Ty, name: &str, with: Option<Ty>) -> Ty {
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
        // The others that add or remove elements return nothing.
        (Ty::Dynamic(array), _) if resizes(name) && (array.queue || name == "delete") => {
            Ty::unknown(Reason::Invalid)
        }
        (Ty::Associative(_), "num" | "size" | "exists" | "first" | "last" | "next" | "prev") => {
            Ty::INT
        }
        // As many elements at the same indices, each what `with` gives.
        (Ty::Array(array), "map") => mapped(with, |element| {
            Ty::Array(Arc::new(ArrayTy { element, ..**array }))
        }),
        (Ty::Dynamic(array), "map") => mapped(with, |element| {
            Ty::Dynamic(Arc::new(DynamicTy { element, ..**array }))
        }),
        (Ty::Associative(array), "map") => mapped(with, |element| {
            let index = array.index.clone();
            Ty::Associative(Arc::new(AssociativeTy { index, element }))
        }),
        (Ty::Array(array), _) => array_method_type(&array.element, base.index(0), name, with),
        (Ty::Dynamic(array), _) => array_method_type(&array.element, base.index(0), name, with),
        (Ty::Associative(array), _) => array_method_type(&array.element, base.index(0), name, with),
        // Whether a random variable is active.
        (Ty::Packed(_), "rand_mode") => Ty::INT,
        (Ty::Unknown(why), _) => Ty::Unknown(*why),
        (Ty::Class(_) | Ty::Null, _) => Ty::unknown(Reason::Runtime),
        _ => Ty::unknown(Reason::Unmodelled(Construct::Method)),
    }
}

/// An unbounded queue, or a dynamic array, of `element`s.
fn dynamic(queue: bool, element: Ty) -> Ty {
    Ty::Dynamic(Arc::new(DynamicTy {
        queue,
        limit: None,
        element,
    }))
}

/// The array `map` makes of elements of type `with`, which it must have.
fn mapped(with: Option<Ty>, array: impl FnOnce(Ty) -> Ty) -> Ty {
    match with {
        Some(element) => array(element),
        None => Ty::unknown(Reason::Invalid),
    }
}

/// What the method `name` of an unpacked array of `element`s, indexed by
/// `index`, returns, its `with` expression of type `with`. A reduction is of
/// the values `with` gives, the others of the array's own elements.
fn array_method_type(element: &Ty, index: Ty, name: &str, with: Option<Ty>) -> Ty {
    let queue = |element: Ty| dynamic(true, element);
    match name {
        "sum" | "product" | "and" | "or" | "xor" => with.unwrap_or_else(|| element.clone()),
        "min" | "max" | "unique" | "find" | "find_first" | "find_last" => queue(element.clone()),
        "find_index" | "find_first_index" | "find_last_index" | "unique_index" => queue(index),
        // These return nothing.
        "reverse" | "sort" | "rsort" | "shuffle" => Ty::unknown(Reason::Invalid),
        _ => Ty::unknown(Reason::Unmodelled(Construct::Method)),
    }
}

/// What the system function `name` gives of the values `given` alone, as
/// `$clog2` does; `None` for any that asks more than these.
pub fn computed(name: &str, given: &[Value]) -> Option<Value> {
    let int = |value: u64| Value::Bits(Bits::from_u64(32, true, value));
    let value = || (given.first().cloned()).unwrap_or(Value::unknown(Reason::Invalid));
    // What an argument that is no number gives.
    let unknown = |value: Value| value::derived([&value], Reason::Invalid);
    let real = || match value() {
        Value::Real(real) => Ok(real),
        Value::Bits(bits) => Ok(bits.to_f64()),
        value => Err(unknown(value)),
    };
    Some(match name {
        "$clog2" => match value() {
            Value::Bits(bits) if bits.has_unknown() => Value::Bits(Bits::filled(32, true, Bit::X)),
            Value::Bits(bits) => {
                let bits = bits.with_signed(false);
                let one = Bits::from_u64(bits.width(), false, 1);
                match bits.truth() == Bit::Zero || bits == one {
                    true => int(0),
                    false => int(u64::from(bits.sub(&one).needed())),
                }
            }
            Value::Real(real) => int(Bits::from_f64(64, false, real).to_u64().map_or(0, |value| {
                if value <= 1 {
                    0
                } else {
                    u64::from(64 - (value - 1).leading_zeros())
                }
            })),
            value => unknown(value),
        },
        "$signed" | "$unsigned" => match value() {
            Value::Bits(bits) => Value::Bits(bits.with_signed(name == "$signed")),
            value => unknown(value),
        },
        "$countones" => match value() {
            Value::Bits(bits) => int(bits.count_ones()),
            value => unknown(value),
        },
        "$onehot" | "$onehot0" => match value() {
            Value::Bits(bits) if bits.has_unknown() => Value::Bits(Bits::bit_value(Bit::X)),
            Value::Bits(bits) => {
                let ones = bits.count_ones();
                let hot = ones == 1 || (name == "$onehot0" && ones == 0);
                Value::Bits(Bits::bit_value(Bit::from(hot)))
            }
            value => unknown(value),
        },
        "$isunknown" => match value() {
            Value::Bits(bits) => Value::Bits(Bits::bit_value(Bit::from(bits.has_unknown()))),
            value => unknown(value),
        },
        "$rtoi" => match real() {
            Ok(real) => Value::Bits(Bits::from_f64(32, true, real.trunc())),
            Err(unknown) => unknown,
        },
        "$itor" => real().map_or_else(|unknown| unknown, Value::Real),
        "$realtobits" => match real() {
            Ok(real) => Value::Bits(Bits::from_u64(64, false, real.to_bits())),
            Err(unknown) => unknown,
        },
        "$bitstoreal" => match value() {
            Value::Bits(bits) => match bits.resize(64).to_u64() {
                Some(raw) => Value::Real(f64::from_bits(raw)),
                None => Value::unknown(Reason::Invalid),
            },
            value => unknown(value),
        },
        "$ln" | "$log10" | "$exp" | "$sqrt" | "$floor" | "$ceil" => match real() {
            Ok(real) => Value::Real(match name {
                "$ln" => real.ln(),
                "$log10" => real.log10(),
                "$exp" => real.exp(),
                "$sqrt" => real.sqrt(),
                "$floor" => real.floor(),
                _ => real.ceil(),
            }),
            Err(unknown) => unknown,
        },
        "$pow" => {
            let base = match real() {
                Ok(base) => base,
                Err(unknown) => return Some(unknown),
            };
            let exponent = match given.get(1) {
                Some(Value::Real(real)) => *real,
                Some(Value::Bits(bits)) => bits.to_f64(),
                Some(exponent) => return Some(unknown(exponent.clone())),
                None => return Some(Value::unknown(Reason::Invalid)),
            };
            Value::Real(base.powf(exponent))
        }
        _ => return None,
    })
}

/// Why the system function `name` gives no value: one that reads the
/// simulation, its time, its files, its random numbers or its plusargs, one
/// that runs a command, or one sema does not evaluate.
pub(super) fn system_reason(name: &str) -> Reason {
    match name {
        _ if is_distribution(name) => Reason::Runtime,
        "$random" | "$urandom" | "$urandom_range" | "$system" | "$time" | "$stime"
        | "$realtime" | "$fopen" | "$feof" | "$ferror" | "$fgetc" | "$fgets" | "$fscanf"
        | "$sscanf" | "$fread" | "$ftell" | "$test$plusargs" | "$value$plusargs" | "$sampled"
        | "$past" | "$rose" | "$fell" | "$stable" | "$changed" | "$cast" => Reason::Runtime,
        _ => Reason::Unmodelled(Construct::SystemFunction),
    }
}

/// Whether the system function `name` draws from a probability distribution.
fn is_distribution(name: &str) -> bool {
    matches!(
        name,
        "$dist_uniform"
            | "$dist_normal"
            | "$dist_exponential"
            | "$dist_poisson"
            | "$dist_chi_square"
            | "$dist_t"
            | "$dist_erlang"
    )
}

/// The `index`th positional argument.
fn positional(args: &[Arg], index: usize) -> Option<ExprId> {
    match args.get(index)? {
        Arg::Positional(value) => *value,
        _ => None,
    }
}

/// What `value` is as a condition, or why it is none.
fn holds(value: &Value) -> Result<Bit, Reason> {
    truth(value).ok_or_else(|| value::cause([value], Reason::Invalid))
}

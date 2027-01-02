//! What an expression gives as it runs, and what it writes.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use astli_sema::ops::{self, Site, Step as Into};
use astli_sema::{Bit, Bits, Ty, Value};
use astli_syntax::SyntaxKind::{self, *};

use super::code::*;
use super::objects::find;
use super::run::{Activation, Runs, World, mixed};
use super::translate::whole;

/// The variables of a call, a block or a process.
#[derive(Debug)]
pub struct Frame {
    pub values: RefCell<Vec<Value>>,
    /// What each `ref` among them stands for.
    pub refs: RefCell<Vec<(u32, At)>>,
    pub up: Option<Rc<Frame>>,
}

impl Frame {
    pub fn new(size: u32, up: Option<Rc<Frame>>) -> Rc<Frame> {
        Rc::new(Frame {
            values: RefCell::new(vec![Value::Real(0.0); size as usize]),
            refs: RefCell::default(),
            up,
        })
    }
}

#[derive(Debug, Clone)]
pub enum Slot {
    Cell(usize),
    Frame(Rc<Frame>, u32),
}

/// Where a place is, its indices known.
#[derive(Debug, Clone)]
pub struct At {
    pub slot: Slot,
    steps: Vec<Into>,
    /// Whether an index is past the end or unknown: nothing is there.
    outside: bool,
    /// Whether it is an element of a queue, which may be the one after its
    /// last.
    grows: bool,
    /// The elements that an associative array is given if something is written
    /// there: after how many of the steps, and the key and what it starts as.
    adds: Vec<(usize, Value)>,
    /// The object that it is in, which is there for as long.
    object: Option<Arc<usize>>,
}

impl At {
    fn new(slot: Slot) -> At {
        At {
            slot,
            steps: Vec::new(),
            outside: false,
            grows: false,
            adds: Vec::new(),
            object: None,
        }
    }

    /// All of a variable that is there from begin to end, or of an object.
    fn cell(&self) -> Option<usize> {
        match self.slot {
            Slot::Cell(cell) => Some(cell),
            Slot::Frame(..) => None,
        }
    }
}

/// Where a piece of code runs.
#[derive(Clone, Copy)]
pub struct Cx<'c> {
    pub codes: &'c [Code],
    pub at: &'c Activation,
}

impl World {
    pub fn slot(&self, cx: Cx, var: Var) -> At {
        let frame = |up: u32| {
            let mut frame = &cx.at.frame;
            for _ in 0..up {
                frame = frame.up.as_ref().expect("a frame around it");
            }
            frame
        };
        let slot = match var {
            Var::Module(at) => Slot::Cell(cx.at.base + at as usize),
            Var::Global(at) => Slot::Cell(self.globals + at as usize),
            Var::Far(at) => Slot::Cell(self.far[&(cx.at.base, at)]),
            Var::Local { up, at } => Slot::Frame(frame(up).clone(), at),
            Var::Ref { up, at } => {
                let refs = frame(up).refs.borrow();
                let found = refs.iter().find(|it| it.0 == at);
                return found.expect("a `ref` is given something").1.clone();
            }
        };
        At::new(slot)
    }

    /// Shows `f` a variable, if that is no `ref`.
    #[inline]
    pub fn look<T>(&self, cx: Cx, var: Var, f: impl FnOnce(&Value) -> T) -> Option<T> {
        Some(match var {
            Var::Module(at) => f(&self.cells[cx.at.base + at as usize].value),
            Var::Global(at) => f(&self.cells[self.globals + at as usize].value),
            Var::Far(at) => f(&self.cells[self.far[&(cx.at.base, at)]].value),
            Var::Local { up, at } => {
                let mut frame = &cx.at.frame;
                for _ in 0..up {
                    frame = frame.up.as_ref().expect("a frame around it");
                }
                f(&frame.values.borrow()[at as usize])
            }
            Var::Ref { .. } => return None,
        })
    }

    fn change_local<T>(&self, cx: Cx, var: Var, f: impl FnOnce(&mut Value) -> T) -> T {
        let Var::Local { up, at } = var else {
            unreachable!("only a local variable is changed so");
        };
        let mut frame = &cx.at.frame;
        for _ in 0..up {
            frame = frame.up.as_ref().expect("a frame around it");
        }
        f(&mut frame.values.borrow_mut()[at as usize])
    }

    /// Where `place` is, up to the first of its steps that only gives a value:
    /// how many come before that.
    fn at(&mut self, cx: Cx, place: &Place) -> (At, usize) {
        self.at_through(cx, place, &mut Vec::new())
    }

    /// As that, with the handles on the way, if they are variables that are
    /// there from begin to end or of objects.
    fn at_through(&mut self, cx: Cx, place: &Place, through: &mut Vec<usize>) -> (At, usize) {
        let mut at = self.slot(cx, place.var);
        for (done, walk) in place.walk.iter().enumerate() {
            let step = match walk {
                Walk::Bits {
                    index,
                    base,
                    slope,
                    width,
                } => self.index(cx, index).map(|index| Into::Bits {
                    offset: base + slope * index,
                    width: *width,
                }),
                Walk::Element {
                    index,
                    base,
                    slope,
                    grows,
                } => {
                    at.grows = *grows;
                    let index = self.index(cx, index).map(|index| base + slope * index);
                    index.map(Into::Element)
                }
                Walk::Member(index) => Some(Into::Member(*index)),
                Walk::Field(field) => {
                    through.extend(at.cell());
                    let handle = self.read(&at).unwrap_or(Value::Handle(None));
                    match self.field(&handle, *field) {
                        Some((object, cell)) => {
                            at = At::new(Slot::Cell(cell));
                            at.object = Some(object);
                            continue;
                        }
                        None => None,
                    }
                }
                Walk::Key(key, first) => match self.eval(cx, key) {
                    Value::Bits(bits) if bits.has_unknown() => None,
                    key => {
                        let held = match at.adds.is_empty() {
                            true => self.read(&at),
                            false => None,
                        };
                        let found = match &held {
                            Some(Value::Array(items)) => find(items, &key),
                            _ => Err(0),
                        };
                        if found.is_err() {
                            let new = Value::Struct([key, first.clone()].into());
                            at.adds.push((at.steps.len(), new));
                        }
                        let (Ok(place) | Err(place)) = found;
                        at.steps.push(Into::Element(place as i64));
                        Some(Into::Member(1))
                    }
                },
                Walk::Slice { .. } | Walk::Between(..) | Walk::Character(_) => return (at, done),
            };
            match step {
                Some(step) => at.steps.push(step),
                None => at.outside = true,
            }
        }
        (at, place.walk.len())
    }

    pub fn place(&mut self, cx: Cx, place: &Place) -> At {
        self.at(cx, place).0
    }

    fn index(&mut self, cx: Cx, index: &Expr) -> Option<i64> {
        match index {
            Expr::Const(value) => whole(value),
            Expr::Word(of) => match self.word(cx, of) {
                Some(word) => word.whole(),
                None => whole(&self.eval(cx, of)),
            },
            index => whole(&self.eval(cx, index)),
        }
    }

    /// What is at a place, with `f` shown all of its variable.
    fn held<T>(&self, slot: &Slot, f: impl FnOnce(&Value) -> T) -> T {
        match slot {
            Slot::Cell(at) => f(&self.cells[*at].value),
            Slot::Frame(frame, at) => f(&frame.values.borrow()[*at as usize]),
        }
    }

    /// The variables that decide what is at a place, each of which may be
    /// waited for.
    pub fn watched(&mut self, cx: Cx, place: &Place, cells: &mut Vec<usize>) {
        let (at, _) = self.at_through(cx, place, cells);
        cells.extend(at.cell());
    }

    pub fn read(&self, at: &At) -> Option<Value> {
        match at.outside || !at.adds.is_empty() {
            true => None,
            false => self.held(&at.slot, |value| part(value, &at.steps)),
        }
    }

    /// Gives a place a value that nobody is told of.
    pub fn poke(&mut self, at: &At, value: Value) {
        match &at.slot {
            _ if at.outside || !at.adds.is_empty() => {}
            Slot::Cell(place) => ops::put(&mut self.cells[*place].value, &at.steps, value),
            Slot::Frame(frame, place) => {
                let held = &mut frame.values.borrow_mut()[*place as usize];
                ops::put(held, &at.steps, value);
            }
        }
    }

    pub fn set(&mut self, codes: &[Code], at: &At, value: Value) {
        if at.outside {
            return;
        }
        if let Value::Unknown(why) = value {
            self.fail(format!("a value astli does not know ({:?})", why.reason()));
            return;
        }
        match &at.slot {
            Slot::Frame(frame, place) => {
                let mut values = frame.values.borrow_mut();
                add(&mut values[*place as usize], at);
                if at.grows {
                    append(&mut values[*place as usize], &at.steps, &value);
                }
                ops::put(&mut values[*place as usize], &at.steps, value);
            }
            &Slot::Cell(place) => {
                let cell = &mut self.cells[place];
                let is_same = match at.steps.is_empty() {
                    true => cell.value == value,
                    false if !at.adds.is_empty() => false,
                    false => part(&cell.value, &at.steps).is_some_and(|it| same(&it, &value)),
                };
                if is_same {
                    return;
                }
                add(&mut cell.value, at);
                if at.grows {
                    append(&mut cell.value, &at.steps, &value);
                }
                ops::put(&mut cell.value, &at.steps, value);
                self.changed(codes, place);
            }
        }
    }

    pub fn assign(&mut self, cx: Cx, target: &Target, value: Value) {
        match target {
            Target::Place(place) => {
                let at = self.place(cx, place);
                self.set(cx.codes, &at, value);
            }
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
                    self.assign(cx, part, value);
                }
            }
        }
    }

    pub fn truth(&mut self, cx: Cx, expr: &Expr) -> Bit {
        if let Some(truth) = self.word_truth(cx, expr) {
            return truth;
        }
        let value = self.eval(cx, expr);
        ops::truth(&value).unwrap_or_else(|| {
            self.fail("a condition astli does not know".to_string());
            Bit::X
        })
    }

    fn all(&mut self, cx: Cx, exprs: &[Expr]) -> Vec<Value> {
        exprs.iter().map(|it| self.eval(cx, it)).collect()
    }

    fn bits(&mut self, cx: Cx, exprs: &[Expr]) -> Option<Vec<Bits>> {
        let values = self.all(cx, exprs).into_iter();
        values.map(|it| ops::streamed_value(it).ok()).collect()
    }

    pub fn eval(&mut self, cx: Cx, expr: &Expr) -> Value {
        match expr {
            Expr::Const(value) => value.clone(),
            Expr::Word(of) => match self.word(cx, of) {
                Some(word) => word.value(),
                None => self.eval(cx, of),
            },
            Expr::Read(place) => {
                // Nearly all that is read is a whole variable or some of its
                // bits.
                if place.walk.is_empty()
                    && let Some(value) = self.look(cx, place.var, Value::clone)
                {
                    return signed(value, &place.ty);
                }
                if let [
                    Walk::Bits {
                        index,
                        base,
                        slope,
                        width,
                    },
                ] = &place.walk[..]
                    && !matches!(place.var, Var::Ref { .. })
                {
                    let Some(index) = self.index(cx, index) else {
                        return initial(&place.ty);
                    };
                    let bits = |value: &Value| match value {
                        Value::Bits(bits) => Some(bits.slice(base + slope * index, *width)),
                        _ => None,
                    };
                    let bits = self.look(cx, place.var, bits).flatten();
                    let Some(bits) = bits else {
                        return self.lost();
                    };
                    return signed(Value::Bits(bits), &place.ty);
                }
                let (at, done) = self.at(cx, place);
                let value = self.read(&at);
                let Some(walk) = place.walk.get(done) else {
                    return match value {
                        Some(value) => signed(value, &place.ty),
                        None => initial(&place.ty),
                    };
                };
                match value {
                    Some(value) => self.walked(cx, value, walk, &place.ty),
                    None => initial(&place.ty),
                }
            }
            Expr::Part(base, to) => {
                let base = self.eval(cx, base);
                self.walked(cx, base, &to.0, &to.1)
            }
            Expr::Last(place) => {
                let at = self.place(cx, place);
                let size = match at.outside {
                    true => 0,
                    false => self.held(&at.slot, |value| match part(value, &at.steps) {
                        Some(Value::Array(items)) => items.len(),
                        _ => 0,
                    }),
                };
                int(size as i64 - 1)
            }
            Expr::Unary(op, of) => match (op, self.eval(cx, of)) {
                (MINUS, Value::Bits(bits)) => Value::Bits(bits.neg()),
                (MINUS, Value::Real(real)) => Value::Real(-real),
                (TILDE, Value::Bits(bits)) => Value::Bits(bits.not()),
                (BANG, value) => match ops::truth(&value) {
                    Some(truth) => bit(ops::not(truth)),
                    None => self.lost(),
                },
                (_, Value::Bits(bits)) => bit(ops::reduce(*op, &bits)),
                _ => self.lost(),
            },
            Expr::Count(op, is_new, place) => {
                if let Some(before) = self.count(cx, *op, place) {
                    return match is_new {
                        true => self.look(cx, place.var, Value::clone).expect("it is there"),
                        false => before,
                    };
                }
                let at = self.place(cx, place);
                let before = (self.read(&at)).unwrap_or_else(|| initial(&place.ty));
                let before = signed(before, &place.ty);
                let by = if *op == PLUS_PLUS { PLUS } else { MINUS };
                let one = ops::operand(int(1), &place.ty);
                let after = ops::apply(by, before.clone(), one);
                self.set(cx.codes, &at, after.clone());
                if *is_new { after } else { before }
            }
            Expr::Binary(op, sides) => {
                let (lhs, rhs) = (self.eval(cx, &sides[0]), self.eval(cx, &sides[1]));
                match op {
                    EQ_EQ | BANG_EQ | EQ_EQ_EQ | BANG_EQ_EQ | EQ_EQ_QUESTION | BANG_EQ_QUESTION
                    | LT | LT_EQ | GT | GT_EQ => {
                        match ops::compare(*op, &lhs, &rhs) {
                            Some(result) => bit(result),
                            // Arrays and structs are equal as their parts are.
                            None => {
                                match (op, ops::streamed_value(lhs), ops::streamed_value(rhs)) {
                                    (EQ_EQ | EQ_EQ_EQ | BANG_EQ | BANG_EQ_EQ, Ok(lhs), Ok(rhs)) => {
                                        let (lhs, rhs) = (Value::Bits(lhs), Value::Bits(rhs));
                                        bit(ops::compare(*op, &lhs, &rhs).unwrap_or(Bit::X))
                                    }
                                    _ => self.lost(),
                                }
                            }
                        }
                    }
                    _ => ops::apply(*op, lhs, rhs),
                }
            }
            Expr::Logical(op, sides) => {
                let lhs = ops::truth(&self.eval(cx, &sides[0]));
                let rhs = match ops::decides(*op, lhs) {
                    true => None,
                    false => ops::truth(&self.eval(cx, &sides[1])),
                };
                match ops::logical(*op, lhs, rhs) {
                    Some(result) => bit(result),
                    None => self.lost(),
                }
            }
            Expr::Conditional(parts) => match self.truth(cx, &parts[0]) {
                Bit::One => self.eval(cx, &parts[1]),
                Bit::Zero => self.eval(cx, &parts[2]),
                _ => match (self.eval(cx, &parts[1]), self.eval(cx, &parts[2])) {
                    (Value::Bits(a), Value::Bits(b)) => Value::Bits(a.merge(&b)),
                    (a, _) => a,
                },
            },
            Expr::Concat(parts) => match self.bits(cx, parts) {
                Some(parts) => Value::Bits(Bits::concat(&parts)),
                None => self.lost(),
            },
            Expr::Text(parts) => {
                let mut text = Vec::new();
                for part in self.all(cx, parts) {
                    match convert(part, &Ty::String) {
                        Value::String(part) => text.extend_from_slice(&part),
                        _ => return self.lost(),
                    }
                }
                Value::String(text.into())
            }
            Expr::Elements(parts) => {
                let mut all = Vec::new();
                for (part, spreads) in parts {
                    match (self.eval(cx, part), spreads) {
                        (Value::Array(items), true) => all.extend(items.iter().cloned()),
                        (value, _) => all.push(value),
                    }
                }
                Value::Array(all.into())
            }
            Expr::Repeat(count, of) => match self.eval(cx, of) {
                Value::Bits(bits) => Value::Bits(Bits::concat(std::iter::repeat_n(&bits, *count))),
                Value::String(text) => Value::String(text.repeat(*count).into()),
                _ => self.lost(),
            },
            Expr::Pattern(ty, slots) => {
                let width = ty.bits().expect("it has a size") as u32;
                let mut all = Bits::filled(width, false, Bit::X);
                for (low, value) in slots {
                    let value = flat(&self.eval(cx, value));
                    let Some(value) = value else {
                        return self.lost();
                    };
                    all.write(*low as i64, &value);
                }
                shaped(&all, ty)
            }
            Expr::Members(members) => Value::Struct(self.all(cx, members).into()),
            Expr::Operand(value, ty) => ops::operand(self.eval(cx, value), ty),
            Expr::Given(value, ty) => convert(self.eval(cx, value), ty),
            Expr::Streamed(value, ty) => match (self.eval(cx, value), ty.bits()) {
                (Value::Bits(bits), Some(width)) if u64::from(bits.width()) <= width => {
                    let over = width as u32 - bits.width();
                    let bits = match over {
                        0 => bits,
                        over => Bits::concat([&bits, &Bits::filled(over, false, Bit::Zero)]),
                    };
                    streamed(&bits, ty)
                }
                _ => self.lost(),
            },
            Expr::Stream(parts, size) => {
                let Some(parts) = self.bits(cx, parts) else {
                    return self.lost();
                };
                let all = Bits::concat(&parts);
                let Some(size) = size else {
                    return Value::Bits(all);
                };
                let blocks: Vec<Bits> = (0..all.width())
                    .step_by(*size as usize)
                    .map(|low| all.slice(low.into(), (*size).min(all.width() - low)))
                    .collect();
                Value::Bits(Bits::concat(&blocks))
            }
            Expr::Inside(tested, set, ty) => {
                let tested = self.eval(cx, tested);
                let mut found = Bit::Zero;
                for among in set {
                    let one = match among {
                        Among::One(value) => {
                            let value = self.eval(cx, value);
                            match ops::in_value(&tested, value, ty) {
                                Ok(one) => one,
                                Err(_) => return self.lost(),
                            }
                        }
                        Among::Range(low, high) => {
                            let mut end = |op, end: &Option<Expr>| match end {
                                Some(end) => {
                                    let end = self.eval(cx, end);
                                    ops::compare(op, &tested, &ops::operand(end, ty))
                                }
                                None => Some(Bit::One),
                            };
                            let (low, high) = (end(GT_EQ, low), end(LT_EQ, high));
                            match ops::logical(AMP_AMP, low, high) {
                                Some(one) => one,
                                None => return self.lost(),
                            }
                        }
                    };
                    match one {
                        Bit::One => return bit(Bit::One),
                        Bit::Zero => {}
                        _ => found = Bit::X,
                    }
                }
                bit(found)
            }
            Expr::Matches(by, sides) => {
                let matches = match (self.eval(cx, &sides[0]), self.eval(cx, &sides[1])) {
                    (Value::Bits(a), Value::Bits(b)) => match by {
                        CASEZ_KW => a.casez_eq(&b),
                        CASEX_KW => a.casex_eq(&b),
                        _ => a.case_eq(&b),
                    },
                    (a, b) => a == b,
                };
                bit(Bit::from(matches))
            }
            Expr::Assign(to, by, value) => {
                let (target, ty) = &**to;
                let mut value = self.eval(cx, value);
                if let Some((op, at)) = by {
                    let Target::Place(place) = target else {
                        return self.lost();
                    };
                    let place = self.place(cx, place);
                    let before = (self.read(&place)).unwrap_or_else(|| initial(ty));
                    let before = ops::operand(signed(before, ty), at);
                    value = convert(ops::apply(*op, before, value), ty);
                    self.set(cx.codes, &place, value.clone());
                    return value;
                }
                self.assign(cx, target, value.clone());
                value
            }
            Expr::Computed(name, args) => {
                let args = self.all(cx, args);
                ops::computed(name, &args).unwrap_or_else(|| self.lost())
            }
            Expr::Randomize(of) => int(self.randomize(cx, of).into()),
            Expr::Constrained(object, constraints, call) => {
                self.constrained(cx, object, constraints, call)
            }
            Expr::Asks(asks, args) => self.asked(cx, *asks, args),
            Expr::Plusarg(of) => {
                let (format, target, ty) = &**of;
                self.plusarg(cx, format, target, ty)
            }
            Expr::Load(base, of, range) => {
                self.load(cx, *base, &of.0, &of.1, range);
                int(0)
            }
            Expr::New(size, from, first) => {
                let size = self.index(cx, size).and_then(|it| usize::try_from(it).ok());
                let mut items = match from.as_ref().map(|from| self.eval(cx, from)) {
                    Some(Value::Array(items)) => items.to_vec(),
                    _ => Vec::new(),
                };
                items.resize(size.unwrap_or(0), first.clone());
                Value::Array(items.into())
            }
            Expr::Resize(name, place, args) => {
                let Ty::Dynamic(ty) = &place.ty else {
                    return self.lost();
                };
                let args: Vec<Value> = self.all(cx, args);
                let at = self.place(cx, place);
                let held = self.read(&at).unwrap_or_else(|| initial(&place.ty));
                let Value::Array(items) = held else {
                    return self.lost();
                };
                let mut items = items.to_vec();
                match ops::resize(&mut items, ty, name, &args) {
                    Ok(given) => {
                        self.set(cx.codes, &at, Value::Array(items.into()));
                        match given {
                            Value::Unknown(_) => initial(&ty.element),
                            given => given,
                        }
                    }
                    Err(_) => self.lost(),
                }
            }
            Expr::Method(method, of, args) => {
                let of = self.eval(cx, of);
                let args = self.all(cx, args);
                self.method(method, of, &args)
            }
            Expr::Goes(name, of, key) => {
                let Value::Array(items) = self.eval(cx, of) else {
                    return self.lost();
                };
                let found = match &**name {
                    "first" => items.first(),
                    "last" => items.last(),
                    name => {
                        let at = self.place(cx, key);
                        let held = self.read(&at).unwrap_or_else(|| initial(&key.ty));
                        let found = find(&items, &held);
                        match name {
                            "next" => {
                                let (Ok(at) | Err(at)) = found.map(|at| at + 1);
                                items.get(at)
                            }
                            _ => {
                                let (Ok(at) | Err(at)) = found;
                                at.checked_sub(1).map(|at| &items[at])
                            }
                        }
                    }
                };
                let Some(Value::Struct(item)) = found else {
                    return int(0);
                };
                let (at, found) = (self.place(cx, key), convert(item[0].clone(), &key.ty));
                self.set(cx.codes, &at, found);
                int(1)
            }
            Expr::Delete(place, key) => {
                let key = key.as_ref().map(|key| self.eval(cx, key));
                let at = self.place(cx, place);
                let Some(Value::Array(items)) = self.read(&at) else {
                    return int(0);
                };
                let left = match key.map(|key| find(&items, &key)) {
                    None => Vec::new(),
                    Some(Err(_)) => return int(0),
                    Some(Ok(at)) => {
                        let mut items = items.to_vec();
                        items.remove(at);
                        items
                    }
                };
                self.set(cx.codes, &at, Value::Array(left.into()));
                int(0)
            }
            Expr::Call(callee, given) => self.call(cx, callee, given),
            Expr::Object(class) => self.object(*class, cx.at.base),
            Expr::Interface(view) => self.interface(*view, cx.at.base),
            Expr::Fits(handle, class) => {
                let handle = self.eval(cx, handle);
                bit(Bit::from(self.fits(&handle, *class)))
            }
            Expr::Then(both) => {
                self.eval(cx, &both[0]);
                self.eval(cx, &both[1])
            }
        }
    }

    /// Counts a local variable, which nothing waits for, where it stands.
    fn count(&self, cx: Cx, op: SyntaxKind, place: &Place) -> Option<Value> {
        let (Var::Local { .. }, []) = (place.var, &place.walk[..]) else {
            return None;
        };
        let Ty::Packed(ty) = &place.ty else {
            return None;
        };
        self.change_local(cx, place.var, |value| {
            let Value::Bits(bits) = &*value else {
                return None;
            };
            let word = bits.to_u64().filter(|_| ty.width <= 64)?;
            let new = match op {
                PLUS_PLUS => word.wrapping_add(1),
                _ => word.wrapping_sub(1),
            };
            let new = Value::Bits(Bits::from_u64(ty.width, ty.signed, new));
            Some(std::mem::replace(value, new))
        })
    }

    /// Notes that astli can't tell what something gives.
    pub fn lost(&mut self) -> Value {
        self.fail("a value astli does not compute".to_string());
        int(0)
    }

    /// What `walk` takes of `value`, of type `ty`.
    fn walked(&mut self, cx: Cx, value: Value, walk: &Walk, ty: &Ty) -> Value {
        let range = |items: &[Value], low: i64, count: i64| -> Value {
            let none = || match ty {
                Ty::Array(array) => initial(&array.element),
                _ => int(0),
            };
            let item = |at: i64| {
                let item = usize::try_from(at).ok().and_then(|at| items.get(at));
                item.cloned().unwrap_or_else(none)
            };
            Value::Array((low..low + count).map(item).collect())
        };
        let given = match (walk, &value) {
            (
                Walk::Bits {
                    index,
                    base,
                    slope,
                    width,
                },
                Value::Bits(bits),
            ) => match self.index(cx, index) {
                Some(index) => Value::Bits(bits.slice(base + slope * index, *width)),
                None => return initial(ty),
            },
            (
                Walk::Element {
                    index, base, slope, ..
                },
                Value::Array(items),
            ) => {
                let index = self.index(cx, index).map(|index| base + slope * index);
                let index = index.and_then(|index| usize::try_from(index).ok());
                match index.and_then(|index| items.get(index)) {
                    Some(item) => item.clone(),
                    None => return initial(ty),
                }
            }
            (Walk::Member(at), Value::Struct(members)) => members[*at].clone(),
            (Walk::Field(field), handle) => match self.field(handle, *field) {
                Some((_, cell)) => self.cells[cell].value.clone(),
                None => return initial(ty),
            },
            (Walk::Key(key, first), Value::Array(items)) => {
                let key = self.eval(cx, key);
                match find(items, &key).map(|at| &items[at]) {
                    Ok(Value::Struct(item)) => item[1].clone(),
                    _ => first.clone(),
                }
            }
            (
                Walk::Slice {
                    index,
                    base,
                    slope,
                    count,
                },
                Value::Array(items),
            ) => match self.index(cx, index) {
                Some(index) => range(items, base + slope * index, *count as i64),
                None => return initial(ty),
            },
            (Walk::Between(low, high), Value::Array(items)) => {
                match (self.index(cx, low), self.index(cx, high)) {
                    (Some(low), Some(high)) => {
                        let (low, high) = (low.max(0), high.min(items.len() as i64 - 1));
                        range(items, low, (high - low + 1).max(0))
                    }
                    _ => Value::Array([].into()),
                }
            }
            (Walk::Character(index), Value::String(text)) => {
                let index = self
                    .index(cx, index)
                    .and_then(|it| usize::try_from(it).ok());
                let byte = index.and_then(|index| text.get(index)).copied();
                Value::Bits(Bits::from_u64(8, true, byte.unwrap_or(0).into()))
            }
            _ => return self.lost(),
        };
        signed(given, ty)
    }

    fn method(&mut self, method: &Method, of: Value, args: &[Value]) -> Value {
        let text = |value: &Value| match value {
            Value::String(text) => Some(text.clone()),
            _ => None,
        };
        let made = match method {
            Method::Size => match &of {
                Value::Array(items) => Some(int(items.len() as i64)),
                Value::String(text) => Some(int(text.len() as i64)),
                _ => None,
            },
            Method::Exists => match (&of, args) {
                (Value::Array(items), [key]) => Some(int(find(items, key).is_ok().into())),
                _ => None,
            },
            Method::Name(members) => {
                let named = members.iter().find(|(value, _)| same(value, &of));
                let name = named.map_or(&b""[..], |(_, name)| name.as_bytes());
                Some(Value::String(name.into()))
            }
            Method::Next(members, is_up) => {
                let by = args.first().map_or(Some(1), whole).unwrap_or(0);
                let by = if *is_up { by } else { -by };
                let at = members.iter().position(|(value, _)| same(value, &of));
                let next = |at| (at as i64 + by).rem_euclid(members.len() as i64) as usize;
                // Of what is no member it is the first value of the type.
                Some(at.map_or_else(
                    || match &of {
                        Value::Bits(bits) => {
                            Value::Bits(Bits::filled(bits.width(), bits.is_signed(), Bit::X))
                        }
                        of => of.clone(),
                    },
                    |at| members[next(at)].0.clone(),
                ))
            }
            Method::Sum(op) => match &of {
                Value::Array(items) => {
                    let mut items = items.iter().cloned();
                    let first = items.next().unwrap_or(int(0));
                    Some(items.fold(first, |sum, item| ops::apply(*op, sum, item)))
                }
                _ => None,
            },
            Method::Upper => text(&of).map(|it| Value::String(it.to_ascii_uppercase().into())),
            Method::Lower => text(&of).map(|it| Value::String(it.to_ascii_lowercase().into())),
            Method::Substr => text(&of).map(|text| {
                let end = |at: usize| {
                    let end = args.get(at).and_then(whole);
                    end.and_then(|it| usize::try_from(it).ok())
                };
                let part = match (end(0), end(1)) {
                    (Some(low), Some(high)) if low <= high => text.get(low..=high),
                    _ => None,
                };
                Value::String(part.unwrap_or_default().into())
            }),
            Method::Character => text(&of).map(|text| {
                let at = args.first().and_then(whole);
                let at = at.and_then(|it| usize::try_from(it).ok());
                let byte = at.and_then(|at| text.get(at)).copied().unwrap_or(0);
                Value::Bits(Bits::from_u64(8, true, byte.into()))
            }),
            Method::Number(radix) => text(&of).map(|text| {
                let text: String = (text.iter().map(|&it| it as char))
                    .filter(|&it| it != '_')
                    .collect();
                let digits = text.strip_prefix('-').unwrap_or(&text);
                let end = digits.find(|it: char| !it.is_digit(*radix));
                let digits = &digits[..end.unwrap_or(digits.len())];
                let number = i64::from_str_radix(digits, *radix).unwrap_or(0);
                int(if text.starts_with('-') {
                    -number
                } else {
                    number
                })
            }),
        };
        made.unwrap_or_else(|| self.lost())
    }

    fn asked(&mut self, cx: Cx, asks: Asks, args: &[Expr]) -> Value {
        let word = |value: u64| Value::Bits(Bits::from_u64(32, false, value));
        match asks {
            Asks::Time => {
                let now = self.now_in(cx).round();
                Value::Bits(Bits::from_u64(64, false, now as u64))
            }
            Asks::ShortTime => word(self.now_in(cx).round() as u64 & 0xffff_ffff),
            Asks::RealTime => Value::Real(self.now_in(cx)),
            Asks::Random if !args.is_empty() => {
                // Its own generator, whose state is the variable.
                let seed = self.eval(cx, &args[0]);
                let seed = seed.bits().and_then(|it| it.resize(32).to_u64());
                let drawn = mixed(seed.unwrap_or(0).wrapping_add(0x9e37_79b9));
                if let Some(place) = args[0].read() {
                    let at = self.place(cx, place);
                    let seed = Value::Bits(Bits::from_u64(32, true, drawn));
                    self.set(cx.codes, &at, convert(seed, &place.ty));
                }
                Value::Bits(Bits::from_u64(32, true, drawn >> 32))
            }
            // A seed given is that of all.
            Asks::Random | Asks::Urandom => {
                if let Some(seed) = args.first() {
                    let seed = self.eval(cx, seed);
                    let seed = seed.bits().and_then(|it| it.resize(64).to_u64());
                    self.random = seed.unwrap_or(0);
                }
                let value = self.draw() >> 32;
                match asks {
                    Asks::Random => Value::Bits(Bits::from_u64(32, true, value)),
                    _ => word(value),
                }
            }
            Asks::UrandomRange => {
                let ends = self.all(cx, args);
                let end = |at: usize| match ends.get(at) {
                    Some(Value::Bits(bits)) => bits.resize(32).with_signed(false).to_u64(),
                    _ => Some(0),
                };
                let (Some(a), Some(b)) = (end(0), end(1)) else {
                    return Value::Bits(Bits::filled(32, false, Bit::X));
                };
                let (low, high) = (a.min(b), a.max(b));
                word(low + self.draw() % (high - low + 1))
            }
            Asks::Format => {
                let values = self.all(cx, args);
                let Some((Value::String(format), rest)) = (values.split_first())
                    .map(|(first, rest)| (convert(first.clone(), &Ty::String), rest))
                else {
                    return self.lost();
                };
                let mut out = Vec::new();
                match self.format(cx, &mut out, &format, rest) {
                    Some(_) => Value::String(out.into()),
                    None => self.lost(),
                }
            }
            Asks::TestPlusargs => {
                let text = args.first().map(|it| self.eval(cx, it));
                let text = text.map(|it| convert(it, &Ty::String));
                let is_given = match &text {
                    Some(Value::String(text)) => {
                        let mut given = self.plusargs.iter();
                        given.any(|it| it.as_bytes().starts_with(text))
                    }
                    _ => false,
                };
                int(is_given.into())
            }
        }
    }

    /// Writes `format` with the first of `values`, and gives how many it took.
    fn format(&self, cx: Cx, out: &mut Vec<u8>, format: &[u8], values: &[Value]) -> Option<usize> {
        let path = self.path(cx);
        let unit = cx.codes[cx.at.code].scale.unit;
        let time = |value: &Value, is_short: bool| self.time_text(value, unit, is_short);
        let site = Site {
            path: &path,
            time: &time,
        };
        let mut rest = values.iter();
        ops::write_format(out, format, &mut rest, Some(&site))?;
        Some(values.len() - rest.len())
    }

    /// What `$display` writes of `args`.
    pub fn text(&mut self, cx: Cx, args: &[Argument], radix: u32) -> Vec<u8> {
        let values: Vec<Value> = (args.iter())
            .map(|arg| match (self.eval(cx, &arg.value), arg.is_text) {
                (value, true) => convert(value, &Ty::String),
                (value, false) => value,
            })
            .collect();
        let mut out = Vec::new();
        let mut at = 0;
        while at < args.len() {
            let taken = match &values[at] {
                Value::String(format) if args[at].is_text => {
                    let taken = self.format(cx, &mut out, format, &values[at + 1..]);
                    taken.map(|taken| taken + 1)
                }
                value => {
                    let format: &[u8] = match (value, radix) {
                        (Value::String(_), _) => b"%s",
                        (Value::Real(_), _) => b"%g",
                        (Value::Array(_) | Value::Struct(_), _) => b"%p",
                        (_, 2) => b"%b",
                        (_, 8) => b"%o",
                        (_, 16) => b"%h",
                        _ => b"%d",
                    };
                    self.format(cx, &mut out, format, &values[at..at + 1])
                }
            };
            match taken {
                Some(taken) => at += taken,
                None => {
                    self.fail("a format astli does not write, or too few arguments".to_string());
                    break;
                }
            }
        }
        out
    }

    /// Gives a new frame what its formals are given.
    pub fn given(&mut self, cx: Cx, frame: &Frame, given: &[Passed]) {
        for (place, passed) in given.iter().enumerate() {
            let at = place as u32 + 1;
            let value = match passed {
                Passed::In(value) => self.eval(cx, value),
                Passed::Out(Target::Place(from), ty, true) => {
                    let from = Expr::Read(Box::new(from.clone()));
                    convert(self.eval(cx, &from), ty)
                }
                Passed::Out(_, ty, _) => initial(ty),
                Passed::Ref(place) => {
                    let to = self.place(cx, place);
                    frame.refs.borrow_mut().push((at, to));
                    continue;
                }
            };
            frame.values.borrow_mut()[at as usize] = value;
        }
    }

    /// Hands back what `frame`, that of a call that returns, holds.
    pub fn taken(&mut self, cx: Cx, frame: &Frame, given: &[Passed]) {
        for (place, passed) in given.iter().enumerate() {
            if let Passed::Out(target, _, _) = passed {
                let value = frame.values.borrow()[place + 1].clone();
                let value = match target {
                    Target::Place(to) => convert(value, &to.ty),
                    Target::Concat(_) => value,
                };
                self.assign(cx, target, value);
            }
        }
    }

    /// What runs as `callee` is called, with what it is given in its frame.
    pub fn called(&mut self, cx: Cx, callee: &Callee, given: &[Passed]) -> Option<Activation> {
        let (code, base, object) = self.callee(cx, callee)?;
        // Code that only fails has no variables of its own.
        let least = given.len() as u32 + 2;
        let frame = Frame::new(cx.codes[code].locals.max(least), None);
        self.given(cx, &frame, given);
        if let Some(object) = object {
            frame.values.borrow_mut()[given.len() + 1] = object;
        }
        let pc = 0;
        Some(Activation {
            code,
            pc,
            frame,
            base,
        })
    }

    fn call(&mut self, cx: Cx, callee: &Callee, given: &[Passed]) -> Value {
        let Some(called) = self.called(cx, callee, given) else {
            return int(0);
        };
        let frame = called.frame.clone();
        self.depth += 1;
        if self.depth > DEPTH {
            self.fail("a function that calls itself without end".to_string());
        } else if !matches!(self.function(cx.codes, called), Runs::Ended) {
            self.fail("a function that waits".to_string());
        }
        self.depth -= 1;
        self.taken(cx, &frame, given);
        frame.values.take().swap_remove(0)
    }
}

/// How deep functions may call each other.
const DEPTH: u32 = 500;

pub fn int(value: i64) -> Value {
    Value::Bits(Bits::from_i64(32, true, value))
}

fn bit(bit: Bit) -> Value {
    Value::Bits(Bits::bit_value(bit))
}

/// Whether two values hold the same, whatever their signs.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Bits(a), Value::Bits(b)) => a.case_eq(b),
        (a, b) => a == b,
    }
}

fn signed(value: Value, ty: &Ty) -> Value {
    match (value, ty) {
        (Value::Bits(bits), Ty::Packed(ty)) => Value::Bits(bits.with_signed(ty.signed)),
        (value, _) => value,
    }
}

/// The part of `value` that `steps` lead to, if it is there.
fn part(value: &Value, steps: &[Into]) -> Option<Value> {
    let Some((step, rest)) = steps.split_first() else {
        return Some(value.clone());
    };
    match (*step, value) {
        (Into::Element(at), Value::Array(items)) => {
            part(items.get(usize::try_from(at).ok()?)?, rest)
        }
        (Into::Member(at), Value::Struct(members)) => part(members.get(at)?, rest),
        (Into::Bits { offset, width }, Value::Bits(bits)) => {
            part(&Value::Bits(bits.slice(offset, width)), rest)
        }
        _ => None,
    }
}

/// Gives the associative arrays in `value` the elements that `at` is in.
fn add(value: &mut Value, at: &At) {
    for (depth, new) in &at.adds {
        let (to, place) = (&at.steps[..*depth], at.steps[*depth]);
        let Some(Value::Array(items)) = part(value, to) else {
            continue;
        };
        let Into::Element(place) = place else {
            unreachable!("it is an element")
        };
        let mut items = items.to_vec();
        items.insert(place as usize, new.clone());
        ops::put(value, to, Value::Array(items.into()));
    }
}

/// What a variable holds at first.
pub fn initial(ty: &Ty) -> Value {
    match ty {
        Ty::Class(_) | Ty::Interface(_) | Ty::Null => Value::Handle(None),
        Ty::Associative(_) => Value::Array([].into()),
        Ty::Array(array) => match ops::initial(ty) {
            Value::Array(items) if !items.is_empty() => {
                let first = initial(&array.element);
                match items[0] == first {
                    true => Value::Array(items),
                    false => Value::Array(vec![first; items.len()].into()),
                }
            }
            other => other,
        },
        Ty::Struct(of) if !of.union => {
            let members = of.members.iter();
            let first = members.map(|it| (it.initial.clone()).unwrap_or_else(|| initial(&it.ty)));
            Value::Struct(first.collect())
        }
        ty => ops::initial(ty),
    }
}

/// As [`ops::convert`], but what only a simulation has stays as it is.
pub fn convert(value: Value, ty: &Ty) -> Value {
    match ty {
        Ty::Associative(_) | Ty::Class(_) | Ty::Interface(_) | Ty::Unknown(_) => value,
        ty => ops::convert(value, ty),
    }
}

/// Makes the queue `value` longer if `new` is written just past its end.
fn append(value: &mut Value, steps: &[Into], new: &Value) {
    if let ([Into::Element(at)], Value::Array(items)) = (steps, &*value)
        && *at == items.len() as i64
    {
        *value = Value::Array(items.iter().chain([new]).cloned().collect());
    }
}

/// All bits of a value, the first element or member lowest, as the word IR has
/// them; none if it is not made of bits.
pub fn flat(value: &Value) -> Option<Bits> {
    fn leaves<'v>(value: &'v Value, all: &mut Vec<&'v Bits>) -> Option<()> {
        match value {
            Value::Bits(bits) => all.push(bits),
            Value::Array(items) | Value::Struct(items) => {
                for item in items.iter().rev() {
                    leaves(item, all)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
    if let Value::Bits(bits) = value {
        return Some(bits.clone());
    }
    let mut all = Vec::new();
    leaves(value, &mut all)?;
    Some(Bits::concat(all))
}

/// The value of type `ty` whose bits these are.
pub fn shaped(bits: &Bits, ty: &Ty) -> Value {
    fn from(bits: &Bits, low: &mut i64, ty: &Ty) -> Value {
        match ty {
            Ty::Packed(ty) => {
                let part = bits.slice(*low, ty.width).with_signed(ty.signed);
                *low += i64::from(ty.width);
                Value::Bits(part)
            }
            Ty::Array(array) => {
                let count = array.left.abs_diff(array.right) + 1;
                Value::Array(
                    (0..count)
                        .map(|_| from(bits, low, &array.element))
                        .collect(),
                )
            }
            Ty::Struct(of) if let Some(width) = of.shared() => {
                let part = bits.slice(*low, width);
                *low += i64::from(width);
                Value::Bits(part)
            }
            Ty::Struct(of) => {
                let members = of.members.iter();
                Value::Struct(members.map(|it| from(bits, low, &it.ty)).collect())
            }
            ty => initial(ty),
        }
    }
    match ty {
        Ty::Packed(ty) => Value::Bits(bits.clone().with_signed(ty.signed)),
        ty => from(bits, &mut 0, ty),
    }
}

/// As [`shaped`], but the first element or member is the highest, as in a
/// stream.
fn streamed(bits: &Bits, ty: &Ty) -> Value {
    fn from(bits: &Bits, high: &mut i64, ty: &Ty) -> Value {
        match ty {
            Ty::Array(array) => {
                let count = array.left.abs_diff(array.right) + 1;
                Value::Array(
                    (0..count)
                        .map(|_| from(bits, high, &array.element))
                        .collect(),
                )
            }
            Ty::Struct(of) if !of.union => {
                let members = of.members.iter();
                Value::Struct(members.map(|it| from(bits, high, &it.ty)).collect())
            }
            ty => {
                let width = ty.bits().unwrap_or(0) as u32;
                *high -= i64::from(width);
                convert(Value::Bits(bits.slice(*high, width.max(1))), ty)
            }
        }
    }
    from(bits, &mut i64::from(bits.width()), ty)
}

//! The expressions of a process.

use astli_ir::Called;
use astli_sema::ops::{self, Part, computed, initial, member, selected};
use astli_sema::typed::{Argument, ExprId, ExprKind, How, TypedBody};
use astli_sema::{
    self as sema, Operator, Packed, Shape, SymbolKind, SymbolRef, Ty, Value, compound,
};
use astli_syntax::SyntaxKind::{self, *};

use super::super::code::*;
use super::super::randomize::keeps_order;
use super::super::word::marked;
use super::{Made, Writer, number, whole};

impl<'w, 'h, 'a> Writer<'w, 'h, 'a>
where
    'h: 'w,
{
    /// What `id` gives.
    pub(super) fn expr(&mut self, id: ExprId) -> Made<Expr> {
        let span = self.span;
        let made = self.any(id)?;
        if let Expr::Call(code, _) = &made
            && self.home.all.tasks.contains(code)
        {
            return self.stop("a task where a value stands");
        }
        self.span = span;
        Ok(marked(made))
    }

    /// What is written as `part` in `id`.
    fn within(&self, id: ExprId, part: sema::ExprId) -> Option<ExprId> {
        let typed = self.typed;
        let mut found = None;
        typed.operands(id, |operand| {
            found = found.or_else(|| match typed[operand].hir == part {
                true => Some(operand),
                false => self.within(operand, part),
            });
        });
        found
    }

    /// Whether `id` calls a function of the source, which may do more than give
    /// a value: count, or print.
    fn runs(&self, id: ExprId) -> bool {
        let typed = self.typed;
        let mut found = match typed[id].kind {
            ExprKind::Name(Some(symbol)) => self.subroutine(symbol),
            ExprKind::Call { subroutine, .. } => subroutine.is_some(),
            _ => false,
        };
        typed.operands(id, |operand| found = found || self.runs(operand));
        found
    }

    /// As [`expr`](Self::expr), or the call of a task.
    pub(super) fn any(&mut self, id: ExprId) -> Made<Expr> {
        let typed = self.typed;
        if let Some(value) = typed.value(self.walked, id).filter(is_known)
            && !self.runs(id)
        {
            return Ok(Expr::Const(value));
        }
        let expr = &typed[id];
        self.span = self.hir[expr.hir].span;
        if let Some((size, source)) = self.hir.new_array(expr.hir)
            && let Ty::Dynamic(array) = &expr.ty
        {
            let (Some(size), source) = (self.within(id, size), source) else {
                return self.stop("this `new`");
            };
            let size = self.expr(size)?;
            let source = match source.map(|it| self.within(id, it)) {
                Some(Some(source)) => Some(Box::new(self.expr(source)?)),
                Some(None) => return self.stop("this `new`"),
                None => None,
            };
            return Ok(Expr::New(Box::new(size), source, initial(&array.element)));
        }
        Ok(match &expr.kind {
            ExprKind::Name(Some(symbol)) if self.subroutine(*symbol) => {
                if symbol.symbol == self.function.unwrap_or(symbol.symbol)
                    && self.function.is_some()
                {
                    return Ok(self.read(id)?.expect("a name is a place"));
                }
                self.call(*symbol, &[])?
            }
            ExprKind::Name(_) | ExprKind::Select { .. } => match self.read(id)? {
                Some(read) => read,
                None => self.part(id)?,
            },
            ExprKind::Member { base, name } => match self.read(id)? {
                Some(read) => read,
                None if member(&typed[*base].ty, name).is_some() => self.part(id)?,
                None => self.method(*base, name, &[], &expr.ty)?,
            },
            ExprKind::System(name) => self.system(name, &[])?,
            ExprKind::Unary { op, operand } => match op {
                PLUS => self.expr(*operand)?,
                PLUS_PLUS | MINUS_MINUS => {
                    Expr::Count(*op, true, Box::new(self.changed(*operand)?))
                }
                NEW_KW => return self.stop("an object of a class"),
                _ => Expr::Unary(*op, Box::new(self.expr(*operand)?)),
            },
            ExprKind::Postfix { op, operand } => {
                Expr::Count(*op, false, Box::new(self.changed(*operand)?))
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let sides = Box::new([self.expr(*lhs)?, self.expr(*rhs)?]);
                match Operator::of(*op) {
                    Some(Operator::Logical) => Expr::Logical(*op, sides),
                    Some(_) => Expr::Binary(*op, sides),
                    None => return self.stop("this operator"),
                }
            }
            ExprKind::Conditional {
                locals,
                condition,
                then_value,
                else_value,
            } => {
                if !locals.is_empty() {
                    return self.stop("a condition with a pattern");
                }
                Expr::Conditional(Box::new([
                    self.expr(*condition)?,
                    self.expr(*then_value)?,
                    self.expr(*else_value)?,
                ]))
            }
            ExprKind::Call {
                callee,
                subroutine,
                args,
            } => match (&typed[*callee].kind, subroutine) {
                (ExprKind::System(name), _) => {
                    let args: Vec<ExprId> = args.iter().map(|arg| arg.value).collect();
                    self.system(name, &args)?
                }
                (_, Some(symbol)) => self.call(*symbol, args)?,
                (ExprKind::Member { base, name }, None) => {
                    let args: Vec<ExprId> = args.iter().map(|arg| arg.value).collect();
                    self.method(*base, name, &args, &expr.ty)?
                }
                _ if self.randomizes(*callee) => self.randomize(args, &[])?,
                _ => return self.stop("this call"),
            },
            ExprKind::Constrained { call, constraints } => match &typed[*call].kind {
                ExprKind::Call { callee, args, .. } if self.randomizes(*callee) => {
                    self.randomize(args, constraints)?
                }
                _ => return self.stop("these constraints"),
            },
            ExprKind::Concat(parts) => match &expr.ty {
                Ty::String => Expr::Text(self.all(parts)?),
                Ty::Array(_) | Ty::Dynamic(_) => {
                    let parts = parts.iter().map(|&part| {
                        // Or it is an element, as of an array of arrays.
                        let spreads = matches!(typed[part].ty, Ty::Array(_) | Ty::Dynamic(_))
                            && element(&expr.ty) != Some(&typed[part].ty);
                        Ok((self.expr(part)?, spreads))
                    });
                    Expr::Elements(parts.collect::<Made<_>>()?)
                }
                _ => Expr::Concat(self.all(parts)?),
            },
            ExprKind::Replication { count, concat } => {
                let count = typed.value(self.walked, *count).as_ref().and_then(whole);
                let Some(count) = count.and_then(|it| usize::try_from(it).ok()) else {
                    return self.stop("a replication by no constant");
                };
                Expr::Repeat(count, Box::new(self.expr(*concat)?))
            }
            ExprKind::Pattern(items) => self.pattern(id, items)?,
            ExprKind::Cast(operand) => Expr::Given(Box::new(self.expr(*operand)?), expr.ty.clone()),
            ExprKind::Inside { expr: tested, set } => {
                let ty = typed[*tested].ty.clone();
                let tested = Box::new(self.expr(*tested)?);
                let set = set.iter().map(|&it| self.among(it)).collect::<Made<_>>()?;
                Expr::Inside(tested, set, ty)
            }
            ExprKind::Assign { op, lhs, rhs, .. } => {
                let ty = typed[*lhs].ty.clone();
                let value = Box::new(self.expr(*rhs)?);
                let by = compound(*op).map(|op| match Operator::of(op) {
                    Some(Operator::Context) => (op, ops::merge(&ty, &typed[*rhs].ty)),
                    _ => (op, ty.clone()),
                });
                let target = self.target(*lhs)?;
                if by.is_some() {
                    self.expr(*lhs)?;
                }
                Expr::Assign(Box::new((target, ty)), by, value)
            }
            ExprKind::Stream { op, slice, parts } => {
                let size = match (op, slice) {
                    (GT_GT, _) => None,
                    (_, None) => Some(1),
                    (_, Some(slice)) => {
                        let size = typed.value(self.walked, *slice).as_ref().and_then(whole);
                        match size
                            .and_then(|it| u32::try_from(it).ok())
                            .filter(|&it| it > 0)
                        {
                            Some(size) => Some(size),
                            None => return self.stop("this stream"),
                        }
                    }
                };
                Expr::Stream(self.all(parts)?, size)
            }
            ExprKind::Convert { operand, how, .. } => {
                let value = Box::new(self.expr(*operand)?);
                match how {
                    How::Operand => Expr::Operand(value, expr.ty.clone()),
                    How::Given => Expr::Given(value, expr.ty.clone()),
                    How::Stream => Expr::Streamed(value, expr.ty.clone()),
                    How::Unpacked => return self.stop("a value unpacked into a stream"),
                }
            }
            ExprKind::Literal | ExprKind::Range { .. } | ExprKind::Other(_) => {
                return self.stop("this expression");
            }
        })
    }

    fn all(&mut self, exprs: &[ExprId]) -> Made<Vec<Expr>> {
        exprs.iter().map(|&it| self.expr(it)).collect()
    }

    fn named(&self, members: &[SymbolRef]) -> Named {
        let elaboration = self.home.all.elaboration;
        (members.iter())
            .map(|&member| {
                let declared = self.design().symbol(member);
                let body = match self.in_package(member) {
                    true => elaboration.body_at(member.file, declared.scope),
                    false => self.typed.body(),
                };
                let value = elaboration.value(body, member.symbol);
                (value, declared.name.text.clone())
            })
            .collect()
    }

    fn subroutine(&self, symbol: SymbolRef) -> bool {
        let kind = &self.design().symbol(symbol).kind;
        matches!(kind, SymbolKind::Subroutine { .. })
    }

    /// The variable `id`, or the part of one that it is.
    fn read(&mut self, id: ExprId) -> Made<Option<Expr>> {
        let place = self.place(id, false)?;
        Ok(place.map(|place| Expr::Read(Box::new(place))))
    }

    /// What is read and written.
    fn changed(&mut self, id: ExprId) -> Made<Place> {
        self.read(id)?;
        match self.place(id, true)? {
            Some(place) => Ok(place),
            None => self.stop("a change of what is no variable"),
        }
    }

    pub(super) fn target(&mut self, id: ExprId) -> Made<Target> {
        let typed = self.typed;
        if let ExprKind::Concat(parts) = &typed[id].kind {
            let parts = parts.iter().map(|&part| {
                let Some(width) = typed[part].ty.width() else {
                    return self.stop("this target of an assignment");
                };
                Ok((self.target(part)?, width))
            });
            return Ok(Target::Concat(parts.collect::<Made<_>>()?));
        }
        let Some(place) = self.place(id, true)? else {
            return self.stop("this target of an assignment");
        };
        let is_whole = |walk: &Walk| !matches!(walk, Walk::Slice { .. } | Walk::Between(..));
        match place.walk.iter().all(is_whole) {
            true => Ok(Target::Place(place)),
            false => self.stop("a write to a part of an array"),
        }
    }

    /// The variable or part of one that `id` is, if it is one.
    pub(super) fn place(&mut self, id: ExprId, writes: bool) -> Made<Option<Place>> {
        let typed = self.typed;
        let expr = &typed[id];
        self.span = self.hir[expr.hir].span;
        let ty = expr.ty.clone();
        match &expr.kind {
            ExprKind::Name(Some(symbol)) => {
                let var = match self.design().symbol(*symbol).kind {
                    SymbolKind::Subroutine { .. } if Some(symbol.symbol) == self.function => {
                        self.local((0, 0))
                    }
                    SymbolKind::Net(_) | SymbolKind::Variable(_) | SymbolKind::Port(_) => {
                        self.variable(*symbol, id, writes)?
                    }
                    _ => return Ok(None),
                };
                let walk = Vec::new();
                Ok(Some(Place { var, walk, ty }))
            }
            ExprKind::Select { base, index, range } => {
                let Some(mut place) = self.place(*base, writes)? else {
                    return Ok(None);
                };
                self.queues.push(Some(place.clone()));
                let walk = self.walk(&place.ty, *index, *range);
                self.queues.pop();
                place.walk.push(walk?);
                place.ty = ty;
                Ok(Some(place))
            }
            ExprKind::Member { base, name } => {
                let Some(field) = member(&typed[*base].ty, name) else {
                    return Ok(None);
                };
                let Some(mut place) = self.place(*base, writes)? else {
                    return Ok(None);
                };
                place.walk.push(into(&field));
                place.ty = ty;
                Ok(Some(place))
            }
            _ => Ok(None),
        }
    }

    /// The part of a value that is no variable.
    fn part(&mut self, id: ExprId) -> Made<Expr> {
        let typed = self.typed;
        let (base, walk) = match &typed[id].kind {
            ExprKind::Select { base, index, range } => {
                let value = self.expr(*base)?;
                self.queues.push(None);
                let walk = self.walk(&typed[*base].ty, *index, *range);
                self.queues.pop();
                (value, walk?)
            }
            ExprKind::Member { base, name } => {
                let field = member(&typed[*base].ty, name).expect("it was asked for");
                (self.expr(*base)?, into(&field))
            }
            _ => return self.stop("this name"),
        };
        Ok(Expr::Part(
            Box::new(base),
            Box::new((walk, typed[id].ty.clone())),
        ))
    }

    /// An index, or the `$` of the queue around it.
    fn index(&mut self, id: ExprId) -> Made<Expr> {
        let hir = &self.hir[self.typed[id].hir];
        if matches!(hir.kind, sema::ExprKind::Keyword(DOLLAR)) {
            return match self.queues.last().cloned().flatten() {
                Some(queue) => Ok(Expr::Last(Box::new(queue))),
                None => self.stop("this `$`"),
            };
        }
        self.expr(id)
    }

    /// From a value of type `base` to what the select takes of it.
    fn walk(
        &mut self,
        base: &Ty,
        index: ExprId,
        range: Option<(SyntaxKind, ExprId)>,
    ) -> Made<Walk> {
        match (base, range) {
            (Ty::Dynamic(_), None) => {
                let index = self.index(index)?;
                return Ok(Walk::Element {
                    index,
                    base: 0,
                    slope: 1,
                    grows: matches!(base, Ty::Dynamic(of) if of.queue),
                });
            }
            (Ty::Dynamic(_), Some((COLON, end))) => {
                return Ok(Walk::Between(self.index(index)?, self.index(end)?));
            }
            (Ty::String, None) => return Ok(Walk::Character(self.index(index)?)),
            _ => {}
        }
        let constant = |it: &Self, id| {
            (it.typed.value(it.walked, id).as_ref().and_then(whole)).ok_or(sema::Reason::Runtime)
        };
        let ends = range.map(|(op, end)| (op, constant(self, end)));
        // The place goes up or down with the index by as much each time.
        let (first, second) = match range {
            Some((COLON, _)) => {
                let fixed = constant(self, index);
                (selected(base, fixed, ends), selected(base, fixed, ends))
            }
            _ => (selected(base, Ok(0), ends), selected(base, Ok(1), ends)),
        };
        let (Ok(first), Ok(second)) = (first, second) else {
            return self.stop("this select");
        };
        let index = match range {
            Some((COLON, _)) => Expr::Const(number(0)),
            _ => self.expr(index)?,
        };
        Ok(match (first.part, second.part) {
            (
                Part::Bits {
                    offset: Some(base),
                    width,
                },
                Part::Bits {
                    offset: Some(next), ..
                },
            ) => Walk::Bits {
                index,
                base,
                slope: next - base,
                width,
            },
            (
                Part::Elements {
                    first: Some(base),
                    count,
                    slice,
                },
                Part::Elements {
                    first: Some(next), ..
                },
            ) => match slice {
                false => Walk::Element {
                    index,
                    base,
                    slope: next - base,
                    grows: false,
                },
                true => Walk::Slice {
                    index,
                    base,
                    slope: next - base,
                    count: count as usize,
                },
            },
            _ => return self.stop("this select"),
        })
    }

    pub(super) fn among(&mut self, id: ExprId) -> Made<Among> {
        let typed = self.typed;
        let end = |it: &mut Self, id: ExprId| {
            let hir = &it.hir[typed[id].hir];
            match hir.kind {
                sema::ExprKind::Keyword(DOLLAR) => Ok(None),
                _ => it.expr(id).map(Some),
            }
        };
        match typed[id].kind {
            ExprKind::Range { op: COLON, lo, hi } => {
                Ok(Among::Range(end(self, lo)?, end(self, hi)?))
            }
            ExprKind::Range { .. } => self.stop("a tolerance range"),
            _ => Ok(Among::One(self.expr(id)?)),
        }
    }

    fn pattern(&mut self, id: ExprId, items: &[ExprId]) -> Made<Expr> {
        let typed = self.typed;
        let ty = &typed[id].ty;
        if let Ty::Dynamic(_) = ty {
            let each = self.all(items)?;
            return Ok(Expr::Elements(
                each.into_iter().map(|it| (it, false)).collect(),
            ));
        }
        if ty.bits().is_some()
            && let Some(slots) = typed.slots(self.walked, id)
        {
            let slots = (slots.into_iter()).map(|(at, value)| Ok((at, self.expr(value)?)));
            return Ok(Expr::Pattern(ty.clone(), slots.collect::<Made<_>>()?));
        }
        let sema::ExprKind::Pattern { items: written, .. } = &self.hir[typed[id].hir].kind else {
            return self.stop("this pattern");
        };
        let in_order = written.iter().all(|it| it.key.is_none());
        match ty {
            _ if !in_order || written.len() != items.len() => self.stop("this pattern"),
            Ty::Struct(of) if of.members.len() == items.len() => {
                Ok(Expr::Members(self.all(items)?))
            }
            Ty::Array(_) => {
                let each = self.all(items)?;
                Ok(Expr::Elements(
                    each.into_iter().map(|it| (it, false)).collect(),
                ))
            }
            _ => self.stop("this pattern"),
        }
    }

    /// `std::randomize(..)`, or `randomize(..)` outside a class, which is that
    /// too.
    fn randomizes(&self, callee: ExprId) -> bool {
        let hir = self.hir;
        match &hir[self.typed[callee].hir].kind {
            sema::ExprKind::Scoped { base, name } => {
                let of = &hir[*base].kind;
                &*name.text == "randomize"
                    && matches!(of, sema::ExprKind::Name(of) if &**of == "std")
            }
            sema::ExprKind::Name(name) => &**name == "randomize",
            _ => false,
        }
    }

    fn randomize(&mut self, args: &[Argument], constraints: &[ExprId]) -> Made<Expr> {
        let typed = self.typed;
        let mut symbols = Vec::new();
        let mut drawn = Vec::new();
        for arg in args {
            let place = self.changed(arg.value)?;
            if place.ty.bits().is_none() {
                return self.stop("random values of this type");
            }
            symbols.push(match typed[arg.value].kind {
                ExprKind::Name(symbol) => symbol,
                _ => None,
            });
            let among = match &place.ty {
                Ty::Packed(Packed {
                    shape: Shape::Enum(of),
                    ..
                }) => self.named(&of.members),
                _ => [].into(),
            };
            drawn.push(Drawn { place, among });
        }
        // Which of them an operand is, and at which type it is compared.
        let drawn_by = |mut id: ExprId| {
            let at = &typed[id].ty;
            while let ExprKind::Convert { operand, .. } = typed[id].kind {
                id = operand;
            }
            let ExprKind::Name(Some(symbol)) = typed[id].kind else {
                return None;
            };
            let found = symbols.iter().position(|&it| it == Some(symbol))?;
            keeps_order(&typed[id].ty, at).then_some(found)
        };
        fn names_any(typed: &TypedBody, id: ExprId, symbols: &[Option<SymbolRef>]) -> bool {
            let mut found =
                matches!(typed[id].kind, ExprKind::Name(Some(it)) if symbols.contains(&Some(it)));
            typed.operands(id, |operand| {
                found = found || names_any(typed, operand, symbols);
            });
            found
        }
        let mut all = Vec::new();
        for &constraint in constraints {
            let holds = self.expr(constraint)?;
            let mut bounds = Vec::new();
            if let ExprKind::Binary { op, lhs, rhs } = typed[constraint].kind {
                let turned = match op {
                    LT => Some(GT),
                    LT_EQ => Some(GT_EQ),
                    GT => Some(LT),
                    GT_EQ => Some(LT_EQ),
                    EQ_EQ => Some(EQ_EQ),
                    _ => None,
                };
                if let Some(turned) = turned {
                    for (var, op, than) in [(lhs, op, rhs), (rhs, turned, lhs)] {
                        let Some(at) = drawn_by(var) else { continue };
                        if let Some(other) = drawn_by(than) {
                            bounds.push((at, op, Than::Drawn(other)));
                        } else if !names_any(typed, than, &symbols) {
                            bounds.push((at, op, Than::Value(self.expr(than)?)));
                        }
                    }
                }
            }
            all.push(Constraint { holds, bounds });
        }
        Ok(Expr::Randomize(drawn, all))
    }

    fn call(&mut self, symbol: SymbolRef, args: &[Argument]) -> Made<Expr> {
        let names = self.home.names;
        let declared = self.design().symbol(symbol);
        let Some(called) = names.subroutine(self.scope, symbol) else {
            let name = &declared.name.text;
            return self.stop(format!("a call of `{name}`, of a class or another module"));
        };
        if let SymbolKind::Subroutine {
            prototype: true, ..
        } = declared.kind
        {
            let name = &declared.name.text;
            return self.stop(format!("a call of `{name}`, which is not written here"));
        }
        let mut given = Vec::new();
        for formal in &called.subroutine.formals {
            let name = SymbolRef {
                file: symbol.file,
                symbol: formal.symbol,
            };
            let arg = args.iter().find(|arg| arg.formal == Some(name));
            let Some(arg) = arg else {
                let default = formal
                    .default
                    .map(|it| called.typed.value(called.walked, it));
                match default.flatten().filter(is_known) {
                    Some(value) => given.push(Passed::In(Expr::Const(value))),
                    None => return self.stop("an argument that is left out"),
                }
                continue;
            };
            given.push(match formal.direction {
                INPUT_KW => Passed::In(self.expr(arg.value)?),
                REF_KW => match self.place(arg.value, false)? {
                    Some(place) => {
                        // It may be written there.
                        self.place(arg.value, true)?;
                        Passed::Ref(place)
                    }
                    None => return self.stop("a `ref` to what is no variable"),
                },
                direction => {
                    if direction == INOUT_KW {
                        self.expr(arg.value)?;
                    }
                    let target = self.target(arg.value)?;
                    Passed::Out(target, formal.ty.clone(), direction == INOUT_KW)
                }
            });
        }
        let code = self.code_of(symbol, called)?;
        if let Some(code) = &self.home.all.codes[code] {
            self.touched.extend(code.reads.iter().copied());
        }
        Ok(Expr::Call(code, given))
    }

    /// The code of a function or a task, translated when it is first called.
    fn code_of(&mut self, symbol: SymbolRef, called: Called<'h, 'a>) -> Made<CodeId> {
        let key = (called.scope, symbol);
        if let Some(&code) = self.home.called.get(&key) {
            return Ok(code);
        }
        let id = self.home.all.codes.len();
        self.home.all.codes.push(None);
        self.home.called.insert(key, id);
        let keyword = match self.design().symbol(symbol).kind {
            SymbolKind::Subroutine { keyword, .. } => keyword,
            _ => FUNCTION_KW,
        };
        if keyword == TASK_KW {
            self.home.all.tasks.insert(id);
        }
        let Called {
            scope,
            walked,
            typed,
            subroutine,
        } = called;
        let span = self.design().symbol(symbol).name.span;
        let mut writer = Writer::new(self.home, scope, walked, typed, span);
        writer.function = Some(symbol.symbol);
        // What it returns comes first, then what it is given.
        writer.hidden();
        if let Some(ty) = &subroutine.returns {
            writer.push(Step::Begin(0, initial(ty)));
        }
        for formal in &subroutine.formals {
            writer.span = writer.hir[formal.symbol].name.span;
            writer.usable(&formal.ty)?;
            let (_, at) = writer.hidden();
            let name = SymbolRef {
                file: symbol.file,
                symbol: formal.symbol,
            };
            let is_ref = formal.direction == REF_KW;
            writer.frames[0].locals.insert(name, (at, is_ref));
        }
        writer.locals(&subroutine.locals, false)?;
        subroutine
            .body
            .iter()
            .try_for_each(|&stmt| writer.stmt(stmt))?;
        writer.push(Step::Return);
        // Of its own variables nobody outside can wait.
        (writer.touched).retain(|var| matches!(var, Var::Module(_) | Var::Global(_) | Var::Far(_)));
        Ok(writer.finish(Some(id)))
    }

    /// The system function `name`.
    pub(super) fn system(&mut self, name: &str, args: &[ExprId]) -> Made<Expr> {
        let asks = match name {
            "$time" => Asks::Time,
            "$stime" => Asks::ShortTime,
            "$realtime" => Asks::RealTime,
            "$random" => Asks::Random,
            "$urandom" => Asks::Urandom,
            "$urandom_range" => Asks::UrandomRange,
            "$sformatf" => Asks::Format,
            "$test$plusargs" => Asks::TestPlusargs,
            "$cast" if args.len() == 2 => {
                let ty = self.typed[args[0]].ty.clone();
                let value = self.expr(args[1])?;
                let value = Box::new(Expr::Given(Box::new(value), ty.clone()));
                let target = self.target(args[0])?;
                let set = Expr::Assign(Box::new((target, ty)), None, value);
                // Between types without classes it always works.
                return Ok(Expr::Then(Box::new([set, Expr::Const(number(1))])));
            }
            "$value$plusargs" if args.len() == 2 => {
                let format = self.expr(args[0])?;
                let target = self.target(args[1])?;
                let ty = self.typed[args[1]].ty.clone();
                return Ok(Expr::Plusarg(Box::new((format, target, ty))));
            }
            "$readmemh" | "$readmemb" if args.len() >= 2 => {
                let base = if name == "$readmemh" { 'h' } else { 'b' };
                let file = self.expr(args[0])?;
                let memory = self.changed(args[1])?;
                match &memory.ty {
                    Ty::Array(of) if !matches!(of.element, Ty::Array(_)) => {}
                    _ => return self.stop(format!("`{name}` of this")),
                }
                let range = self.all(&args[2..])?;
                return Ok(Expr::Load(base, Box::new((file, memory)), range));
            }
            "$size" if args.len() == 1 => {
                let of = self.expr(args[0])?;
                return Ok(Expr::Method(Method::Size, Box::new(of), Vec::new()));
            }
            _ if computed(name, &[]).is_some() => {
                return Ok(Expr::Computed(name.into(), self.all(args)?));
            }
            _ => return self.stop(format!("`{name}`")),
        };
        Ok(Expr::Asks(asks, self.all(args)?))
    }

    /// A method of a built-in type.
    fn method(&mut self, base: ExprId, name: &str, args: &[ExprId], ty: &Ty) -> Made<Expr> {
        let of = self.typed[base].ty.clone();
        let method = match (&of, name) {
            (Ty::Dynamic(_), "size") | (Ty::String, "len") => Method::Size,
            (
                Ty::Dynamic(_),
                "push_front" | "push_back" | "pop_front" | "pop_back" | "insert" | "delete",
            ) => {
                let place = self.changed(base)?;
                return Ok(Expr::Resize(name.into(), Box::new(place), self.all(args)?));
            }
            (
                Ty::Packed(Packed {
                    shape: Shape::Enum(of),
                    ..
                }),
                _,
            ) => {
                let members = self.named(&of.members);
                match name {
                    "name" => Method::Name(members),
                    "next" | "prev" => Method::Next(members, name == "next"),
                    _ => return self.stop(format!("the method `{name}`")),
                }
            }
            (Ty::String, "toupper") => Method::Upper,
            (Ty::String, "tolower") => Method::Lower,
            (Ty::String, "substr") => Method::Substr,
            (Ty::String, "getc") => Method::Character,
            (Ty::String, "atoi") => Method::Number(10),
            (Ty::String, "atohex") => Method::Number(16),
            (Ty::String, "atooct") => Method::Number(8),
            (Ty::String, "atobin") => Method::Number(2),
            (Ty::Array(_) | Ty::Dynamic(_), "sum" | "product" | "and" | "or" | "xor") => {
                let op = match name {
                    "sum" => PLUS,
                    "product" => STAR,
                    "and" => AMP,
                    "or" => PIPE,
                    _ => CARET,
                };
                let sum = Expr::Method(Method::Sum(op), Box::new(self.expr(base)?), Vec::new());
                return Ok(Expr::Given(Box::new(sum), ty.clone()));
            }
            _ => return self.stop(format!("the method `{name}`")),
        };
        let base = self.expr(base)?;
        Ok(Expr::Method(method, Box::new(base), self.all(args)?))
    }
}

fn is_known(value: &Value) -> bool {
    value.reason().is_none()
}

fn element(ty: &Ty) -> Option<&Ty> {
    match ty {
        Ty::Array(array) => Some(&array.element),
        Ty::Dynamic(dynamic) => Some(&dynamic.element),
        _ => None,
    }
}

/// To a struct's member.
fn into(field: &ops::Member) -> Walk {
    match (field.offset, &field.ty) {
        (Some(offset), Ty::Packed(packed)) => Walk::Bits {
            index: Expr::Const(number(0)),
            base: i64::from(offset),
            slope: 0,
            width: packed.width,
        },
        _ => Walk::Member(field.index),
    }
}

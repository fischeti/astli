//! `std::randomize` and the `randomize` that every class has.
//!
//! That of a class is a method that nobody writes, found like a virtual one:
//! it draws the `rand` variables of the object so that the constraints of its
//! class hold, and those of the caller, which stay code of the caller.

use astli_sema::typed::{self, Argument, ExprId, ExprKind, StmtId, StmtKind, TypedBody};
use astli_sema::{self as sema, BodyId, Packed, Shape, SymbolRef, Ty};
use astli_syntax::SyntaxKind::*;

use super::super::code::*;
use super::super::randomize::keeps_order;
use super::{Made, Writer, whole_of};

/// The variables that are drawn, if they are known by a name.
type Drawing<'s> = &'s [Option<SymbolRef>];

impl<'w, 'h, 'a> Writer<'w, 'h, 'a>
where
    'h: 'w,
{
    /// Whether `callee` is a `randomize`, and of which object and class it is
    /// one: none is `std::randomize`.
    pub(super) fn randomizes(&self, callee: ExprId) -> Option<Option<(Option<ExprId>, BodyId)>> {
        let hir = self.hir;
        let own = || {
            let elaboration = self.home.all.elaboration;
            self.this.map(|_| {
                let mut body = self.typed.body();
                while !elaboration.is_class(body) {
                    body = elaboration.parent(body).expect("a method is in a class");
                }
                (None, body)
            })
        };
        match &hir[self.typed[callee].hir].kind {
            sema::ExprKind::Scoped { base, name } if &*name.text == "randomize" => {
                matches!(&hir[*base].kind, sema::ExprKind::Name(of) if &**of == "std")
                    .then_some(None)
            }
            sema::ExprKind::Name(name) if &**name == "randomize" => Some(own()),
            sema::ExprKind::Member { base, name } if &*name.text == "randomize" => {
                if let sema::ExprKind::Keyword(THIS_KW) = hir[*base].kind {
                    return own().map(Some);
                }
                let ExprKind::Member { base, .. } = self.typed[callee].kind else {
                    return None;
                };
                match &self.typed[base].ty {
                    Ty::Class(class) => Some(Some((Some(base), class.body?))),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The call of `callee`, which randomizes `of`, under `constraints`.
    pub(super) fn randomize(
        &mut self,
        of: Option<(Option<ExprId>, BodyId)>,
        args: &[Argument],
        constraints: Option<StmtId>,
    ) -> Made<Expr> {
        let Some((base, body)) = of else {
            return self.randomize_variables(args, constraints);
        };
        if !args.is_empty() {
            return self.stop("a `randomize` of some variables of an object");
        }
        self.class(body)?;
        let object = match base {
            Some(base) => self.expr(base)?,
            None => Expr::Read(Box::new(self.this()?)),
        };
        self.reads_objects = true;
        let name = self.virtual_name("randomize", false);
        let call = |object: Expr| Expr::Call(Callee::Virtual(name, Box::new(object)), Vec::new());
        let Some(constraints) = constraints else {
            return Ok(call(object));
        };
        let local = self.hidden();
        let kept = whole_of(self.local(local));
        let symbols: Vec<_> = self
            .random(body)?
            .into_iter()
            .map(|it| Some(it.1))
            .collect();
        let outer = self.randomized.replace((kept.clone(), body));
        let mut all = Vec::new();
        let made = self.constraints(constraints, &mut Vec::new(), &symbols, &mut all);
        self.randomized = outer;
        made?;
        let again = Box::new(call(Expr::Read(Box::new(kept.clone()))));
        Ok(Expr::Constrained(
            Box::new((kept, object)),
            all.into(),
            again,
        ))
    }

    fn randomize_variables(
        &mut self,
        args: &[Argument],
        constraints: Option<StmtId>,
    ) -> Made<Expr> {
        let (mut symbols, mut drawn) = (Vec::new(), Vec::new());
        for arg in args {
            let place = self.changed(arg.value)?;
            symbols.push(match self.typed[arg.value].kind {
                ExprKind::Name(symbol) => symbol,
                _ => None,
            });
            drawn.push(self.drawn(place)?);
        }
        let mut all = Vec::new();
        if let Some(constraints) = constraints {
            self.constraints(constraints, &mut Vec::new(), &symbols, &mut all)?;
        }
        Ok(Expr::Randomize(Box::new(Randomize {
            drawn,
            constraints: all,
            object: None,
        })))
    }

    fn drawn(&mut self, place: Place) -> Made<Drawn> {
        if place.ty.bits().is_none() {
            return self.stop("random values of this type");
        }
        let among = match &place.ty {
            Ty::Packed(Packed {
                shape: Shape::Enum(of),
                ..
            }) => self.named(&of.members),
            _ => [].into(),
        };
        Ok(Drawn { place, among })
    }

    // ------------------------------------------------------------- classes

    /// The `rand` variables of an object of the class `body`, those of the
    /// class it extends first: the class that each is declared in, itself, and
    /// its type.
    fn random(&mut self, body: BodyId) -> Made<Vec<(BodyId, SymbolRef, Ty)>> {
        let mut bases: Vec<BodyId> = self.home.all.elaboration.bases(body).collect();
        bases.reverse();
        let mut found = Vec::new();
        for of in bases {
            let typed = self.class_typed(of);
            for member in typed.1.members() {
                let typed::Member::Data(data) = member else {
                    continue;
                };
                if self.is_written(of, data.symbol, RANDC_KW) {
                    return self.stop("a `randc` variable");
                }
                if self.is_written(of, data.symbol, RAND_KW) {
                    let symbol = SymbolRef {
                        file: typed.1.file(),
                        symbol: data.symbol,
                    };
                    found.push((of, symbol, data.ty.clone()));
                }
            }
        }
        Ok(found)
    }

    /// The code of the `randomize` of the class `body`. If that is not
    /// possible it says so as it is called.
    pub(super) fn randomizer(&mut self, body: BodyId) -> CodeId {
        let id = self.home.all.codes.len();
        self.home.all.codes.push(None);
        let made = self.randomizer_code(body, id);
        let _ = self.or_fails(made, id);
        id
    }

    fn randomizer_code(&mut self, body: BodyId, id: CodeId) -> Made<CodeId> {
        let random = self.random(body)?;
        let symbols: Vec<_> = random.iter().map(|it| Some(it.1)).collect();
        let mut bases: Vec<BodyId> = self.home.all.elaboration.bases(body).collect();
        // One of the same name takes the place of one in a class extended.
        let (mut names, mut blocks) = (Vec::new(), Vec::new());
        for &of in &bases {
            let typed = self.class_typed(of);
            let hir = &self.design()[typed.1.file()];
            for member in typed.1.members() {
                let &typed::Member::Constraint { symbol, body } = member else {
                    continue;
                };
                let name = &*hir[symbol].name.text;
                if !names.contains(&name) {
                    names.push(name);
                    blocks.push((of, symbol, body));
                }
            }
        }
        let mut constraints = Vec::new();
        bases.reverse();
        // Each as its own class has it, whose objects begin like these.
        for &of in &bases {
            let typed = self.class_typed(of);
            let scope = self.class_scope(of)?;
            let hir = &self.design()[typed.1.file()];
            for &(_, symbol, block) in blocks.iter().filter(|it| it.0 == of) {
                let span = hir[symbol].name.span;
                let mut writer = Writer::new(self.home, scope, &typed.0, &typed.1, span);
                writer.begins(None, &[], true)?;
                let Some(block) = block else {
                    return writer.stop("a constraint that is not written here");
                };
                let size = writer.frames[0].size;
                writer.constraints(block, &mut Vec::new(), &symbols, &mut constraints)?;
                if writer.frames[0].size != size {
                    return writer.stop("this constraint");
                }
            }
        }

        let typed = self.class_typed(body);
        let scope = self.class_scope(body)?;
        let span = self.span;
        let mut writer = Writer::new(self.home, scope, &typed.0, &typed.1, span);
        writer.begins(None, &[], true)?;
        let object = writer.this()?;
        let mut drawn = Vec::new();
        for (of, symbol, ty) in random {
            let field = writer.field(of, symbol.symbol)?;
            let place = writer.through(object.clone(), field, ty, true);
            drawn.push(writer.drawn(place)?);
        }
        writer.hook(body, "pre_randomize")?;
        let result = whole_of(writer.local((0, 0)));
        let randomize = Expr::Randomize(Box::new(Randomize {
            drawn,
            constraints,
            object: Some(object),
        }));
        let target = Box::new((Target::Place(result.clone()), Ty::INT));
        writer.push(Step::Do(Expr::Assign(target, None, Box::new(randomize))));
        let failed = writer.unless(Expr::Read(Box::new(result)));
        writer.hook(body, "post_randomize")?;
        writer.here(failed);
        writer.push(Step::Return);
        writer.settle();
        Ok(writer.finish(Some(id)))
    }

    /// Calls the method `name` of the class `body`, if it has one.
    fn hook(&mut self, body: BodyId, name: &str) -> Made<()> {
        let Some((owner, symbol)) = self.written(body, name) else {
            return Ok(());
        };
        let code = self.method_code(owner, symbol)?;
        let object = Box::new(Expr::Read(Box::new(self.this()?)));
        let call = Expr::Call(Callee::Method(code, object), Vec::new());
        self.push(Step::Do(call));
        Ok(())
    }

    // --------------------------------------------------------- constraints

    /// Adds the constraints that `stmt` is, which hold `when` all of that does.
    fn constraints(
        &mut self,
        stmt: StmtId,
        when: &mut Vec<(Expr, bool)>,
        drawing: Drawing,
        all: &mut Vec<Constraint>,
    ) -> Made<()> {
        let typed = self.typed;
        match &typed[stmt].kind {
            StmtKind::Empty => {}
            StmtKind::Block { stmts, .. } => {
                for &stmt in stmts {
                    self.constraints(stmt, when, drawing, all)?;
                }
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let condition = self.expr(*condition)?;
                for (branch, is) in [(then_branch, true), (else_branch, false)] {
                    if let Some(branch) = *branch {
                        when.push((condition.clone(), is));
                        self.constraints(branch, when, drawing, all)?;
                        when.pop();
                    }
                }
            }
            StmtKind::Expr(expr) => self.constraint(*expr, when, drawing, all)?,
            // It only says how likely each of the values is.
            StmtKind::Constraint {
                keyword: SOLVE_KW, ..
            } => {}
            StmtKind::Constraint { keyword, .. } => {
                let keyword = keyword.keyword_text().unwrap_or("?");
                return self.stop(format!("a `{keyword}` constraint"));
            }
            _ => return self.stop("this constraint"),
        }
        Ok(())
    }

    fn constraint(
        &mut self,
        id: ExprId,
        when: &[(Expr, bool)],
        drawing: Drawing,
        all: &mut Vec<Constraint>,
    ) -> Made<()> {
        let typed = self.typed;
        self.span = self.hir[typed[id].hir].span;
        let mut says = Vec::new();
        let holds = match &typed[id].kind {
            ExprKind::Binary {
                op: AMP_AMP,
                lhs,
                rhs,
            } => {
                self.constraint(*lhs, when, drawing, all)?;
                return self.constraint(*rhs, when, drawing, all);
            }
            ExprKind::Dist { expr, set, weights } => {
                let ty = typed[*expr].ty.clone();
                let known = !(set.iter()).any(|&it| self.names_any(it, drawing));
                let Some(at) = self.drawn_by(*expr, drawing).filter(|_| known) else {
                    return self.stop("a `dist` of more than one random variable");
                };
                let (mut choices, mut items) = (Vec::new(), Vec::new());
                for (&item, weight) in set.iter().zip(weights) {
                    let of = self.among(item)?;
                    items.push(of.clone());
                    choices.push(Choice {
                        of,
                        shared: weight.is_some_and(|it| it.shared),
                        weight: weight.map(|it| self.expr(it.value)).transpose()?,
                    });
                }
                says.push((at, Says::Among(choices)));
                Expr::Inside(Box::new(self.expr(*expr)?), items, ty)
            }
            ExprKind::Inside { expr, set } => {
                let plain = |&it: &ExprId| {
                    matches!(typed[it].kind, ExprKind::Range { .. })
                        || matches!(typed[it].ty, Ty::Packed(_))
                };
                let known = !(set.iter()).any(|&it| self.names_any(it, drawing));
                if let Some(at) = self.drawn_by(*expr, drawing)
                    && known
                    && set.iter().all(plain)
                {
                    let choice = |it: &mut Self, item: ExprId| {
                        Ok(Choice {
                            of: it.among(item)?,
                            weight: None,
                            shared: false,
                        })
                    };
                    let choices = set.iter().map(|&item| choice(self, item));
                    let choices = choices.collect::<Made<_>>()?;
                    says.push((at, Says::Among(choices)));
                }
                self.expr(id)?
            }
            &ExprKind::Binary { op, lhs, rhs } => {
                let turned = match op {
                    LT => Some(GT),
                    LT_EQ => Some(GT_EQ),
                    GT => Some(LT),
                    GT_EQ => Some(LT_EQ),
                    EQ_EQ => Some(EQ_EQ),
                    _ => None,
                };
                let sides = turned.map(|turned| [(lhs, op, rhs), (rhs, turned, lhs)]);
                for (var, op, than) in sides.into_iter().flatten() {
                    let Some(at) = self.drawn_by(var, drawing) else {
                        continue;
                    };
                    if let Some(other) = self.drawn_by(than, drawing) {
                        says.push((at, Says::Compares(op, Than::Drawn(other))));
                    } else if !self.names_any(than, drawing) {
                        let than = Than::Value(self.expr(than)?);
                        says.push((at, Says::Compares(op, than)));
                    }
                }
                self.expr(id)?
            }
            _ => self.expr(id)?,
        };
        all.push(Constraint {
            when: when.to_vec(),
            holds,
            says,
        });
        Ok(())
    }

    /// Which of those drawn `id` is, if what is said of it as it is compared is
    /// so of the variable.
    fn drawn_by(&self, mut id: ExprId, drawing: Drawing) -> Option<usize> {
        let typed = self.typed;
        let at = &typed[id].ty;
        while let ExprKind::Convert { operand, .. } = typed[id].kind {
            id = operand;
        }
        let ExprKind::Name(Some(symbol)) = typed[id].kind else {
            return None;
        };
        let found = drawing.iter().position(|&it| it == Some(symbol))?;
        keeps_order(&typed[id].ty, at).then_some(found)
    }

    /// Whether `id` may depend on one of those drawn.
    fn names_any(&self, id: ExprId, drawing: Drawing) -> bool {
        fn named(typed: &TypedBody, id: ExprId, drawing: Drawing) -> bool {
            let mut found = match typed[id].kind {
                ExprKind::Name(Some(it)) => drawing.contains(&Some(it)),
                ExprKind::Member { base, .. } => matches!(typed[base].ty, Ty::Class(_)),
                ExprKind::Call { subroutine, .. } => subroutine.is_some(),
                _ => false,
            };
            typed.operands(id, |operand| {
                found = found || named(typed, operand, drawing)
            });
            found
        }
        named(self.typed, id, drawing)
    }
}

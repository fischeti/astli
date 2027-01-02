//! Classes: what their objects are made of, and their methods as code.
//!
//! Each specialization is a class of its own, whose methods are translated from
//! its own typed body. The variables of the class it extends come first, so a
//! variable is at the same place in the objects of all that extend its class.
//! A method reads its object as it reads an argument, and a virtual one is
//! looked up by the object's class as it is called.

use std::rc::Rc;

use astli_sema::typed::{
    self, Argument, ExprId, ExprKind, Formal, StmtKind, Subroutine, TypedBody,
};
use astli_sema::{
    self as sema, BodyId, Built, InterfaceTy, Member, SymbolId, SymbolKind, SymbolRef, Ty, Walked,
};
use astli_syntax::SyntaxKind::{self, *};
use rustc_hash::{FxHashMap, FxHashSet};

use super::super::code::*;
use super::super::eval::initial;
use super::{All, Made, Writer, assign, constant, whole_of};

/// The typed body of a class, and the walk that typed it.
type Typed<'a> = Rc<(Walked<'a>, TypedBody)>;

#[derive(Default)]
pub struct Classes<'a> {
    pub made: Vec<Class>,
    places: FxHashMap<BodyId, u32>,
    typed: FxHashMap<BodyId, Typed<'a>>,
    /// Where each variable is in an object, by the class that declares it.
    fields: FxHashMap<(BodyId, SymbolId), u32>,
    methods: FxHashMap<(BodyId, SymbolId), CodeId>,
    constructors: FxHashMap<BodyId, CodeId>,
    /// The `static` properties of the classes of packages.
    shared: FxHashMap<(BodyId, SymbolId), Var>,
    /// The virtual methods by their names, and whether each is a task.
    names: Vec<(Box<str>, bool)>,
    /// Those of which objects are made.
    constructed: FxHashSet<BodyId>,
    pub views: Vec<Viewed>,
    /// The signals that are used through a handle, by their interface and their
    /// place in it, and whether they are written.
    pub used: FxHashSet<(SymbolRef, u32, bool)>,
}

impl All<'_> {
    /// Whether what is called is a task, which may wait.
    pub fn is_task(&self, callee: &Callee) -> bool {
        match callee {
            Callee::Code(code) | Callee::Method(code, _) => self.tasks.contains(code),
            Callee::Virtual(name, _) => self.classes.names[*name as usize].1,
        }
    }
}

impl<'w, 'h, 'a> Writer<'w, 'h, 'a>
where
    'h: 'w,
{
    fn class_of(&self, body: BodyId) -> &'a sema::Class {
        let (file, scope) = self.home.all.elaboration.scope(body);
        let hir = &self.design()[file];
        let owner = hir[scope].owner.expect("a class has a name");
        match &hir[owner].kind {
            SymbolKind::Class(class) => class,
            _ => unreachable!("it is a class"),
        }
    }

    pub(super) fn is_written(&self, body: BodyId, symbol: SymbolId, keyword: SyntaxKind) -> bool {
        self.class_of(body).is_written(symbol, keyword)
    }

    pub(super) fn class_typed(&mut self, body: BodyId) -> Typed<'a> {
        let elaboration = self.home.all.elaboration;
        let typed = self.home.all.classes.typed.entry(body).or_insert_with(|| {
            let built = Built::class(elaboration, body);
            let walked = elaboration.walk(body);
            let typed = TypedBody::new(&walked, &built, 0);
            Rc::new((walked, typed))
        });
        typed.clone()
    }

    /// The place of the class that `body` is, laid out when it is first used.
    pub(super) fn class(&mut self, body: BodyId) -> Made<u32> {
        if let Some(&place) = self.home.all.classes.places.get(&body) {
            return Ok(place);
        }
        let mut class = Class::default();
        match self.home.all.elaboration.base(body) {
            Some(base) => {
                let base = self.class(base)? as usize;
                let base = &self.home.all.classes.made[base];
                class.fields.clone_from(&base.fields);
                class.bases.clone_from(&base.bases);
            }
            None if self.class_of(body).extends.is_some() => {
                return self.stop("a class that extends one astli does not know");
            }
            None => {}
        }
        let typed = self.class_typed(body);
        for member in typed.1.members() {
            let typed::Member::Data(data) = member else {
                continue;
            };
            if self.is_written(body, data.symbol, STATIC_KW) {
                continue;
            }
            self.usable(&data.ty)?;
            let classes = &mut self.home.all.classes;
            (classes.fields).insert((body, data.symbol), class.fields.len() as u32);
            class.fields.push(initial(&data.ty));
        }
        let classes = &mut self.home.all.classes;
        let place = classes.made.len() as u32;
        class.bases.push(place);
        classes.made.push(class);
        classes.places.insert(body, place);
        Ok(place)
    }

    /// The scope of the module that a class is seen from: that it is declared
    /// in, or any for one of a package, which sees none.
    pub(super) fn class_scope(&self, mut body: BodyId) -> Made<usize> {
        let elaboration = self.home.all.elaboration;
        while elaboration.is_class(body) {
            match elaboration.parent(body) {
                Some(parent) => body = parent,
                None => return self.stop("a class of another module"),
            }
        }
        if let Some(scope) = self.home.names.scope_of(body) {
            return Ok(scope);
        }
        let (file, scope) = elaboration.scope(body);
        let hir = &self.design()[file];
        let owner = hir[scope].owner.map(|owner| &hir[owner].kind);
        match owner {
            None
            | Some(SymbolKind::Definition {
                keyword: PACKAGE_KW,
                ..
            }) => Ok(0),
            _ => self.stop("a class of another module"),
        }
    }

    // ---------------------------------------------------------- properties

    /// `this`, as a variable of the method.
    pub(super) fn this(&self) -> Made<Place> {
        if let Some((object, _)) = &self.randomized {
            return Ok(object.clone());
        }
        let Some(this) = self.this else {
            return self.stop("a member of an object outside of its methods");
        };
        Ok(whole_of(self.local((0, this))))
    }

    fn keyword(&self, id: ExprId) -> Option<SyntaxKind> {
        match self.hir[self.typed[id].hir].kind {
            sema::ExprKind::Keyword(keyword) => Some(keyword),
            _ => None,
        }
    }

    /// Whether `symbol` is declared by a class.
    pub(super) fn is_member(&self, symbol: SymbolRef) -> bool {
        let hir = &self.design()[symbol.file];
        hir[self.design().symbol(symbol).scope].kind == sema::ScopeKind::Class
    }

    /// The property `symbol` that `id` names, of the object that `base` is, or
    /// that the method is called on. None if that is no variable.
    pub(super) fn property(
        &mut self,
        id: ExprId,
        symbol: SymbolRef,
        base: Option<ExprId>,
        writes: bool,
    ) -> Made<Option<Place>> {
        // `local::x` is the caller's, not the object's that is randomized.
        if let sema::ExprKind::Scoped { base: local, .. } = self.hir[self.typed[id].hir].kind
            && matches!(self.hir[local].kind, sema::ExprKind::Keyword(LOCAL_KW))
            && let Some(object) = self.randomized.take()
        {
            let made = self.property(id, symbol, base, writes);
            self.randomized = Some(object);
            return made;
        }
        let ty = self.typed[id].ty.clone();
        let owner = self.owner(id, symbol)?;
        if self.is_written(owner, symbol.symbol, STATIC_KW) {
            let var = self.shared(owner, symbol.symbol)?;
            if !writes {
                self.touched.push(whole_of(var));
            }
            let walk = Vec::new();
            return Ok(Some(Place { var, walk, ty }));
        }
        let field = self.field(owner, symbol.symbol)?;
        let of = base.filter(|&it| !matches!(self.keyword(it), Some(THIS_KW | SUPER_KW)));
        let of = match of {
            Some(base) => self.place(base, false)?,
            None => Some(self.this()?),
        };
        Ok(of.map(|of| self.through(of, field, ty, writes)))
    }

    /// Where a handle that is at `of` leads to.
    pub(super) fn through(&mut self, mut of: Place, field: u32, ty: Ty, writes: bool) -> Place {
        of.walk.push(Walk::Field(field));
        of.ty = ty;
        if !writes {
            self.touched.push(of.clone());
        }
        of
    }

    fn owner(&self, id: ExprId, symbol: SymbolRef) -> Made<BodyId> {
        let elaboration = self.home.all.elaboration;
        let written = self.typed[id].hir;
        let is_own = match self.typed[id].kind {
            ExprKind::Member { base, .. } => self.keyword(base) == Some(THIS_KW),
            _ => true,
        };
        if let Some((_, body)) = self.randomized.as_ref().filter(|_| is_own) {
            let scope = (symbol.file, self.design().symbol(symbol).scope);
            let found = elaboration
                .bases(*body)
                .find(|&it| elaboration.scope(it) == scope);
            if let Some(owner) = found {
                return Ok(owner);
            }
        }
        match elaboration.declaring(self.typed.body(), written, symbol) {
            Some(owner) if elaboration.is_class(owner) => Ok(owner),
            _ => {
                let name = &self.design().symbol(symbol).name.text;
                self.stop(format!("`{name}`, of a class astli does not know"))
            }
        }
    }

    pub(super) fn field(&mut self, owner: BodyId, symbol: SymbolId) -> Made<u32> {
        self.class(owner)?;
        match self.home.all.classes.fields.get(&(owner, symbol)) {
            Some(&field) => Ok(field),
            None => self.stop("this member of an object"),
        }
    }

    /// From a handle that is no variable to the member `id` of it.
    pub(super) fn member_of(&mut self, id: ExprId, base: ExprId) -> Made<Option<Walk>> {
        let symbol = self.resolved(id);
        Ok(match (&self.typed[base].ty, symbol) {
            (Ty::Class(_), Some(symbol)) => {
                let owner = self.owner(id, symbol)?;
                Some(Walk::Field(self.field(owner, symbol.symbol)?))
            }
            _ => None,
        })
    }

    /// What `id` is declared as.
    pub(super) fn resolved(&self, id: ExprId) -> Option<SymbolRef> {
        let elaboration = self.home.all.elaboration;
        match elaboration.resolution_in(self.typed.body(), self.typed.file(), self.typed[id].hir)? {
            sema::Resolution::Declared(symbol) => Some(symbol),
            _ => None,
        }
    }

    /// The variable that a `static` property is.
    fn shared(&mut self, owner: BodyId, symbol: SymbolId) -> Made<Var> {
        let key = (owner, symbol);
        let file = self.home.all.elaboration.scope(owner).0;
        let in_package = self.in_package(SymbolRef { file, symbol });
        let held = match in_package {
            true => self.home.all.classes.shared.get(&key),
            false => self.home.shared.get(&key),
        };
        if let Some(&var) = held {
            return Ok(var);
        }
        let typed = self.class_typed(owner);
        let data = typed.1.members().iter().find_map(|member| match member {
            typed::Member::Data(data) if data.symbol == symbol => Some(data),
            _ => None,
        });
        let Some(data) = data else {
            return self.stop("this member of a class");
        };
        self.usable(&data.ty)?;
        let known = data
            .init
            .and_then(|init| constant(&typed.0, &typed.1, init));
        let first = known.clone().unwrap_or_else(|| initial(&data.ty));
        let var = match in_package {
            true => {
                let all = &mut *self.home.all;
                all.globals.push(first);
                let var = Var::Global(all.globals.len() as u32 - 1);
                all.classes.shared.insert(key, var);
                var
            }
            false => {
                self.home.cells.push(first);
                let var = Var::Module(self.home.cells.len() as u32 - 1);
                self.home.shared.insert(key, var);
                var
            }
        };
        if let Some(init) = data.init.filter(|_| known.is_none()) {
            let scope = self.class_scope(owner)?;
            let span = self.design()[file][symbol].name.span;
            let mut writer = Writer::new(self.home, scope, &typed.0, &typed.1, span);
            let init = writer.expr(init)?;
            writer.set_first(var, data.ty.clone(), init);
        }
        Ok(var)
    }

    // ------------------------------------------------------------- methods

    /// Where `name` is written for an object of the class `body`: in it, or in
    /// the nearest that it extends.
    pub(super) fn written(&self, body: BodyId, name: &str) -> Option<(BodyId, SymbolId)> {
        let elaboration = self.home.all.elaboration;
        elaboration.bases(body).find_map(|body| {
            let (file, _) = elaboration.scope(body);
            let found = self.methods_of(body).find(|&symbol| {
                let symbol = &self.design()[file][symbol];
                &*symbol.name.text == name
                    && matches!(
                        symbol.kind,
                        SymbolKind::Subroutine {
                            prototype: false,
                            ..
                        }
                    )
            });
            found.map(|symbol| (body, symbol))
        })
    }

    fn methods_of(&self, body: BodyId) -> impl Iterator<Item = SymbolId> + use<'a> {
        let (file, scope) = self.home.all.elaboration.scope(body);
        let hir = &self.design()[file];
        (hir[scope].members.iter()).filter_map(|member| match member {
            &Member::Declare(symbol)
                if matches!(hir[symbol].kind, SymbolKind::Subroutine { .. }) =>
            {
                Some(symbol)
            }
            _ => None,
        })
    }

    /// The virtual methods that the class `body` declares, each with its name
    /// and whether it is a task.
    fn virtuals_of(&self, body: BodyId) -> impl Iterator<Item = (&'a str, bool)> + use<'a> {
        let (file, _) = self.home.all.elaboration.scope(body);
        let hir = &self.design()[file];
        let class = self.class_of(body);
        (self.methods_of(body))
            .filter(|&symbol| class.is_written(symbol, VIRTUAL_KW))
            .map(|symbol| {
                let is_task = matches!(
                    hir[symbol].kind,
                    SymbolKind::Subroutine {
                        keyword: TASK_KW,
                        ..
                    }
                );
                (&*hir[symbol].name.text, is_task)
            })
    }

    pub(super) fn virtual_name(&mut self, name: &str, is_task: bool) -> u32 {
        let names = &mut self.home.all.classes.names;
        let found = names
            .iter()
            .position(|it| &*it.0 == name && it.1 == is_task);
        found.unwrap_or_else(|| {
            names.push((name.into(), is_task));
            names.len() - 1
        }) as u32
    }

    /// Objects of the class `body` are made: what its virtual methods are.
    fn constructed(&mut self, body: BodyId, class: u32) {
        if !self.home.all.classes.constructed.insert(body) {
            return;
        }
        let randomizer = self.virtual_name("randomize", false);
        let code = self.randomizer(body);
        let methods = &mut self.home.all.classes.made[class as usize].methods;
        methods.insert(randomizer, code);
        let bases: Vec<BodyId> = self.home.all.elaboration.bases(body).collect();
        for of in bases {
            let virtuals: Vec<_> = self.virtuals_of(of).collect();
            for (name, is_task) in virtuals {
                let place = self.virtual_name(name, is_task);
                let methods = &self.home.all.classes.made[class as usize].methods;
                if methods.contains_key(&place) {
                    continue;
                }
                let Some((owner, symbol)) = self.written(body, name) else {
                    continue;
                };
                // If that is not possible it says so as it is called, which it
                // may never be.
                let _ = self.method_code(owner, symbol);
                let classes = &mut self.home.all.classes;
                let code = classes.methods[&(owner, symbol)];
                classes.made[class as usize].methods.insert(place, code);
            }
        }
    }

    /// The code of the method that the class `owner` declares as `symbol`.
    pub(super) fn method_code(&mut self, owner: BodyId, symbol: SymbolId) -> Made<CodeId> {
        if let Some(&code) = self.home.all.classes.methods.get(&(owner, symbol)) {
            return Ok(code);
        }
        let id = self.home.all.codes.len();
        self.home.all.codes.push(None);
        self.home.all.classes.methods.insert((owner, symbol), id);
        let typed = self.class_typed(owner);
        let file = typed.1.file();
        let declared = &self.design()[file][symbol];
        if matches!(
            declared.kind,
            SymbolKind::Subroutine {
                keyword: TASK_KW,
                ..
            }
        ) {
            self.home.all.tasks.insert(id);
        }
        let subroutine = subroutine(&typed.1, symbol).expect("it was found there");
        let is_static = self.is_written(owner, symbol, STATIC_KW);
        let made = self.class_scope(owner).and_then(|scope| {
            let span = declared.name.span;
            let writer = Writer::new(self.home, scope, &typed.0, &typed.1, span);
            writer.body(subroutine, !is_static, id)
        });
        self.or_fails(made, id)
    }

    /// The code `id`, which ends the run if it can't be made.
    pub(super) fn or_fails(&mut self, made: Made<CodeId>, id: CodeId) -> Made<CodeId> {
        if let Err(stop) = &made {
            self.home.all.codes[id] = Some(Code {
                steps: vec![Step::Fail(format!("can't be run: {}", stop.why).into())],
                at: vec![stop.at],
                within: "".into(),
                scale: Scale {
                    unit: -9,
                    precision: -9,
                },
                locals: 0,
                reads: Vec::new(),
                reads_objects: false,
            });
        }
        made
    }

    /// A call of the method `symbol`, which `callee` names.
    pub(super) fn call_method(
        &mut self,
        callee: ExprId,
        symbol: SymbolRef,
        args: &[Argument],
    ) -> Made<Expr> {
        let owner = self.owner(callee, symbol)?;
        let base = match self.typed[callee].kind {
            ExprKind::Member { base, .. } => Some(base),
            _ => None,
        };
        let hir = &self.hir[self.typed[callee].hir];
        // `super.f()` and `C::f()` say which one it is.
        let is_named = base.is_some_and(|base| self.keyword(base) == Some(SUPER_KW))
            || matches!(hir.kind, sema::ExprKind::Scoped { .. });
        let typed = self.class_typed(owner);
        let subroutine = subroutine(&typed.1, symbol.symbol).expect("it is declared there");
        let given = self.given(&subroutine.formals, &typed.0, &typed.1, args)?;
        let declared = self.design().symbol(symbol);
        let name = &*declared.name.text;
        let code = |it: &mut Self| {
            let Some((owner, symbol)) = it.written(owner, name) else {
                return it.stop(format!("a call of `{name}`, which is not written here"));
            };
            let code = it.method_code(owner, symbol)?;
            it.reads_code(code);
            Ok(code)
        };
        if self.is_written(owner, symbol.symbol, STATIC_KW) {
            return Ok(Expr::Call(Callee::Code(code(self)?), given));
        }
        let of = base.filter(|&it| !matches!(self.keyword(it), Some(THIS_KW | SUPER_KW)));
        let object = Box::new(match of {
            Some(base) => self.expr(base)?,
            None => Expr::Read(Box::new(self.this()?)),
        });
        let bases: Vec<BodyId> = self.home.all.elaboration.bases(owner).collect();
        let found = (bases.iter()).find_map(|&it| self.virtuals_of(it).find(|it| it.0 == name));
        let callee = match found {
            Some((_, is_task)) if !is_named => {
                self.reads_objects = true;
                Callee::Virtual(self.virtual_name(name, is_task), object)
            }
            _ => Callee::Method(code(self)?, object),
        };
        Ok(Expr::Call(callee, given))
    }

    // -------------------------------------------------------- constructors

    /// A new object of the class `body`, whose constructor is given `args`.
    pub(super) fn construct(&mut self, body: BodyId, args: &[Argument]) -> Made<Expr> {
        let class = self.class(body)?;
        let given = self.constructor_given(body, args)?;
        let code = self.constructor(body)?;
        self.constructed(body, class);
        let object = Box::new(Expr::Object(class));
        Ok(Expr::Call(Callee::Method(code, object), given))
    }

    fn constructor_given(&mut self, body: BodyId, args: &[Argument]) -> Made<Vec<Passed>> {
        let Some((_, new)) = self.written(body, "new").filter(|it| it.0 == body) else {
            return Ok(Vec::new());
        };
        let typed = self.class_typed(body);
        let subroutine = subroutine(&typed.1, new).expect("it is declared there");
        self.given(&subroutine.formals, &typed.0, &typed.1, args)
    }

    /// The code that makes an object of a class what it is at first, and gives
    /// it back: what it extends, then its variables, then what its constructor
    /// does.
    fn constructor(&mut self, body: BodyId) -> Made<CodeId> {
        if let Some(&code) = self.home.all.classes.constructors.get(&body) {
            return Ok(code);
        }
        let id = self.home.all.codes.len();
        self.home.all.codes.push(None);
        self.home.all.classes.constructors.insert(body, id);
        let made = self.constructor_code(body, id);
        self.or_fails(made, id)
    }

    fn constructor_code(&mut self, body: BodyId, id: CodeId) -> Made<CodeId> {
        let typed = self.class_typed(body);
        let own = self.written(body, "new").filter(|it| it.0 == body);
        let own = own.and_then(|(_, new)| subroutine(&typed.1, new));
        let scope = self.class_scope(body)?;
        let (file, _) = self.home.all.elaboration.scope(body);
        let hir = &self.design()[file];
        let span = match own {
            Some(own) => hir[own.symbol].name.span,
            None => self.span,
        };
        let base = self.home.all.elaboration.base(body);
        let extends = self.class_of(body).extends.as_ref();
        let mut writer = Writer::new(self.home, scope, &typed.0, &typed.1, span);
        writer.begins(None, own.map_or(&[][..], |own| &own.formals), true)?;
        if let Some(own) = own {
            writer.function = Some(own.symbol);
            writer.locals(&own.locals, false)?;
        }
        let this = writer.this()?;
        let object = Expr::Read(Box::new(this.clone()));
        let given_back = writer.local((0, 0));
        writer.push(Step::Do(assign(given_back, Ty::Null, object.clone())));
        // `super.new(..)` is its first statement, if it is written.
        let mut stmts = own.map_or(&[][..], |own| &own.body);
        let mut of_base: Option<&[Argument]> = None;
        if let Some((&first, rest)) = stmts.split_first()
            && let StmtKind::Expr(call) = typed.1[first].kind
            && let ExprKind::Call { callee, args, .. } = &typed.1[call].kind
            && let sema::ExprKind::Member { base, name } = &hir[typed.1[*callee].hir].kind
            && &*name.text == "new"
            && matches!(hir[*base].kind, sema::ExprKind::Keyword(SUPER_KW))
        {
            (stmts, of_base) = (rest, Some(&args[..]));
        }
        if let Some(base) = base {
            if of_base.is_none() && extends.is_some_and(|(_, args)| !args.is_empty()) {
                return writer.stop("arguments for the constructor of the class extended");
            }
            let given = writer.constructor_given(base, of_base.unwrap_or_default())?;
            let code = writer.constructor(base)?;
            let call = Expr::Call(Callee::Method(code, Box::new(object)), given);
            writer.push(Step::Do(call));
        }
        for member in typed.1.members() {
            let typed::Member::Data(data) = member else {
                continue;
            };
            let Some(init) = data.init else { continue };
            if writer.is_written(body, data.symbol, STATIC_KW) {
                continue;
            }
            writer.span = hir[data.symbol].name.span;
            let init = writer.expr(init)?;
            let field = writer.field(body, data.symbol)?;
            let place = writer.through(this.clone(), field, data.ty.clone(), true);
            let target = Box::new((Target::Place(place), data.ty.clone()));
            writer.push(Step::Do(Expr::Assign(target, None, Box::new(init))));
        }
        stmts.iter().try_for_each(|&stmt| writer.stmt(stmt))?;
        writer.push(Step::Return);
        writer.settle();
        Ok(writer.finish(Some(id)))
    }

    // ---------------------------------------------------------- interfaces

    /// The signal `symbol` of the interface that a handle at `base` refers to.
    pub(super) fn signal_of(
        &mut self,
        id: ExprId,
        base: ExprId,
        of: &InterfaceTy,
        writes: bool,
    ) -> Made<Option<Place>> {
        let Some(place) = self.place(base, false)? else {
            return Ok(None);
        };
        let signals = self.signals(of.definition);
        let field = self.resolved(id).and_then(|symbol| {
            let is_it = |it: &SymbolRef| *it == symbol;
            signals.iter().position(is_it)
        });
        let Some(field) = field else {
            return self.stop("this member of an interface");
        };
        let field = field as u32;
        let used = &mut self.home.all.classes.used;
        used.insert((of.definition, field, writes));
        let ty = self.typed[id].ty.clone();
        Ok(Some(self.through(place, field, ty, writes)))
    }

    /// The nets and variables of an interface, in the order they are declared.
    fn signals(&self, definition: SymbolRef) -> Vec<SymbolRef> {
        let file = definition.file;
        let hir = &self.design()[file];
        let SymbolKind::Definition { scope, ports, .. } = &hir[definition.symbol].kind else {
            return Vec::new();
        };
        let declared = hir[*scope]
            .members
            .iter()
            .filter_map(|member| match member {
                &Member::Declare(symbol) => Some(symbol),
                _ => None,
            });
        let mut signals: Vec<SymbolRef> = Vec::new();
        for symbol in ports.iter().copied().chain(declared) {
            let kind = &hir[symbol].kind;
            let symbol = SymbolRef { file, symbol };
            if matches!(
                kind,
                SymbolKind::Net(_) | SymbolKind::Variable(_) | SymbolKind::Port(_)
            ) && !signals.contains(&symbol)
            {
                signals.push(symbol);
            }
        }
        signals
    }

    /// The interface of the module that `id` names, as a handle of it.
    pub(super) fn interface(&mut self, id: ExprId, of: &InterfaceTy) -> Made<Option<Expr>> {
        let (names, file) = (self.home.names, self.typed.file());
        let Some(at) = names.interface(self.scope, file, self.typed[id].hir) else {
            return Ok(None);
        };
        let signals = self.signals(of.definition).into_iter();
        let viewed = Viewed {
            definition: of.definition,
            module: self.home.module.id,
            signals: signals
                .map(|symbol| names.declared(at, symbol).map(|it| it.index() as u32))
                .collect(),
        };
        let views = &mut self.home.all.classes.views;
        let at = views.iter().position(|it| *it == viewed);
        let at = at.unwrap_or_else(|| {
            views.push(viewed);
            views.len() - 1
        });
        Ok(Some(Expr::Interface(at as u32)))
    }

    // ------------------------------------------------ of all subroutines

    /// Begins the frame of a call: what it returns comes first, then what it is
    /// given, and last the object it is called on.
    pub(super) fn begins(
        &mut self,
        returns: Option<&Ty>,
        formals: &[Formal],
        on_object: bool,
    ) -> Made<()> {
        self.hidden();
        if let Some(ty) = returns {
            self.push(Step::Begin(0, initial(ty)));
        }
        for formal in formals {
            self.span = self.hir[formal.symbol].name.span;
            self.usable(&formal.ty)?;
            let (_, at) = self.hidden();
            let name = SymbolRef {
                file: self.typed.file(),
                symbol: formal.symbol,
            };
            let is_ref = formal.direction == REF_KW;
            self.frames[0].locals.insert(name, (at, is_ref));
        }
        if on_object {
            self.this = Some(self.hidden().1);
        }
        Ok(())
    }

    /// The code `id` of a function or a task, called on an object if the flag
    /// is set.
    pub(super) fn body(
        mut self,
        subroutine: &Subroutine,
        on_object: bool,
        id: CodeId,
    ) -> Made<CodeId> {
        self.function = Some(subroutine.symbol);
        self.begins(subroutine.returns.as_ref(), &subroutine.formals, on_object)?;
        self.locals(&subroutine.locals, false)?;
        (subroutine.body.iter()).try_for_each(|&stmt| self.stmt(stmt))?;
        self.push(Step::Return);
        self.settle();
        Ok(self.finish(Some(id)))
    }

    /// Keeps of what was read only what those outside can wait for.
    pub(super) fn settle(&mut self) {
        let is_far = |it: &Place| !it.walk.is_empty();
        self.reads_objects |= self.touched.iter().any(is_far);
        (self.touched).retain(|it| matches!(it.var, Var::Module(_) | Var::Global(_) | Var::Far(_)));
        self.touched.iter_mut().for_each(|it| it.walk.clear());
    }
}

/// What a class or a module declares as `symbol`.
fn subroutine(typed: &TypedBody, symbol: SymbolId) -> Option<&Subroutine> {
    typed.members().iter().find_map(|member| match member {
        typed::Member::Subroutine(it) if it.symbol == symbol => Some(it),
        _ => None,
    })
}

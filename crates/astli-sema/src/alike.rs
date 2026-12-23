//! Which generate blocks of what is built are alike, so that a walk does
//! for one what it would do again for each.
//!
//! A generate loop builds a frame for each iteration, and most iterations
//! differ in nothing a check reads: the genvar picks an element, whose type
//! is every other's. Whether that is so is read once off the block's code,
//! not found by evaluating it: a genvar, or a parameter that takes its value
//! from one, varies, and so does what is computed from it, and
//! [`Reads`] looks at where a value that varies stands. Where a type may
//! depend on it, a bound or a count, or where this module does not know what
//! reads it, the iterations are taken to differ. A missed match costs a
//! walk, a wrong one a finding.

use astli_syntax::SyntaxKind::*;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bind::Bound;
use crate::built::{Built, Frame};
use crate::design::{FileId, SymbolRef};
use crate::elab::{BodyId, ChildKind, Elaboration, Walked};
use crate::hir::*;
use crate::resolve::Resolution;
use crate::types::Ty;

/// How many frames that are alike one thread walks at a time.
const CHUNK: usize = 64;

/// What a block's code says of the frames it builds in one body.
#[derive(Debug, Clone, Copy)]
struct Alike {
    /// Each expression has the same type in all of them.
    types: bool,
    /// Typing finds the same in all of them that hold the same children.
    findings: bool,
}

/// What a frame holds, as far as typing reads it.
#[derive(Debug, PartialEq, Eq, Hash)]
enum Held {
    Instance(SymbolRef, BodyId),
    Block(ScopeId),
    Other(SymbolRef),
}

/// Each generate block's frames in `built`, by the body it is built in and
/// its scope, in order: those of one that builds more than one.
fn blocks(built: &Built) -> Vec<Vec<usize>> {
    let frames = built.frames();
    // Each frame's outermost, which stands before it.
    let mut roots: Vec<usize> = Vec::with_capacity(frames.len());
    let mut by_scope: FxHashMap<(usize, ScopeId), Vec<usize>> = FxHashMap::default();
    for (at, frame) in frames.iter().enumerate() {
        let root = frame.parent.map_or(at, |parent| roots[parent]);
        roots.push(root);
        if frame.parent.is_some() {
            by_scope.entry((root, frame.scope)).or_default().push(at);
        }
    }
    by_scope.into_values().filter(|it| it.len() > 1).collect()
}

/// The frames of `built` that typing has to walk, by their places, in
/// order: each but those in which it would find what it finds in one before.
pub(crate) fn distinct(elaboration: &Elaboration, built: &Built) -> Vec<usize> {
    let frames = built.frames();
    let repeated: Vec<usize> = (blocks(built).par_iter())
        .flat_map_iter(|block| {
            let findings = Reads::of(elaboration, &frames[block[0]]).findings;
            let mut seen = FxHashSet::default();
            (block.iter().copied()).filter(move |&at| {
                findings
                    && held(elaboration, frames[at].body).is_some_and(|held| !seen.insert(held))
            })
        })
        .collect();
    let mut walked = vec![true; frames.len()];
    for at in repeated {
        walked[at] = false;
    }
    (0..frames.len()).filter(|&at| walked[at]).collect()
}

/// What `body` holds; `None` where part of it is undecided, which typing
/// tells of each body, or is an instance a `bind` adds, whose connections are
/// not in the block's code.
fn held(elaboration: &Elaboration, body: BodyId) -> Option<Vec<Held>> {
    let (file, scope) = elaboration.scope(body);
    let bound = |at: SymbolRef| at.file != file || elaboration.design().symbol(at).scope != scope;
    (elaboration.children(body).iter())
        .map(|child| match &child.kind {
            ChildKind::Instance { symbol, .. } if bound(*symbol) => None,
            ChildKind::Instance { symbol, body, .. } => Some(Held::Instance(*symbol, *body)),
            ChildKind::Block { body } => Some(Held::Block(elaboration.scope(*body).1)),
            ChildKind::Missing { symbol } | ChildKind::Gate { symbol } => {
                Some(Held::Other(*symbol))
            }
            ChildKind::Undecided { .. } => None,
        })
        .collect()
}

impl Elaboration {
    /// `f` of each frame of `built` and a walk of it, on every core, in the
    /// order of the frames. The iterations of a generate loop share the
    /// types of their expressions where they cannot differ, so that only
    /// the first of them types them.
    pub fn walk_each<R: Send>(
        &self,
        built: &Built,
        f: impl Fn(&Frame, &Walked) -> R + Sync,
    ) -> Vec<R> {
        let frames = built.frames();
        let shared: Vec<Vec<usize>> = (blocks(built).into_par_iter())
            .filter(|block| Reads::of(self, &frames[block[0]]).types)
            .collect();
        let mut alone = vec![true; frames.len()];
        for &at in shared.iter().flatten() {
            alone[at] = false;
        }
        let alone: Vec<usize> = (0..frames.len()).filter(|&at| alone[at]).collect();
        let chunks: Vec<&[usize]> = (alone.chunks(1))
            .chain(shared.iter().flat_map(|block| block.chunks(CHUNK)))
            .collect();
        let mut found: Vec<(usize, R)> = (chunks.par_iter())
            .flat_map_iter(|chunk| {
                let mut walked = self.walk(frames[chunk[0]].body);
                let mut found = Vec::with_capacity(chunk.len());
                for &at in *chunk {
                    walked.move_to(frames[at].body);
                    found.push((at, f(&frames[at], &walked)));
                }
                found
            })
            .collect();
        found.sort_unstable_by_key(|&(at, _)| at);
        found.into_iter().map(|(_, it)| it).collect()
    }
}

/// A walk of a generate block's code for what reads a value that varies
/// from one of its frames to the next. It reaches at least what
/// [`Elaboration::conversions`] and [`Elaboration::operations`] do.
struct Reads<'a> {
    elaboration: &'a Elaboration,
    file: FileId,
    hir: &'a Hir,
    /// One of the frames, which says what a member is selected from.
    body: BodyId,
    /// The declarations in a generate block read so far, by whether their
    /// value varies.
    declared: FxHashMap<SymbolId, bool>,
    /// Whether no type may depend on what varies.
    types: bool,
    /// Whether a condition that varies may rule a branch out.
    guards: bool,
    /// Whether something stands here that typing finds only where it is
    /// evaluated, or gives a reason of its own for a value it leaves unknown.
    guarded: bool,
}

impl<'a> Reads<'a> {
    /// What the code of `frame`, a generate block's, says of it and of
    /// every other frame of the block in the same body.
    fn of(elaboration: &'a Elaboration, frame: &Frame) -> Alike {
        let mut reads = Reads {
            elaboration,
            file: frame.file,
            hir: &elaboration.design()[frame.file],
            body: frame.body,
            declared: FxHashMap::default(),
            types: true,
            guards: false,
            guarded: false,
        };
        reads.scope(frame.scope);
        Alike {
            types: reads.types,
            findings: reads.types && !(reads.guards && reads.guarded),
        }
    }

    /// Takes the frames to differ if `varies`.
    fn differ(&mut self, varies: bool) {
        self.types &= !varies;
    }

    fn scope(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for member in &hir[scope].members {
            match member {
                Member::Declare(symbol) => self.declare(*symbol),
                Member::Assign(assignments) => {
                    for &assignment in assignments {
                        self.value(assignment);
                    }
                }
                Member::Process(process) => self.stmt(process.body),
                _ => {}
            }
        }
    }

    fn declare(&mut self, symbol: SymbolId) {
        let hir = self.hir;
        match &hir[symbol].kind {
            SymbolKind::Net(data) | SymbolKind::Variable(data) => {
                self.declaration(symbol);
                if let Some(init) = data.init {
                    self.value(init);
                }
            }
            SymbolKind::Parameter(_) | SymbolKind::Typedef(_) | SymbolKind::EnumMember { .. } => {
                self.declaration(symbol);
            }
            // An override decides the body the instance builds, which tells
            // frames apart by what they hold.
            SymbolKind::Instance(instance) => {
                self.dims(&instance.dims);
                for arg in instance.parameters.iter().chain(&instance.connections) {
                    self.arg(arg);
                }
                let at = SymbolRef {
                    file: self.file,
                    symbol,
                };
                let elaboration = self.elaboration;
                let interfaces = elaboration.interface_connections(at);
                for (_, connection) in elaboration.connections(at).into_iter().chain(interfaces) {
                    if let Bound::Name(Resolution::Declared(found), _) = connection {
                        self.named(found);
                    }
                }
            }
            SymbolKind::Subroutine {
                scope,
                ports,
                returns,
                body,
                ..
            } => {
                for &port in ports {
                    self.declaration(port);
                }
                if let Some(returns) = returns {
                    self.ty(returns);
                }
                self.locals(*scope);
                for &stmt in body {
                    self.stmt(stmt);
                }
            }
            SymbolKind::Class(_) => self.differ(true),
            // Typing reads none, and a name of one is looked at where it
            // stands.
            _ => {}
        }
    }

    fn locals(&mut self, scope: ScopeId) {
        let hir = self.hir;
        for member in &hir[scope].members {
            if let Member::Declare(symbol) = member {
                self.declare(*symbol);
            }
        }
    }

    /// Whether the value of `symbol`, declared in a generate block, varies;
    /// a type it is declared with that may makes the frames differ.
    fn declaration(&mut self, symbol: SymbolId) -> bool {
        if let Some(&varies) = self.declared.get(&symbol) {
            return varies;
        }
        // One defined by itself has no value in any frame.
        self.declared.insert(symbol, false);
        // An implicit net is the design's, not its file's.
        let at = SymbolRef {
            file: self.file,
            symbol,
        };
        let varies = match &self.elaboration.design().symbol(at).kind {
            SymbolKind::Net(Data { ty, .. })
            | SymbolKind::Variable(Data { ty, .. })
            | SymbolKind::Port(Port { ty, .. })
            | SymbolKind::Typedef(ty) => {
                self.ty(ty);
                false
            }
            SymbolKind::Parameter(parameter) => {
                self.ty(&parameter.ty);
                let varies = parameter.value.is_some_and(|value| self.value(value));
                self.differ(varies && parameter.is_type);
                varies
            }
            SymbolKind::EnumMember { owner, .. } => {
                self.enumeration(*owner);
                false
            }
            _ => {
                self.differ(true);
                false
            }
        };
        self.declared.insert(symbol, varies);
        varies
    }

    fn enumeration(&mut self, id: EnumId) {
        let hir = self.hir;
        self.ty(&hir[id].base);
        for &member in &hir[id].members {
            if let SymbolKind::EnumMember {
                value: Some(value), ..
            } = hir[member].kind
            {
                let varies = self.value(value);
                self.differ(varies);
            }
        }
    }

    fn ty(&mut self, ty: &Type) {
        match &ty.kind {
            TypeKind::Implicit { .. } | TypeKind::Builtin { .. } => {}
            TypeKind::Named(expr) => {
                let varies = self.value(*expr);
                self.differ(varies);
            }
            // The type of a value, whatever the value.
            TypeKind::TypeOf(expr)
            | TypeKind::Matched { value: expr, .. }
            | TypeKind::Index { array: expr, .. } => {
                self.value(*expr);
            }
            TypeKind::Enum(id) => self.enumeration(*id),
            TypeKind::Struct { fields, .. } => {
                for field in fields {
                    self.ty(&field.ty);
                }
            }
            TypeKind::Opaque(_) => self.differ(true),
        }
        self.dims(&ty.dims);
    }

    fn dims(&mut self, dims: &[Dim]) {
        for dim in dims {
            let varies = match *dim {
                Dim::Range(left, right) => self.value(left) | self.value(right),
                Dim::Single(size) => self.value(size),
                Dim::Empty | Dim::Wildcard => false,
            };
            self.differ(varies);
        }
    }

    fn stmt(&mut self, stmt: StmtId) {
        let hir = self.hir;
        match &hir[stmt].kind {
            StmtKind::Block { scope, .. } | StmtKind::Foreach { scope, .. } => self.locals(*scope),
            StmtKind::For { header, .. } => self.locals(header.scope),
            StmtKind::If { condition, .. } => self.guards |= self.value(*condition),
            _ => {}
        }
        hir.stmt_children(stmt, |child| {
            self.child(child);
        });
    }

    fn child(&mut self, child: Node) -> bool {
        match child {
            Node::Expr(expr) => self.value(expr),
            Node::Stmt(stmt) => {
                self.stmt(stmt);
                false
            }
        }
    }

    fn arg(&mut self, arg: &Arg) -> bool {
        match arg {
            Arg::Positional(value) | Arg::Named { value, .. } => {
                value.is_some_and(|value| self.value(value))
            }
            Arg::Implicit { value, .. } => self.value(*value),
            Arg::Wildcard(_) => false,
        }
    }

    /// Whether the value of `expr` may vary. What it is made of that makes
    /// the frames differ is taken down on the way.
    fn value(&mut self, expr: ExprId) -> bool {
        let hir = self.hir;
        match &hir[expr].kind {
            ExprKind::Name(_) | ExprKind::Scoped { .. } => self.name(expr),
            ExprKind::Binary { op, lhs, rhs } => {
                let left = self.value(*lhs);
                self.guards |= left && matches!(op, AMP_AMP | AMP_AMP_AMP | PIPE_PIPE | MINUS_GT);
                left | self.value(*rhs)
            }
            ExprKind::Conditional {
                condition,
                then_value,
                else_value,
                ..
            } => {
                let condition = self.value(*condition);
                self.guards |= condition;
                condition | self.value(*then_value) | self.value(*else_value)
            }
            ExprKind::Select { base, index, range } => {
                let of = self.value(*base);
                let index = self.value(*index);
                let end = range.is_some_and(|(_, end)| self.value(end));
                // The bounds of `[a:b]` give its width, and so does the
                // width of `[a+:w]`.
                self.differ(end || (index && matches!(range, Some((COLON, _)))));
                if self.runtime(*base) {
                    return false;
                }
                // An element of a constant array, held to its bounds, or a
                // block or an instance of an array of them.
                self.guarded = true;
                self.differ(of || index);
                of | index | end
            }
            ExprKind::Member { base, .. } => {
                let varies = self.value(*base);
                if let Some(Resolution::Declared(at)) = self.elaboration.names(self.file).expr(expr)
                {
                    // Which arm of a construct a block's name means is for
                    // each iteration to decide.
                    self.differ(self.in_block(at));
                }
                varies | self.name(expr)
            }
            // What a function gives may be unknown for one argument and not
            // for another.
            ExprKind::Call { callee, args } => {
                self.guarded = true;
                let mut varies = self.value(*callee);
                for arg in args {
                    varies |= self.arg(arg);
                }
                self.differ(varies);
                varies
            }
            ExprKind::Replication { count, concat } => {
                let count = self.value(*count);
                self.differ(count);
                count | self.value(*concat)
            }
            ExprKind::Cast { ty, operand } => {
                let ty = self.value(*ty);
                self.differ(ty);
                ty | self.value(*operand)
            }
            ExprKind::Pattern { ty, items } => {
                let mut keys = ty.is_some_and(|ty| self.value(ty));
                let mut varies = false;
                for item in items {
                    keys |= item.key.is_some_and(|key| self.value(key));
                    varies |= self.value(item.value);
                }
                self.differ(keys);
                keys | varies
            }
            ExprKind::Type(ty) => {
                self.ty(ty);
                false
            }
            // Made of its operands' values and types alone.
            ExprKind::Literal { .. }
            | ExprKind::Time { .. }
            | ExprKind::System(_)
            | ExprKind::Keyword(_)
            | ExprKind::Unary { .. }
            | ExprKind::Postfix { .. }
            | ExprKind::Concat(_)
            | ExprKind::Inside { .. }
            | ExprKind::Range { .. }
            | ExprKind::Assign { .. } => self.operands(expr),
            // What is not looked into here is taken to read what varies in
            // a way that tells the frames apart.
            _ => {
                self.guarded = true;
                let varies = self.operands(expr);
                self.differ(varies);
                varies
            }
        }
    }

    fn operands(&mut self, expr: ExprId) -> bool {
        let mut varies = false;
        self.hir
            .expr_children(expr, |child| varies |= self.child(child));
        varies
    }

    fn name(&mut self, expr: ExprId) -> bool {
        match self.elaboration.names(self.file).expr(expr) {
            Some(Resolution::Declared(at)) => self.named(at),
            _ => false,
        }
    }

    /// Whether the value of `at`, as a frame of the block sees it, varies.
    /// One declared in a generate block, this one or one around it, is a
    /// frame's own.
    fn named(&mut self, at: SymbolRef) -> bool {
        let design = self.elaboration.design();
        let symbol = design.symbol(at);
        if let SymbolKind::Genvar(_) = symbol.kind {
            return true;
        }
        if !self.in_block(at) {
            return false;
        }
        match symbol.kind {
            SymbolKind::Iterator(_) => false,
            _ if at.file == self.file => self.declaration(at.symbol),
            _ => {
                self.differ(true);
                false
            }
        }
    }

    /// Whether `at` is declared in a generate block.
    fn in_block(&self, at: SymbolRef) -> bool {
        let design = self.elaboration.design();
        let scope = design.symbol(at).scope;
        (design[at.file].enclosing(scope, ScopeKind::Generate)).is_some()
    }

    /// Whether `expr` is a net or a variable, or part of one, so that no
    /// part of it has a value before the design runs. A member of an
    /// interface or an object may be a constant one declares.
    fn runtime(&self, expr: ExprId) -> bool {
        match self.hir[expr].kind {
            ExprKind::Name(_) | ExprKind::Scoped { .. } => {
                let Some(Resolution::Declared(at)) = self.elaboration.names(self.file).expr(expr)
                else {
                    return false;
                };
                matches!(
                    self.elaboration.design().symbol(at).kind,
                    SymbolKind::Net(_) | SymbolKind::Variable(_) | SymbolKind::Port(_)
                )
            }
            ExprKind::Select { base, .. } => self.runtime(base),
            ExprKind::Member { base, .. } => {
                self.runtime(base)
                    && matches!(
                        self.elaboration.expr_type(self.body, base),
                        Ty::Packed(_) | Ty::Struct(_)
                    )
            }
            _ => false,
        }
    }
}

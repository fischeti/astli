# The public API

What a caller outside the crates writes. The internal types (`Tokens`,
`Events`) are documented next to their code.

## Two tiers

**A file, a tree.** For a tool that reads one file at a time, the formatter
included:

```rust
let tree = SyntaxTree::read("top.sv")?;        // io::Result
let tree = SyntaxTree::parse("top.sv", text);  // text already in hand

tree.root();            // &SyntaxNode
tree.path();            // &Path, as read or named
tree.source();          // &str
tree.line_col(offset);
tree.diagnostics();     // &[Diagnostic]
tree.unparsed();        // Vec<Diagnostic>, a warning per VERBATIM run
tree.origins();         // what astli-diag renders them against
tree.directives();      // SyntaxTokens: each directive and encrypted envelope
```

`SyntaxTree` owns a private `Session<'static>` and reads the file itself, so an
I/O failure can say why. The session stays private: a tool that needs the tokens or other files is a tier 2 tool.
The transparency check lexes the input again rather than reach into it, which
costs one lex per file.

**An explicit session.** For expanded mode, a custom `Reader` (an editor's
unsaved buffers, the differential harness), or spans compared across files:

```rust
let build = Build::new().include_dir("rtl/include").define("WIDTH", "32");
let mut session = Session::new().building(build);
let file = session.open("top.sv")?;   // Option<SourceId>
let expanded = session.expand(file);  // from the build's definitions
let parsed = parse(&session, file, expanded.macros);  // raw, arities seeded
```

`parse` takes `&Session` because the tree does not borrow the session: tier 2
addresses files by `SourceId`, so more files can be added with `&mut` while
earlier trees stay alive.

**Expanded mode** parses the expansion itself:

```rust
let parsed = parse_expanded(&session, &expanded.tokens);
parsed.span(&token);  // Option<Span>: placed, or None for an added separator
```

Both return `Parsed`. `span` is how a caller finds where a token came from
without knowing which mode made the tree: in raw mode it is the token's range
in the file. `unparsed` is asked for rather than among the diagnostics,
because a tool that only reads names, like the index, has no use for it.
`directives` is a list the parser keeps as it builds the tree, so looking for
a `` `timescale `` or an encrypted envelope takes no walk of every token.

## Text and spans

`astli-text` is what every crate locates things with, and depends on
nothing:

```rust
let mut origins = Origins::new();                 // every buffer, and how includes and macros connect them
let file = origins.add_file("top.sv", text);      // SourceId: a buffer as placed
let span = Span::new(file, start, end);           // a byte range in one buffer
origins.slice(span);                              // &str
origins.line_col(file, span.start);               // LineCol: 1-based, counted in characters
origins.path(file);                               // Option<&Path>: none for a buffer astli made, a command-line define
origins.spelled(span);                            // the span as written, its expansion dropped
origins.reported_at(span);                        // the outermost call: where a message points
origins.include_trace(file);                      // the includes that reached it, outward
origins.trace(file);                              // &Expansion: the calls that placed it, innermost first
origins.placed_through(file);                     // ExpansionId: the same, by id
origins.expansion(id);                            // &Expansion: its name, call, and the `define it read
origins.expansions();                             // (ExpansionId, &Expansion): every one, a call a body writes too

Diagnostic::error(code, span, "message")          // also `warning`; a `Severity` orders by how much it matters
    .pointing("label under the caret")
    .label(other, "a second place")
    .note("…").help("…")
    .fix(span, "replacement");                    // an Edit, which `apply` writes into the text
Disk.read(&path)?;                                // Reader: how a file is read, swapped for an editor's buffers
clean(&path);                                     // `.` and `..` taken out without asking the file system
```

A span is a buffer and bytes, never a line, so it is a `Copy` and compares
cheaply. A line is looked up when a message needs one, in a table built
when the buffer is added ([D10](plan.md#4-decisions)). A buffer seen
through an expansion has an id of its own, so one span says both where its
bytes are written and which call placed them ([D9](plan.md#4-decisions)).
A caller rarely fills an `Origins` itself: a session and a tree each hand
one out.

## Tokens and trees

`astli-syntax` defines the tree and never builds one from source; that is
`astli-parse`'s.

```rust
tokenize(text);                     // Vec<Token>: a kind and a byte range each, trivia included, ending in EOF
SyntaxKind::MODULE_KW.is_keyword(); // one enum for every token kind and every node kind
token.kind.is_trivia();             // whitespace, comments, an encrypted envelope
name_text(r"\cpu3 ");              // "cpu3": a name as the language compares it

node.kind();                        // SyntaxNode, SyntaxToken: rowan's, bound to SyntaxKind
significant_tokens(&node);          // its tokens, trivia left out; `significant_child_tokens` its own
first_significant(&node);           // also `last_significant`, and `significant_range` between them
child_token(&node, &[IDENT]);       // the first child token of one of the kinds

ast::ModuleDecl::cast(node);        // a typed view, its kind checked
module.name(); module.items();      // an accessor per part, in the order `astli.ungram` gives
```

A token holds no text, so the lexer allocates nothing per token; a tree's
tokens hold theirs. A typed view is a node whose kind is checked and nothing
more: each accessor walks the children when it is called, and `None` is a
part the source leaves out or the parser did not reach. The views are
generated from `astli.ungram` ([D16](plan.md#4-decisions)); an accessor is
written by hand only where two parts are of one kind and their place alone
tells them apart. A node's
first and last significant tokens are found from its ends, not by walking
what is between them, since every crate asks for a node's range.

## The raw scan

What a file writes, before anything is expanded, as the preprocessor reads
it: its tokens, its directives and macro references, and its conditional
regions with every branch at once. The parser shapes raw mode from it, the
formatter's transparency check compares directives by it, and `pickle` and
the package walk find each `` `include `` with it.

```rust
let input = session.input(file);            // Input: the file's text and tokens, by index
input.kind(at);                             // SyntaxKind; also `text`, `token`
let all = input.span(0..input.len());       // TokenSpan: token indices in one file

let found = scan(&input);                   // Scan: directives and macro references, in order
let found = scan_seeded(&input, expanded.macros);  // the same, arities known from a table
session.scan(file);                         // scan, of the session's file
found.directives();                         // &Directive: its type, operands and tokens
found.references();                         // &MacroRef: a call, with its arguments
found.includes(&input);                     // each `include, and the name it writes if not a macro's

all_regions(&input, all);                   // Vec<Region>: every `ifdef … `endif, nested ones too
region.branches[0].taken;                   // Taken: the condition its Branch is taken under
span.bytes(&input.tokens);                  // Span: the bytes a TokenSpan covers
```

A span here is token indices, not bytes, since the readers walk tokens:
`bytes` gives the `Span` a diagnostic points at. A reference's arguments
depend on its macro's arity, which raw mode rarely knows, so `scan_seeded`
starts from the table an expansion ends with. `all_regions` finds nested
regions in the same pass as those around them, in the order they open, so a
reader that needs a region's branches before the region around it walks the
list backwards.

## What an expansion recorded

From a place in the text to what expansion made of it, for a reader such
as a language server:

```rust
let expanded = session.expand(file);
expanded.calls;                             // Vec<ExpansionId>: each call a file writes, in order
expanded.call_at(origins, file, offset);    // Option<ExpansionId>: the call over that byte
let wrote = expanded.written_by(origins, id);  // Vec<ExpandedToken>: what it wrote, nested calls too
render(origins, &wrote);                    // as text
origins.expansion(id).def;                  // Option<Span>: the `define it read; none for a built-in
expanded.skipped;                           // Vec<Span>: each branch body not taken, as written
```

The listing is the expansion's rather than the origins', so a file
expanded twice in one session finds each run's calls in its own result.
Only a call a file writes is listed: one a body or an argument writes is
placed by the call around it, and its tokens are among that call's. The
origins list every expansion, `Origins::expansions`, for a reader that
asks which calls read a `` `define ``, wherever they are written. A call
that writes nothing is still listed, which a token's trace cannot find. A
call that builds an `` `include ``'s name is listed, and wrote nothing,
since its tokens became the name. What
a call wrote is filtered from the tokens rather than kept per call, since a
reader asks about one call at a time. A header's spans are its inclusion's,
so a header read twice has two sets of calls and skipped branches, and a
reader that wants one per path chooses, say greying what every inclusion
skipped.

## Diagnostics

A diagnostic points where a token is placed, which inside a macro is text
the user never wrote. `astli-diag` maps it to where it is written, and
renders it for a person:

```rust
let resolved = resolve_all(tree.origins(), tree.diagnostics());  // in order, each said once
let one = &resolved[0];
one.at;                  // the Span the user wrote, the outermost macro call
one.place;               // Place: its path, and the start and end LineCol
one.spelled;             // the text a call stands for, if not at `at`
one.through;             // the calls it came through, innermost first
one.included_from;       // the includes that reached the file
Place::of(origins, span);  // any other span, named as `place` is
write(&mut out, &mut Sources::new(origins), one, Style::plain())?;  // with the source under it
colour(Severity::Error);  // the colour a report of a severity is drawn in; `EXPLAINING` a note's
```

That is all of it: resolving, and the rendering a language server or a
tool calling astli shows a person. The colours are exported so that what
the driver writes besides a report, a status line or a problem that has no
place, matches the reports beside it. The formats `astli --diag` writes for a
program, `short`, `github`, `json` and `gitlab`, are the command's, in the
driver: what they write is what the command promises, versioned with it
([D18](plan.md#4-decisions)), and a tool that wants a format of its own
builds it from a `Resolved`, which holds every place it would name.

## Names across files

```rust
let (summary, diagnostics) = astli_index::summarize(&mut session, file);
let index = Index::new(summaries);    // Vec<Summary>, in filelist order
index.reachable(&["soc_top"])?;       // Result<Vec<usize>, UnknownTop>
index.ordered(&files);                // dependencies first

astli_index::names(&parsed.root);     // Vec<Name>: token and Role, in order
astli_index::renamed(&parsed.root, |name| Some(format!("p_{name}")));
```

A `Summary` holds names and `path:line:col` locations, not spans, so it is
`Send` and outlives its session: summaries are made per file in parallel, as
each file is its own unit, and one index is built from them. Files that are
one unit are expanded in order in one session, each with
`Session::expand_from` and lowered with `lower_after`, and their summaries
and HIRs make an `Index::one_unit` and a `Design::one_unit`. A file is its
position in the summaries. `Summary::new` reads a tree in either mode,
with the `Origins` its spans resolve against, the one part of a session it
needs; `summarize` expands and parses first, which is what a filelist needs.
`names` is the walk a `Summary` is read from, and `renamed` writes a tree's
text with the names its closure answers for replaced.

A `Summary` holds no attribute. The `astli_test`, `astli_should_fail` and
`astli_sweep` marks are the driver's to read, the one reader of them, which
also refuses what is wrong with one: a summary made to find a design's files
would otherwise walk attributes it never needs.

## Semantics

```rust
let hir = astli_sema::lower(&parsed);  // Hir, from a tree in either mode
for member in &hir[hir.root()].members { … }
hir.expr_children(expr, |child| …);  // each Node, Expr or Stmt, it is made of
hir.attributes(Attributed::Symbol(symbol));  // &[Attribute]: `(* keep *)` on it, in order; also `Stmt`, `Process`
println!("{hir}");                     // a line per member or statement
```

A `Hir` is arenas addressed by `ScopeId`, `SymbolId`, `StmtId`, `ExprId`,
`BindId` and `EnumId`, indexed on the `Hir` itself. It holds spans and no syntax node, so
files lower in parallel and a HIR outlives its tree; its spans resolve
against the session that parsed it. The types are the API, with public
fields and no accessors, since every analysis walks them whole. What
lowering knows it records, so that no reader works it out again: the scope
declaring each symbol, or holding the `bind` that adds an instance, whether
a scope holds what is not lowered and so may declare anything, how a
parameter was declared, which of a definition's parameters an instance may
override, the enum declaring each member and the typedef naming it. What
each statement and expression is made of is listed once, by
`stmt_children` and `expr_children`, so that a walk matches only the kinds it
treats apart and recurses into the rest. A `Process` and an `Instance` have,
beside the keyword or the name a diagnostic points at, the `extent` of the
whole construct, its attributes left out. A type
is a value, copied into each declarator it is written for, which adds its
unpacked dimensions; an enum is the one written, whatever the copies, so
that its members know it. `hir.types()` lists every type, wherever it is
written. Attributes are in a table of their own, asked by what they stand
on, since few things carry one: a declaration's stand on each symbol it
declares, and a process's, asked by its body, apart from those of the
statement it runs. An `Attribute`'s value is an expression of the same
arena, which `exprs` and `opaques` leave out, so that a walk of the code
does not meet it. What takes the whole design it leaves as written: a name alone
after `bind` may be a definition or an instance. `Display` is for tests and
debugging, and its format may change.

```rust
let design = Design::new(hirs);        // Vec<Arc<Hir>>, in filelist order
let names = design.names(file);        // &Names, for one FileId, resolved when first asked
names.expr(id);                        // Option<Resolution>, a name's, an opaque region's or a hierarchical member's
design.symbol(symbol_ref).scope;       // ScopeId: where it is declared
hir.enclosing(scope, ScopeKind::Class); // Option<ScopeId>: the class around it, or definition, generate block
accesses(&design, file, names);        // Vec<Access>: what reads and writes what, how, and where
```

A `Design` holds what files share: the definitions namespace and the
packages, and so what each `bind` binds into, decided once for all who ask.
It shares its HIRs, so a design made again after an edit keeps
the files that did not change, and resolves each file once, from whichever
thread asks first. A
`Resolution` is `Declared(SymbolRef)`, `Unknown`, whose `reason()` says why
as an unknown value's does, or `Undeclared(Searched)`, which says where the
name was looked for: the scopes around it, a package, or a class. The lints and `check` read it, and only
`check` reports the last, worded by where it looked. A net a name declares
by its use is `Declared` too, a symbol of its scope named by its first
use, so every analysis reads it as it reads a net declared with `wire`.
Whether a name declares one depends on what other files declare, so the
symbol is the file's `Names`', numbered after its HIR's own:
`design.symbol` finds it, `names.implicit()` lists them, and
`design.is_implicit` tells one apart. Every name is an
expression, so `expr` is the one lookup: an implicit `.name` connects an
`ExprKind::Name`, and a name an opaque region spells is an
`ExprKind::Loose`, which says what it may refer to but not how it is used.
`names.loose()` lists those.

An opaque region is held once, in the HIR's arena, and addressed by an
`OpaqueId`: `hir.opaques()` lists each with its names, its span and its
`Construct`, either the syntax kind sema left as written or a name for a
construct with no kind of its own, such as a `port expression` or an
`include` not followed. Its `Display` is the construct's name, short and
stable, since a report names it and a table of the constructs sema does not
model is generated from them. The region is in an arena rather than in
each variant that holds one so that a reason can point at it in a few
bytes.

```rust
let sites = Sites::new(&design, file, &origins);  // one FileId's, its spans those of `origins`
for site in sites.at(source, offset) { … } // each Site whose spelled span holds the offset
sites.iter();                              // every Site of the file, in the order spelled
```

`Sites` is the way in from a cursor: every name a file's HIR holds, by
the span `Origins::spelled` gives it, sorted and searched. A `SiteKind`
is a `Use` with its `Resolution`, a `Declaration` with its `SymbolRef`, or
a name that is no expression: an instance's `Definition`, the `Formal` a
`.name` override or connection names and the one a `Positional` one is
given to, an import's `Package` and `Imported` item, a `bind`'s `Target`,
and a struct's `Member` where it is used and `Field` where it is
declared. The place is the spelled one, so a name a macro wrote is found
at the `` `define ``'s body or the call's argument, once per expansion,
and a header's names are found by the header's `SourceId` in the unit's
origins. A `Design` holds no origins, so `Sites` is made from the file's
and kept by the caller beside them, rather than kept by the design as
`Names` is; it answers with a `Span` of that store, which the caller
turns into a path and a range before it outlives the design.

```rust
let found = astli_sema::check(&elaboration, file, None);  // Vec<Diagnostic>
let origins = session.into_origins();                // what they render against

let built = Built::new(&elaboration, &tops);         // what the tops build
let found = astli_sema::check(&elaboration, file, Some(&built));
let found = astli_sema::check_built(&elaboration, &built);  // Vec<(FileId, Diagnostic)>
let found = astli_ir::check(&elaboration, &built, &synthesized);  // the same, of the hardware built
built.frames();                                      // &[Frame]: each body built, then its blocks, each naming its parent
built.bodies(&design, definition);                   // each Frame of a distinct body the tops build for it
built.frame_of(body);                                // Option<usize>: the frame of a body built for sure
```

`check` resolves the file, compares each instance with its definition, and
each variable's drivers in the definitions no top reaches, at their
defaults.
Its spans are those of the file's session; `Session::into_origins` keeps what
they resolve against once the session is gone, and is `Send` where a session
is not, so the driver lowers files in parallel and renders afterwards.
`Built` holds what the tops build and no elaboration: which generate blocks
are built, which definitions are reached, and a frame for each body built and
each block built in one. `check_built` reports what only those bodies' values
reveal, a value whose type does not convert or an operand no operator takes,
what each `$fatal`, `$error` and `$warning` built says, a parameter without a
default left without a value; each is one pass over all of it, which `check
--top` reports beside what `check` finds in each file. `Built` holds no check
itself, so what a walk of the tree found is apart from what is reported of
it, and the width lints read the same frames. A body has no parent, so the
bodies a definition has under the tops are found from them: `bodies` gives
each one once, with the path that first reaches it, for a value shown once
per body ([L12](lsp.md#decisions)).

```rust
let elaboration = Elaboration::new(Arc::new(design));  // queries over the design, which it owns
let elaboration = Elaboration::with_tops(Arc::new(design), &["soc_top"]);  // the same, applying only the `bind`s the tops reach
let body = elaboration.body(definition);      // Option<BodyId>: a package, a definition at its defaults
elaboration.value(body, parameter);           // Value: Bits, Real, String or Unknown
value.parts(&ty);                             // Option<Parts>: a struct's members or an array's elements, each a Value
elaboration.type_of(body, parameter);         // Ty
elaboration.expr_type(body, expr);            // Ty, by itself before its context sizes it
elaboration.eval(body, expr);                 // Value, at the type it has by itself
elaboration.attribute(body, &attribute);      // Value: an attribute's there, `1'b1` where it writes none
let walked = elaboration.walk(body);          // Walked: expr_type and eval, each expression once
walked.reaches(index, range);                 // Option<(i64, i64)>: the indices a constant select reaches
walked.context(rhs, Root::Given(&ty), |context| …);  // each expression rhs evaluates, where it stands
walked.eval_in(&context);                     // Value: at its context type, or converted to its target
walked.case_type(selector, &labels);          // Ty: what a case's selector and labels are compared at
elaboration.symbol_type(body, symbol_ref);    // Ty of a declaration the body sees
elaboration.names(file);                      // &Names, the design's
elaboration.reach(body, access.place?);       // Option<Range<u64>>: the bits a select names
elaboration.member(body, expr);               // Option<MemberTy>: the struct member `a.b` names
let coverage = elaboration.coverage(body, stmt)?;  // Option<Coverage>: which values each item of a `case` matches
coverage.unmatched();                         // Option<CaseValue>: a value no item matches, `default` aside
coverage.items()[i].as_ref()?.contains(value); // bool: whether item `i` matches the value at an index
elaboration.body_at(file, scope);             // BodyId: the defaults what a scope holds is evaluated at
elaboration.blocks(body);                     // Arc<[BodyId]>: the generate blocks a body builds, its instances aside

let top = elaboration.top("soc_top")?;        // Option<BodyId>, a definition at its defaults, else a package
let set = [("Depth", TopSetting::Literal("16".into()))];  // the text of a literal, as `-G` takes it
let top = elaboration.top_with("tb_fifo", &set)?;          // Result<BodyId, TopError>
elaboration.top_values(top, "Mode")?;         // Result<Vec<TopValue>>: an enum's members, a bit's 0 and 1
let mode = elaboration.top_value(top, "Mode", "Bypass")?;  // a number or a member's name, held to the type
(mode.short(), mode.integer());               // "Bypass" for a point's name, "1" for `-G`
elaboration.children(top);                    // Arc<[Child]>: instances, generate blocks built
elaboration.child(body, instance);            // Option<(SymbolRef, BodyId)>: its definition, and the body it builds in `body`
elaboration.connections(instance);            // Vec<(SymbolId, Bound)>: each port connected, and to what
elaboration.overrides(instance);              // Vec<(SymbolId, ExprId)>: each parameter overridden, and with what
elaboration.interface_port(port);             // Option<Option<SymbolRef>>: the interface an interface port names
elaboration.dump(top);                        // the tree as `astli elab` prints it
let hierarchy = Hierarchy::new(&elaboration, &[top]);  // the tree as data: each body once, its parameters and ports
blocks.enter(block);                          // bool: whether a walk keeping `blocks` may enter one more generate block
```

An `Elaboration` computes each answer when first asked and keeps it, so a
query takes `&self` and one elaboration serves a whole design. It is
`Sync`: threads share it and run its queries at once, each answer computed once or, when two ask at the same time, by both. An expression's own type and value are not kept, as most are asked once; a walk that asks at every level of an expression asks a `Walked` instead, which keeps them for one body and one thread. A `Context` is an expression where it stands: its own type, the type the expression around it evaluates it at, and the target it is given to, if any; a conversion is where one differs from the next, so `a` in `wide = a * b + 16'd3` is converted from 8 bits to 16. It depends on the expressions around it, which the HIR does not link, so `context` walks down from a root the reader knows the place of: by itself, at a type, or given to a target, as each conversion is; given, an untyped pattern and a fill take the target's type. `eval_in` is the value there, `8'hff + 8'h01` given to 9 bits `9'h100` and to 8 bits 0. `conversions` walks one frame of a `Built` and gives each place a value is given to something of a type, or two are compared, with what it stands in, which is what typing checks and the width rules size. A body is where values are computed, addressed by `BodyId`. A
`Value` is `Unknown` where sema cannot evaluate, which is not the `x` a
`Bits` may hold, and a `Ty` is where sema cannot type. Either carries an
`Unknown`, whose `reason()` says why: an opaque region, by file and
`OpaqueId`; a `Construct` not modelled; what only running the design
decides; what the standard makes an error; a name nothing declares, where
no region left opaque or package two files declare hides it, as the
resolution records apart from itself; a package two files declare, with
the one kept; what a construct sema cannot
decide builds; a parameter given no value; a budget spent; a cycle. What is
computed from an unknown keeps its reason, the first operand's where two
are unknown, so that a cascade leads to one root. A reason is `Copy` and
twelve bytes, and `Value` and `Ty` are no larger for it. An `Unknown` is
equal to every other and hashes as nothing, so two bodies that differ only
in why a parameter is unknown still share, and no memo splits on a reason;
`reason()` is the one way to tell two apart.

```rust
use astli_sema::typed::{TypedBody, ExprKind, Place};
let walked = elaboration.walk(built.frames()[frame].body);
let typed = TypedBody::new(&walked, &built, frame);  // one frame of a Built, typed
let all = TypedBody::each(&elaboration, &built, |typed, walked| …);  // Vec<R>: f of each frame's, in parallel
let packages = Built::packages(&elaboration);  // the packages, a frame each, typed the same way
let walked = elaboration.walk_in(added.body(), added.file());  // the walk of a `Member::Added(added)`, written in its `bind`'s file
typed.members();                              // &[Member]: in source order, each generate construct its blocks
typed.file();                                 // FileId: whose HIR ids its nodes keep; a `Member::Added`'s is its `bind`'s
typed[expr].ty;                               // Ty: what its value has where it stands
typed[expr].stands;                           // Stands: in a class, a branch ruled out, or beside what is evaluated
typed.events();                               // each &Event a statement or an assignment waits for
typed.conversions(|conversion| …);            // each value given to something of a type, or compared
typed.place(&walked, &built, expr);           // Option<Place>: where what a name resolves to is declared
typed.value(&walked, expr);                   // Option<Value>: where it is a constant, folded there when asked
typed.operands(expr, |operand| …);            // what its kind holds, in order
typed.dump(&walked, &built);                  // a line per member, statement and expression
```

The typed body is what a reader below the HIR walks, a synthesis frontend
or a check of what is built, so that none of them works out the queries'
answers again or holds them to each other: one frame of a `Built`, its
members in source order, each generate construct replaced by the blocks it
builds, each instance with its child's body and frame and a connection for
each of its definition's ports, in the definition's order. What a `bind` adds follows them, each instance a typed body of its own, as its overrides and connections are written in the `bind`'s file, and evaluated in the body it binds into. A subroutine
has its formals, with their directions, types and defaults, and its return
type; a block, a loop and a match have the variables they declare; and a
frame lists the nets its names declare by their use, marked as such, and
the genvar of the iteration it is, with its value. Its statements and
expressions are arenas of its own, addressed by `typed::StmtId` and
`typed::ExprId`, each node keeping the HIR id it stands for, so a span or
a message is the HIR's; a process carries its own `span` and `extent`. So
are attributes: a member's `symbol`, a process's `body` and a statement's `hir` are what `Hir::attributes` is
asked by, and `typed.body()` is where their values are evaluated. An expression carries its own type and the type
its value has, and a conversion is a node, `ExprKind::Convert`, saying
what it changes, width, signing, states or the kind of type, and `How`
its bits move: an operand extended on the left, a value given to a
target, a stream left-aligned in one, or a value unpacked into a stream,
which a lowering to hardware has to tell apart. `value` folds
a constant at its type there when it is asked, through the `Walked` that
typed the body; a parameter's and an enum
member's is `Elaboration::value`'s. A name
carries the symbol it resolves to, and `place` gives its `Place` when asked,
the frame and the symbol, so that each iteration of a generate loop has its
own variables; a package's member is at the package's body, whose frame
`Built::packages` holds. A call carries the subroutine sema resolves it to. It is built by one walk of a frame,
from `Walked::context`, `eval_in` and the elaboration's queries, holds no
state between runs, and is dropped by its reader: `each` builds one frame
per task, so a thread holds one at a time. `check` and the built lint rules
read it: its operators, selects, edges and enums, and through `conversions`
each value given to something of a type or compared, each expression's
`stands` telling whether the frame evaluates it. A body is shared by the
instances given the same values, but its typed body is per frame, as
each frame's names are its own places. `typed` is a module rather than
names at the crate's root, as its `Member`, `Expr` and `Stmt` stand
beside the HIR's.

A concurrent assertion is a statement, `StmtKind::ConcurrentAssertion`. Its
`property` is a `Property` tree: its boolean expressions are typed by
themselves, beside what the frame evaluates, and a form that is not read is
`Unsupported` at its place, `property.hir`. `typed.sampled(&walked, call)`
says whether a call is a sampled value function, `$past`, `$stable`,
`$changed`, `$rose` or `$fell`, and if so what it samples, how many cycles
back and its gate, or why it is not read. `clock` and `disable` are what is
written: `None` is none written, where a `default clocking` or a `default
disable iff` of the scope, or the clock of the `always` around it, applies.
The typed body lists no label: the name of an assertion is the `Label` symbol
of its scope whose statement is the HIR's `stmt.hir`.

`Bits` is an integral value of any width with four states
a bit, and carries the standard's operators. A `Ty` is structural: a
`Packed` type is its width and `Shape` (scalar, vector, packed array,
struct, enum), and `ArrayTy` and `StructTy` are unpacked; its composite
parts sit behind an `Arc`, so a `Ty` clones cheaply and crosses threads. A
struct or enum knows its declaration: the typedef's `SymbolRef`, each
member's file and span, an enum's members as symbols. Two of one shape
declared apart are different types. A handle's `ClassTy` is its class's
`SymbolRef`, every specialization of a parameterized class the one class,
and `Ty::Null` is `null`'s.

A `Coverage` counts a `case`'s selector values by index, an enum's
members in order or an integral type's values from 0, and `value` turns
an index back into a `CaseValue`, a member's `SymbolRef` or `Bits`; each
item's `Matched` is a set of indices, `partial` where a label sema cannot
evaluate may match more. The values are counted rather than described,
since a set of indices is all a rule asks of them: which no item matches,
and which two items share. `unmatched` is the question asked most, by
every reader that needs to know whether a `case` with no `default` leaves
a path, so it is one call.

`blocks` gives the generate blocks a walk that
stays inside one definition needs, without elaborating its instances, as
`children` would.

A top's parameters are set by name, as a simulator's `-G` names them,
not by `SymbolId`, since a driver has names from a command line or an
attribute and no HIR. A setting is the text of a literal or a `TopValue`,
one entry point for both, so a sweep's value and a `-G` share the body
they build alike. `top_values` and `top_value` take a top's body rather
than its name, because a parameter's type may depend on one before it:
the caller reads each in the body that sets the ones before. Each refusal
is a `TopError` of its own, for the driver to word.

The instance tree is a walk, not a structure: `children` lists what a body
holds once built, each `Child` an instance of a definition with the body its
overrides give it, a generate block with its own body, a definition no file
declares, or a construct sema cannot decide. An instance says whether its
definition is certain, which it is not where two files declare its name,
so no walker tests that again. A walker stops at `Elaboration::DEPTH`, as a
definition may instantiate itself, and every walk stops there, so what
`check` sees is what `elab` shows. Bodies are shared, so a body has no depth
of its own for `children` to stop at, and one built with the parameters of
an instance above it holds its own body: the limit is the walker's, which
`children` says. A walker also keeps a `Blocks`, which
lets it enter `Elaboration::BLOCKS` generate blocks and no more: a body's
children are built for whoever asks first, so the bound on nested loops
is the walk's, and what one walk sees does not depend on another. Instances whose parameters are equal
share a body, so a walk is cheap where the tree is wide. A walk over a
body's members finds an instance's body with `child` rather than by
searching `children`.

`Hierarchy` is that walk done once, as data: each body the tops build,
numbered as the walk first finds it, with its definition's parameters
and their values, its ports and their types, and its children, an
instance naming its body by number. It is what `elab --json` writes and
what the explorer shows of the tree, each rendering it its own way, so
sema holds no JSON. Its places are spans of the design's files, which
the caller resolves against the origins it holds.

Arguments are given to formals by one function, `bind`, for a call's
arguments, an instance's overrides and its connections alike: what a
formal is given is a `Bound`, an expression or what the name of a `.name`
or a `.*` refers to, with the span the name is written at, so a rule
reporting on a connection needs no binding of its own. `connections` and
`overrides` are `bind` over an instance's ports and the parameters it may
override, and `unconnected` the ports it gives nothing, each saying
whether the instance writes it so, `.b()`, or leaves it out: `check`
reads it for an interface or `ref` port, and a lint rule for an input.

## The word IR

```rust
let built = Built::new(&elaboration, &[top]);
let modules = Modules::new(&elaboration, &built);
let found = modules.each(|module| check(&module));  // in parallel, each dropped once read
let mut module = modules.lower(id);                 // or one, when it is wanted
modules.settle_resets(&mut module);                 // to the constants every instance gives its inputs
module.state().flops;                               // the bits it holds in registers that hardware reads
module[port.signal].name;                           // `gen_lane[0].valid`, `bus.valid`
for node in &module.nodes { /* node.kind, node.uses.writes, node.source */ }
let list = modules.assertions(id);                  // the concurrent assertions, lowered when asked
list.assertions[0].property;                        // a tree: `Value`, `Implication`, `Delay`, `Unsupported(why)`
list.samples[0];                                    // `$past(x, 2, en)`: operand, cycles, gate, clock, declared values
```

`astli_ir` borrows an `Elaboration` and a `Built` and holds neither, and no
module but the one it hands out, which borrows nothing: a design's modules
together are larger than its source, and most readers want each once. Ids are
a module's own, `ModuleId` alone being the design's. What the graph means is
in [`ir.md`](ir.md).

`assertions` lowers on its own: a module, its nodes and the readers of them
neither change nor pay for it. What an assertion computes is in
`Assertions::values`, an arena of its own whose operands are ids of it and
whose reads are signals of the module, as `modules.lower(id)` numbers them. A
value is `Plain`, or `Sampled` for what a sampled value function gives, whose
`Sample` says of what. A `Sample` keeps what the variables its operand reads
are declared with, as `Declared`: the default sampled value, which is no reset.
An assertion has its `directive`, `label` and `place` (`gen_lane[0]`), its
`clock` and `disable` with the defaults of its scope applied or the reason
they are not, and the typed statements it runs where it passes and fails:
`Names::typed(assertion.scope)` finds them. What is not read is `Unsupported`
at its place, with why, and never left out.

```rust
let text = |source: &Source| …;                     // what an opaque node was lowered from
let (old, new) = (Version::new(&a, &text_a), Version::new(&b, &text_b));
for Compared { new, changes, .. } in diff(&old, &new, tops) { /* each pair of modules once */ }
```

```rust
let printer = Printer::new(&modules);  // names each module once, for all it prints
let verilog = printer.print(&module)?;  // Verilog, or every error with its file
verilog.text; verilog.left_out;  // a warning for each write only simulation does
```

```rust
for (file, diagnostic) in astli_ir::check(&elaboration, &built, &[top]) {
    // a variable two things drive, anywhere in what is built, and what the
    // tops given build that is not hardware, or not lowered yet
}
```

`check` lowers every module, whichever tops are given, as it is what a design
is checked with; a reader that wants to know of one node or link reads why it
is `Opaque` instead.

```rust
let names = modules.names(id);                   // what the names in a module stand for
for scope in names.scopes() { names.typed(scope) }  // (&Walked, &TypedBody), a generate block's its own
names.signal(scope, file, expr);                 // Option<SignalId>, of the lowered module
```

`Names` is for who runs what is not hardware, as the simulator does a
testbench: it joins a typed body to the signals of the module lowered from
it. The operators, selects and conversions such a reader needs of a `Value`
are in `astli_sema::ops`, the ones a constant is evaluated with.

Printing gives an error for each thing in the module that is not lowered,
the one `check` gives below a synthesized top where it has one, so a module
is printed whole or not at all.

```rust
let clocks = Clocks::new(&modules);  // lowers and holds every module
for instance in clocks.instances() {
    for register in clocks.registers(instance) {  // followed now, in what order or thread you like
        register.clock; register.reset;  // each Reach an origin, its edge and what is between
        clocks.module(instance).nodes[register.node];
    }
}
```

```rust
for (module, nets) in clocks.modules().iter().zip(clocks.reset_nets()) {  // or clock_nets
    nets.carries(signal, bit);  // the first instance where that bit is a reset
    nets.made;                  // the operations and registers that make one
}
```

```rust
clocks.known = known;  // the clocks a project names, and what it says is safe
for crossing in clocks.crossings() {  // data one clock's register gives another's unsafely
    crossing.from; crossing.to; crossing.clocks; crossing.hazard;
}
```

`Clocks` borrows nothing and keeps no answer, so a reader that needs one
again keeps it.

## Formatting

```rust
let text = astli_fmt::format(&tree, &Options::default())?;  // Result<String, Refusal>
```

A `Refusal` is the transparency check failing: a formatter bug, caught before
the text is returned. It names the input offset where the output departs.
`Options` holds the knobs of [D7](plan.md#4-decisions) as public fields; the
driver reads them from `astli.toml`, so the library has no `serde`.

`astli_fmt::unformatted(&tree)` returns the nodes `format` writes as they
were read, for lack of a rule. The `unformatted` example sums them over the
corpus, which is how the next rule is chosen.

## Linting

```rust
let (waivers, invalid) = Waivers::read(&tree);  // Waivers, Vec<Diagnostic>
waivers.covers(rule, at)  // whether a finding of `rule` at bytes `at` is waived
let found = astli_lint::lint(&tree, &waivers, &Config::default());  // Vec<Diagnostic>
let fixes: Vec<&[Edit]> = found.iter().map(|it| it.fix.as_slice()).collect();
let (fixed, applied) = astli_text::apply(tree.source(), &fixes);  // String, usize
let fixed = astli_lint::fix(&tree, &config);  // Option<(SyntaxTree, usize)>: pass after pass
config.set("lowrisc", Level::Allow)?;  // a group, or one rule by name
config.set_option("port-name-suffix", "input", &["i_*"])?;  // as `astli.toml` spells it
```

A rule's name is its diagnostics' code. A diagnostic's `fix` is the edits
that do away with it, empty when it has none; it lives on `Diagnostic`
rather than in the linter, since an editor offering it reads only
diagnostics, and `apply` takes it whole or not at all. `astli_lint::fix`
is what `lint --fix` and the language server's fix all both run: lint,
apply, parse again, until nothing is left to fix. It takes a tree and
returns one, reading and writing no file, so the server fixes a buffer
with it. `RULES` lists every rule with its
`Group`, which sets its default level, so `--list` is read off it, and the
`RuleOption`s it takes. An option's values are strings, as configuration
writes them, a flag's `true` or `false` too, so a driver reading
`astli.toml` needs to know no option's kind, and `astli-lint` no `serde`. A rule
reports through `SyntaxTree::span`, which gives a node's range in the file.

```rust
let linter = Linter::new(&elaboration, Some(&built), &synthesized, &clocks, [&config]);  // once: what every file spells, and what `built` builds
linter.lint(file, &origins, &waivers, &config)  // design and built rules
config.needs(Layer::Design)          // whether to build a design at all
config.needs(Layer::Built)           // whether `--top` gives a rule more
```

A rule's `layer()` is what it reads: a `Tree`, a file of a `Design`, or
what is `Built`, each made from the one before, so `needs` asks for a
layer or one above it. `lint` runs the tree rules, and `Linter::lint` the
design rules, and the built rules when the linter was given a `Built`.
`Linter::new` walks `Built::frames`, and those of `Built::packages`,
whose values no top decides, through `Elaboration`'s public
queries for the widths and the operations the built rules read, a frame on each thread, so
the elaboration behind them is one pass and the rules run in parallel:
what a width rule tolerates is the linter's, not sema's. Typing a body
is most of what the linter costs, so one walk of each serves the width
rules and those that read its operations, and it is given the levels its
files are linted under, to walk for neither where none leaves such a
rule on. The word IR is made only where a rule that reads it is on, and
for `bit-counting-function` only where one of the tops is synthesized. For
that rule, `inferred-latch`, `incomplete-sensitivity` and
`read-before-write` each module is dropped once read; the rules on clocks
and resets keep them all, to follow a clock through them. `Waivers` holds
no tree, so it is read off the tree as written in the parallel pass and
used after every tree is gone. It is read apart from `lint`, and the
waivers that do not parse come with it, so a file's are read once and
what is wrong with them reported once, however many layers they waive.
`covers` asks it of a place in the file as written, which is how the
language server checks a waiver it is about to offer.

## What a build passes

Include directories and `+define+`s arrive together from a filelist or a
command line, and a `Build` holds both. `Session::building` lexes the
definitions once, as `` `define `` lines in a `<command-line>` buffer, which
gives them provenance for free, and every `expand` starts from them, over
the coverage constants every tool predefines, in a `<predefined>` buffer.
Turning `+define+NAME=VALUE` into a name and a body is the driver's, like the
rest of filelist syntax.

Expanded mode uses a build to decide what the text *is*. Raw mode can use one
only to learn macro arities (`parse`'s `seed`), and the formatter never does
([D15](plan.md#4-decisions)). Reading filelists is the driver's job, not
`astli-preproc`'s, and reading a manifest is `astli-package`'s.

## Packages

```rust
let root = Root::find(&dir)?;            // Result<Option<Root>, Error>: the package around dir, as a run's root
let root = Root::read(&manifest)?;       // Result<Root, Error>: one named outright
let workspace = Workspace::find(&root)?; // Result<Option<Workspace>, Error>: its root, members and patches
root.tables;                             // RootTables: pins, descriptions, tops, tests, simulator, profiles
root.workspace;                          // Option<WorkspaceTable>: `[workspace]`
let package = &root.package;             // Package: what a dependent sees
package.root;                            // what every path in the manifest is relative to
package.sources;                         // absolute, inside the root
package.manifest;                        // Manifest: what its astli.toml says, as written
package.manifest.fmt;                    // toml::Table, the driver's to read
package.walk(&Walk::own(package, &workspace.patches))?;  // Result<Vec<PathBuf>, Error>: its files, sorted
package.manifest.dependencies;           // BTreeMap<String, Requirement>: from astli.toml or Bender.yml
package.manifest.dev_dependencies;       // the same, for the package's own runs only
Package::at(&dir)?;                      // Result<Package, Error>: a dependency, read as a dependent sees it
bender_dependencies(&text)?;             // the dependencies of a Bender.yml's text
Manifest::parse(astli, bender)?;         // Result<Manifest, Malformed>: the same from text, as a mirror holds it
let deps = Dependencies::ordered(&package, found, requires)?;  // what resolution found, in bender's order
let enabled = deps.select(&package, &selection)?;   // the features each enables, settled once for the design
deps.replaced(&package, &declared)?;    // Vec<bool>: which units an override replaces
let files = package.files(&walk, &deps.include_dirs(), &Disk)?;  // Files: walked, units, headers, and the build
let dep = &deps.packages[0];             // Dependency: a name, a Package as a dependent sees it, what it needs, its Walk
dep.package.files(&dep.walk, &deps.include_dirs_of(dep), &Disk)?;
```

A `Package` holds its `Manifest`, what `[package]` and the tables of a
design say as written, and beside it the sources and include directories
it names, checked and made absolute, with public fields as a `Hir` has.
`Manifest::parse` is the one reading of a manifest's text, so a mirror's
and a checkout's say the same. `[fmt]` and `[lint]` stay
tables, since what their keys mean is the driver's, and the formatter and
the linter take no `serde` to read them. What only a run at the package
reads is a `Root`'s, beside its `Package`, and what a run decides of a
package, the features enabled, the files a checkout holds and the patches
in force, is a `Walk`, which a walk takes beside the package: the
manifest's type holds what the manifest says.

A `Dependency` is a package like the root, read by `Package::at` wherever
it was located, so its files are walked and told apart by the same code
([P17](packages.md#decisions)). The driver resolves them with
`astli-resolve` and hands each, with the names it depends on, to
`Dependencies::ordered`. `Files::build` holds the package's
include directories, then its dependencies', and after them its walked
files by path suffix (`Build::include_files`). `Build::resolve` is the
one search for an `` `include ``, asking a `Reader` which candidate it
holds: the expander asks its session's, discovery, telling headers from
units, the one `Package::files` is given, and `pickle`, inlining them,
asks `Disk`, each taking the directives from `Scan::includes`. Given the
same reader they find the same header. `Package::files` reads what each
file holds through its reader, so an editor's unsaved buffer counts as
it would saved, but which files there are is the walk's, on disk. A file
that is found and cannot be read is the expander's `include-not-found`,
saying why, rather than a reason to search on.

`astli-resolve` fetches what a dependency names by `git` and chooses its
versions. It and `astli-package` serve the driver, and their API follows
what the driver needs, so the umbrella re-exports neither.

```rust
let store = Store::from_env()?;          // the shared cache, ASTLI_CACHE_DIR or the user's
let mirror = store.mirror("axi", url)?;  // Mirror: cloned on first use, locked while written to, its fetches reported by name
let mirror = store.fetched("axi", url)?;  // the same, fetched unless this run cloned or fetched it already
mirror.versions()?;                      // Vec<(Version, ObjectId)>: its vX.Y.Z tags
mirror.rev("main");                      // Option<ObjectId>: a branch, a tag or a commit
mirror.file(commit, "astli.toml")?;      // Option<Vec<u8>>: read without a checkout
mirror.manifests(commit, &dir)?;         // (Option<String>, Option<String>): its astli.toml and Bender.yml in dir
let lock = Lock::read(&path)?;           // Option<Lock>: astli.lock, the commit each package resolved to
let resolution = resolve(&store, &roots, &Overrides { pinned, patches }, &lock)?;  // Resolution: one version of each, for the root and then a workspace's members, preferring the lock
resolution.packages[0];                  // Resolved: name, origin (with its commit, from a repository), version, what it requires directly, revs
resolution.packages[0].checkout(&store)?;  // Located: where its files are, checked out on demand, written once and read-only
resolution.reached(&package);            // BTreeSet<&str>: the packages its design holds, by name
resolution.load(&store, &root, &package, note)?;  // Loaded: those dependencies, read and ordered, which are described and which on disk, each warning given to `note`
Lock::of(&resolution);                   // the lock it makes, to write

```

## Rules

- **Modules are private.** Each library crate is `mod x;` plus a curated
  `pub use` list, which *is* the API. The exceptions are namespaces whose
  names would crowd the crate root and collide with its own:
  `astli_syntax::ast`, a hundred typed views, and `astli_package::mark`,
  what marks a span of a message as a name, a version, a path or a code.
- **A test is not a reason to export.** An integration test that needs an
  internal is a unit test in the wrong file. `astli-parse`'s integration
  tests go through `SyntaxTree` and `parse_expanded` alone; what tests a rule or the event list
  directly lives beside it in `src/`.
- **One umbrella crate.** `astli` re-exports each library crate whole, as a
  module, with no features yet, but the four that serve only the driver,
  `astli-package`, `astli-resolve`, `astli-lsp` and `astli-sim`; the driver is
  `astli-cli`. The
  crates it re-exports share one version, so the umbrella's version names
  a set that fits.
- **Each library crate stays usable alone.** `astli preprocess` needs no
  grammar, for example.

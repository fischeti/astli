# Limitations

Conformance we chose to trade away, and what would justify closing each gap.
Unfinished grammar belongs in [`grammar-coverage.md`](grammar-coverage.md)
instead. Where a limitation can announce itself at runtime (a diagnostic, a
refusal), make it do that as well.

## Lexer

### `` `begin_keywords `` holds within one file

The lexer keeps the stack of versions as it reads a buffer, so a version a
file names does not reach a file it includes, or the next file of a
compilation unit read with `--single-unit`, as the standard has it. A version it does not define is
read as the one in force, without an error. **Revisit when** real input
relies on either. **Where** `astli-syntax/src/lexer.rs`

### Token kinds have no external oracle

Round-trip proves every byte lands in one token, not that the kind is right.
Kind audits in `astli-syntax/tests/it/lexer.rs` and the parser stand in for
one. **Revisit when** a wrongly kinded token reaches formatter output.

### A UDP's table a macro writes lexes as code

Its `endtable` may be in another macro or in none, so the lexer cannot tell
where the table's symbols end, and reads them as ordinary code: the bytes
survive, but the kinds inside are meaningless. The corpus has no such table.
**Revisit when** real input has one.
**Where** `astli-syntax/src/lexer.rs`

### A `translate_off` comment is a comment

Code between `// pragma translate_off` and `// pragma translate_on`, or the
same pair under a tool's name, is read like any other. Synthesis
tools skip it, and so does a `slang` behind Yosys by default, but the
standard gives a comment no meaning, and simulators and Verilator read the
code: hiding it would hide a testbench's code from the tool checking it.
So `check` reports what such a region lacks, as cva6's `instr_tracer` in
the benchmark designs, and below a synthesized top what in it is no hardware, as
the strings iDMA traces with in MemPool. **Revisit when** a synthesis-only
build needs these regions gone and an `` `ifndef SYNTHESIS `` cannot stand in.
**Where** `astli-preproc`

## Preprocessor

### Diagnostics report physical positions

`` `line `` renumbers what `` `__LINE__ `` and `` `__FILE__ `` expand to, but
diagnostics, the tree and every other position stay where the text physically
is, so a user can open the file at the line reported. It never occurs in the
corpus, even in generated code. **Revisit when** a generator relies on it to
point diagnostics at its own source. **Where** `astli-text/src/origins.rs`

### Macro arity is guessed when unknown

Raw mode sees no definition for 95% of references. A `(` on the same line opens
an argument list unless a definition in scope says the macro is nullary. That
is wrong 12 times in the corpus, all from one `` `define WITH iff ``
([`preprocessor.md`](preprocessor.md#raw-mode-three-levels)). A wrong guess is
the wrong tree over the right bytes. `astli parse -I/-D` seeds arities by
expanding first, and parsing with the macros that expansion defined. The
formatter never seeds ([D15](plan.md#4-decisions)),
so for it the guess is permanent. **Revisit when** a misread call costs
formatting on real input. **Where** `astli-parse/src/source.rs`,
`astli-cli/src/cmd/parse.rs`

### A directive with a defined end is given the whole line

`` `timescale ``, `` `default_nettype `` and four others take the rest of their
line as operands, so code following them on that line would sit inside the
`DIRECTIVE` node, and an expansion would keep it as trivia that no rule reads
([D20](plan.md#4-decisions)). Bytes survive. There are 16 occurrences in the
corpus, none followed by code. **Revisit when** something reads those
operands. **Where** `astli-preproc/src/directive.rs`

### A kept directive a macro writes is dropped from the expansion

Only a `` `timescale `` or the like written in a file is kept
([D20](plan.md#4-decisions)): a macro's would carry its body's line
continuations. It still ends at the body's next one, so the text after it
is expanded. None of the corpus's 24 kept
directives is in a macro body. **Revisit when** one is. **Where**
`astli-preproc/src/expand.rs`

### A macro call cannot be assembled from two pieces of text

In `` `define A(x) x(1) `` invoked as `` `A(`FOO) ``, `` `FOO `` is expanded as
nullary where it is written, and `(1)` is left as body text. Closing this means
rescanning a mixed-origin stream, which is a much larger machine. None in the
corpus. **Revisit when** one appears. **Where** `astli-preproc/src/expand.rs`

### An `` `include `` cycle is caught by path, not identity

Paths are cleaned textually, because reading goes through `Reader` and cannot
assume a real filesystem. Symlinks and hard links read as different files, and
the depth limit of 200 is the backstop. **Revisit when** a real tree loops
through a symlink. **Where** `astli-text/src/origins.rs`,
`astli-preproc/src/include.rs`

### Only the standard's predefined macros are defined

Expansion starts from the coverage constants of §40.3.1
(`` `SV_COV_CHECK `` and the rest) and the build's defines. What a simulator
adds of its own, such as `` `VERILATOR `` or `` `XCELIUM ``, is undefined,
so an `` `ifdef `` on one takes its `` `else ``. **Revisit when** a
design needs one; a build can define it meanwhile. **Where**
`astli-preproc/src/build.rs`

### A conditional region does not cross a file boundary

An `` `ifdef `` in a file and an `` `endif `` in a file it includes do not
pair. The include is inside the region, so whether it is followed at all is the
region's own question. None in the corpus. **Revisit when** real input does
this. **Where** `astli-preproc/src/conditional.rs`

### An expression a conditional in a macro body tests is not substituted

`` `ifdef D``arg `` in a body tests the name its argument makes, but
`` `ifdef (D``arg && E) `` tests the names as written, so the paste does not
read and the branch is never taken. None in the corpus. **Revisit when** real
input does this. **Where** `astli-preproc/src/expand.rs`

### Every `` `include `` reads and lexes its file again

Each inclusion is a new buffer, in the same session and across the sessions of
a parallel run, even when an include guard then skips it all. Expanding
opentitan re-lexes about 12 MB of headers, some 50 ms of 0.66 s single-threaded;
walking their `` `define ``s into each unit's table costs more, and a cache
cannot skip that. `fmt` never follows includes. A shared store would hold each
path's text, lines and tokens behind an `Arc`, with placement left per session.
**Revisit when** a UVM-heavy run shows lexing matters, or the language
server's rebuild after a header changes does ([L8](lsp.md#decisions)).
**Where** `astli-text/src/origins.rs`, `astli-preproc/src/expand.rs`

## Parser

### The verbatim fallback guesses which keywords open a body

`function`, `task`, `class`, `interface`, `property`, `sequence` and
`clocking` only sometimes open a body (`extern function`, `typedef class`,
`virtual interface`, `assert property`, `default clocking cb;`). The statement
decides: a keyword earlier in it that makes it a prototype or a type, the token
before, and the two after. A wrong guess is bounded: a mismatched closer ends
the run, so at most the enclosing construct goes verbatim. **Revisit when** a
file's verbatim rate stands out from its neighbours'.
**Where** `astli-parse/src/delimiters.rs`

### A construct missing its closer falls back whole

When a shell never reaches its closer, the parser rolls back to the opening
keyword and the whole construct becomes one `VERBATIM` node, after its body was
already parsed. The closer can be missing because it is in a ragged region,
because a macro supplies it, or because the buffer is half-typed. Better:
speculate only over short ambiguous prefixes, commit once a construct's
keyword is consumed, and let the formatter decide what to do with a node that
has errors. **Revisit when** an editor or LSP needs structure from incomplete
buffers, or when the formatter shows it costing real input.
**Where** `astli-parse/src/item.rs` (`close`, `generate_region`, `class`)

### A type is decided by shape, never resolved

Two names in a row are a declaration, and a `(` after the second makes it an
instantiation, because nothing else in the language is written that way. So
`nonexistent_t x;` parses silently, and `INSTANTIATION` does not say whether
it is a module or an interface. A name with ranges where a type or a value
may stand, `.data_t(nib_t [3:0])`, is a part-select in the tree: sema reads it
as a type once the name resolves to one, and `fmt`, which resolves nothing,
keeps the space before the `[` as it was written, so `nib_t[3:0]` stays tight.
**Revisit when** something needs to know what a name means. That is name
resolution over a compilation unit. **Where** `astli-parse/src/decl.rs`,
`astli-fmt/src/rules/expr.rs`

### Region classification leaves out the bodies the fallback guesses about

A region is live when each branch balances the pairs the fallback counts, but
the seven keywords it guesses about are left out, closers included, since a
wrong guess would call ragged a region that balances. So is `randsequence`,
which shares `endsequence` with `sequence`. A region handing a `function`
across branches is called live. A branch is read alone, inside a fence at its
end, so the damage stays inside the region. **Revisit when** such a region
appears. **Where** `astli-parse/src/delimiters.rs`, `astli-parse/src/source.rs`

### An event passed as an argument opens with its edge

`e(posedge a or negedge b)` and `e(posedge a iff en)` parse, flat as an event
control's list, but `e(a or negedge b)` is kept as written: until the edge it
reads as a sequence `or`, and only the formal's type, which the parser does
not know, says it is an event. No repository in the corpus passes an event
joined by `or` at all. **Revisit when** real code passes one whose first
signal has no edge.
**Where** `astli-parse/src/expr.rs` (`argument`)

### Nesting past 256, and a tree past 2048 deep, is left as written

Rules recurse once per level, so past 256 open nodes the construct at the
cursor becomes one flat `VERBATIM` with a `nested-too-deep` warning. A long
left-associative chain nests without recursing, so the builder also flattens
anything below depth 2048 into a `VERBATIM`, with the same warning, wherever
it falls, even where `astli.ungram` names no `Verbatim`. The corpus peaks at
584 (a generated `|` chain). **Revisit when** real code reaches either limit.
**Where** `astli-parse/src/lib.rs` (`MAX_NESTING`), `astli-parse/src/build.rs`
(`MAX_DEPTH`)

## Formatter

### A chain of postfixes or mixed operators 2048 deep overflows the formatter

A chain of one operator is walked in a loop, but `a.b.c…`, `a[0][0]…`,
`f()()…` and `a + b - c + …` recurse once per link. On the 2 MB a thread gets,
a release build overflows somewhere past 1000 links, and on the 1 MB of the
Windows main thread, which formats a single file, past about half that. Real
code chains a handful. A language server dies with it too, and its client
starts it again ([L13](lsp.md#decisions)). **Revisit when** a real file does.
**Where** `astli-fmt/src/rules/expr.rs`

### A generate block named before its `begin` is laid out as a statement

`if (P) gen_a : begin ... end else ...` puts `else` on the line after `end`,
since the rule for `if` sees a labelled statement, not a block. Neither the
corpus nor sv-tests names a generate block that way. **Revisit when** real
code does. **Where** `astli-fmt/src/rules/stmt.rs`

### The formatter indents with spaces only

Alignment pads with spaces, and tabs would bring a tab width into every
width it measures; the lowRISC guide asks for spaces anyway. **Revisit when**
a project asks: tabs to indent, spaces to align. **Where**
`astli-fmt/src/doc.rs`

### Some parentheses, argument lists and calls are left unformatted

`PAREN_EXPR` 0.4%, `ARG_LIST` 0.3% and `CALL_EXPR` 0.1% of the corpus's tokens
are written as they were read where their rules give up on a shape.
**Revisit when** they are the largest share left: find which shapes first,
then write rules for them. **Where** `astli-fmt/src/rules/`

### Macro arguments are written as they were read

An argument is balanced text the grammar never parses, so `` `CHECK(a==b) ``
keeps `a==b`, and an argument written over several lines keeps its shape,
moved as a block. Only the space around each argument is the formatter's.
They are 3.0% of the corpus's tokens. **Revisit when** that share is the
largest left: parsing an argument that is one whole expression, and keeping
the rest as text, would close most of it. **Where**
`astli-fmt/src/rules/list.rs`

### A `` `define `` with a `\` that cannot move keeps its `\`s

A `\` inside `` `"…`" ``, right after ``` `` ``` or right after a line comment
cannot move without changing the tokens or the expansion, and its
`` `define `` is then left as written, so its other `\`s do not line up
around a fixed one. 12 of 1745 continued `` `define ``s in the corpus, all
with a comment. **Revisit when** a style lines up the rest around it.
**Where** `astli-fmt/src/verbatim.rs`

### Small node kinds move as a block

`GENERATE_REGION` 0.3%, `INSIDE_EXPR` 0.2% and `STREAM_EXPR` have no rule, and
a `DIRECTIVE` 1.6% needs none: the fallback places it right, and a
`` `define `` body must stay byte for byte. `LITERAL_EXPR` 0.8% is literals
written in pieces, left as they are on purpose. **Revisit when** one of them
is the largest share left. **Where** `astli-fmt/src/rules/mod.rs`

### A long statement after `always_ff @(…)` aligns far right

It breaks inside its expression, aligned under the chain's start: a chain
with no opener has no indented fallback, and the `begin`/`end` the guide wants
are tokens the formatter may not add. **Revisit when** a chain gets an
indented form. **Where** `astli-fmt/src/rules/expr.rs`

### `fmt` with nothing named formats only what the walk finds

The package's walk yields its `.sv`, `.svh`, `.v` and `.vh` files under its
sources. A header of another extension, such as `.inc`, or one outside the
sources, is found only through the `` `include``s that name it, which takes
reading every file first: on OpenTitan, 50 of `fmt --check`'s 710 ms. Such a
header is formatted when named. **Revisit when** a project keeps headers the
walk cannot find. **Where** `astli-package/src/walk.rs`

## Lint

### Rules that need a list from the project are left out

verible's `forbidden-macro` and `banned-declared-name-patterns` check against
names a project supplies. Options per rule exist, `[lint.rules.<name>]`, so
each would be a rule taking a list. **Revisit when** a project asks.

### Only tree rules fix what they find

`unused-import` would delete the import, but a design rule's finding carries
no fix: its span may be text a macro wrote, and a finding the rule got wrong,
in a region sema does not see into, would break the build. `explicit-begin`
and `$psprintf` in `invalid-system-task-function` have fixes that keep the
meaning and are not written yet. **Revisit when** someone asks for one.
**Where** `astli-lint/src/rules/`

### A rule that needs more than the raw tree is left out

`macro-string-concatenation` reads a `` `define ``'s body, which the tree
keeps as tokens and never parses, and which a design rule sees only as what
each call expands to. **Revisit when** a project asks.

### `forbid-reg` skips a `reg` in a macro's argument

A definition may paste its argument into a name, as `` name``_t ``, and a
tree rule sees the call as written, without the definition, which may be
in a header the file never reads. Reporting there would rename what the
macro declares, so `` `DECL(reg) `` goes unreported even where it expands
to a `reg` declaration. **Revisit when** a tree rule can read the
definitions a file's calls expand, and tell a pasted argument from one
used whole.
**Where** `astli-lint/src/rules/tokens.rs`

### A reset is known only where a flop takes it asynchronously

A flop's asynchronous reset is the signal of its event control that its
`if` tests, so no rule needs a name. A synchronous reset has no shape of its
own: `if (!rst) q <= '0;` under the clock alone is an enable loading a
constant as well. So `reset-in-logic`, and `reset-kind` asked for `async`,
judge a signal only if it resets another flop asynchronously, and find nothing
in a design whose flops all reset synchronously. `reset-kind` asked for
`all-async` reports each of those, but a flop without a reset no less.
**Revisit when** such a project asks: its tops' reset ports would be named in
`astli.toml`.
**Where** `astli-lint/src/hardware.rs`

### A reset inside a struct is not followed into an instance

A port wider than one bit that holds a reset is followed from a flop that
takes it, but not down into an instance where none does, so what logic makes
of it there is not reported. **Revisit when** a design passes its resets in
a struct. **Where** `astli-ir/src/clocks.rs` (`Clocks::reset_nets`)

### Bits synchronized apart are not known to meet again

`clock-crossing` accepts one bit through two flops, and does not ask
whether another bit of the same source goes through two flops of its own and
the two are used together, as a binary counter sent through one synchronizer
a bit is. Two resets of one clock are not compared either: a register that
one clears, feeding one that it does not, is common and harmless unless the
first can fire alone, which only the project knows. **Revisit when** a
project asks, with what it would then have to name.
**Where** `astli-ir/src/crossings.rs`

### A clock is named by a whole signal

`[top.NAME.clocks]` takes a signal's path, not a bit of it, so the clocks of
a `logic [3:0] clk` get one name or none. **Revisit when** a design keeps
several clocks in one vector and needs them named.
**Where** `astli-lint/src/hardware.rs` (`know`)

### `signal-name-style` allows a name ending in `_` and a number

lowRISC's guide forbids `foo_1`, since synthesis names a bus's nets that way;
verible's rule of the same name does not check it, and astli keeps the name's
meaning. **Revisit when** someone asks, as a rule of its own.

### A `case`'s values are counted only where they are few

`case-incomplete` and `case-overlap` know which values an item matches
for an enum's members and an integral selector of at most 16 bits, one
value at a time ([S75](sema.md#decisions)). A wider selector, a constant
one, and a value with an `x` or `z` are not judged. An item is matched
as each body the tops build evaluates its labels, so without tops
neither rule runs, and a `case` in a generate branch no body builds is
not judged. **Revisit when** a design's bug hides in
a wider `case`: a set of patterns, rather than of values, would count it.
**Where** `astli-sema/src/elab/coverage.rs`

### `inferred-latch` judges only what lowers, and names no path

A latch is found in the hardware a process lowers to
([ir.md](ir.md#how-the-language-lowers)), so a process that does not lower
is not judged, nor what no top builds. The message does not say which path
leaves the variable unassigned, since the graph holds the condition as a
value and not as the branches written. Conditions are not related to each
other, so a path no input can take, such as `a` true and then `a` false,
counts. A latch nothing reads is not reported, nor one that only a
hierarchical name in the same file reads from another module.
**Revisit when** a finding is hard to trace to its path in real code.
**Where** `astli-lint/src/hardware.rs` (`latches`)

### `incomplete-sensitivity` tells signals apart by their declaration

As for `inferred-latch`, a process that does not lower is not judged. A list
names declarations, so two instances of one interface, or two blocks of one
generate loop, have the same signals: `always @(a.valid)` that reads
`b.valid` as well is not reported. A list that names an operation, `a & b`,
counts as waiting for each operand, though a change of one may leave the
result as it was, and one that names any bit of what an index picks from
counts as naming the bit picked. An `always @*` does not wait for what a
function it calls reads by itself, which is not reported either.
**Revisit when** a design hides a mismatch in one of these.
**Where** `astli-lint/src/hardware.rs` (`unlisted`)

### `read-before-write` judges only an `always_comb`

As for `inferred-latch`, a process that does not lower is not judged, and
conditions are not related to each other. An `always @*` with the same
mistake is not reported: with a nonblocking assignment it runs again once
the variable changes, so nothing is wrong, and the graph does not keep which
assignment made a value. A read by an index that is not constant counts only
if the process assigns every bit it may pick. A read in a function the
process calls is reported at the process.
**Revisit when** a design hides the mistake in an `always @*`.
**Where** `astli-lint/src/hardware.rs` (`early`)

### `always-ff-registers-only` judges a reset and an enable by their shape

Nothing says which signal is a synchronous reset, a clear or an enable, so
each is told by what it loads: a condition of one signal with constants on
one side and no further condition is a reset or a clear, whatever the
signal is, and one with data on one side and nothing on the other is an
enable. So `if (en) q <= d; else q <= '0;` passes as a clear on `!en`. A
synchronous reset and a clear look alike, so the first in a process that
waits for its clock alone is its reset. A reset value that is not a constant
reads as data, so a synchronous reset to an input is a mux; an
asynchronous one is known from the process's events, and loads what it
likes. A register two statements load is told apart from another
by its members and its constant indices alone: `q[i] <= a; q[j] <= b;` is
reported though `i` and `j` may differ, while a loop that loads one
register on each pass, the last winning, is not. A select's index is not
judged either, so `q <= d[a + b]` passes too. A constant is what reads no
net, variable or port, whatever the parameters' values, so a loop's
variable inside a process is none, and `if (i > 0)` in a loop is logic. A function's call is a constant only where it evaluates at the
definition's defaults, since one with no arguments may read a signal.
**Revisit when** a reset or an enable the rule misjudges turns up in code
that enables the rule.
**Where** `astli-lint/src/rules/registers.rs`

### `mixed-operator-parentheses` reads only binary operators, and no widths

A `?:` whose condition or value is an unparenthesized operator, as
`s ? a : b | c`, passes, as does a unary operator against a binary one, as
`!a == b`: both are read the same way by most, and a rule over them would
fire on idiomatic code. Nor is a comparison inside `&` told apart by width:
`en & state == IDLE` is a one-bit and meaning what it says, while
`mask & addr == base` on wide operands is more likely a mistake, and only
sema's widths see the difference; the rule is a tree rule, so it fixes both
alike.
**Revisit when** a `?:` or a unary operator is misread in code that enables
the rule, or a project wants the wide comparison denied as a mistake.
**Where** `astli-lint/src/rules/expressions.rs`

## Semantics

### Lowering drops some details without a trace

A region sema does not read is told where it stands, and
[`constructs.md`](constructs.md) lists every kind of one. A detail of a
construct it does read has no such mark when the HIR has no field for it: a
UDP's table, a drive or charge strength, a union's `tagged` and `soft`, a
class's lifetime, a bin's `wildcard`. Nothing astli reports depends on
one, but a tool built on sema cannot tell a design that writes one from a
design that does not. **Revisit when** such a tool needs one, with a field on
the kind that carries it. **Where** `astli-sema/src/lower.rs`

### No check evaluates what is in a class

A class's names resolve and its expressions are typed
([S9](sema.md#decisions), [S47](sema.md#decisions)), but no width lint
compares inside it, and what `check` reads is the class itself, not its
specializations, so there its parameters have no value, and what depends on
them no type. A member of what a function returns, `f().m`, has its type, but
`check` does not say that the class lacks it, and one of an array method's
iterator, `item.m` over a queue of handles, is unknown; nor is it known what
`q.push_back(x)` does with its argument, which may then be an output. A method
or a constraint defined outside its class, `C::f`, where `C` is not declared
around it, is opaque, as when a package includes the class from one file
and defines its methods in another's scope. **Revisit when** a rule needs
a value inside a class. **Where** `Design::class_of`,
`astli-sema/src/lower.rs`

### A property is typed in part

The typed body types the forms a checker of properties reads: a clock, `|->`,
`|=>`, `##`, `and`, `or`, `not` and the boolean expressions, with the sampled
value functions in them ([S81](sema.md#decisions)). Any other form, a
repetition, `until`, `if`, `case`, a match item, `.triggered`, `.matched`,
`.ended`, an implication or `not` where a sequence stands, and a property or
a sequence the design declares, stands as `Unsupported` at its place and
nothing within it is typed. A sampled value function with a clocking event
argument is not read by `TypedBody::sampled`, as the HIR does not keep the
event; nor is one with a number of cycles that is no constant of at least 1.
`$sampled` is a plain call. An assertion with no clock or no `disable iff`
written has `None`, and the typed body does not apply the `default clocking`
or the `default disable iff` of its scope, nor the event of an `always`
around it. A clock within a property also holds for what follows it, up to the
end of the parentheses it stands in (16.13.3), which the tree does not keep:
`a ##1 @(c) b |-> d` and `(a ##1 @(c) b) |-> d` are the same there, though `d`
has the clock `c` only in the first. No width lint compares inside a property, an
instance's arguments are not matched to its formals, and a formal typed
`sequence` or `property` has no type sema models. **Revisit when** a rule needs
what a property means, a design relies on a clocking event of a sampled value
function or has an assertion of more than one clock, or `check` is to report
what a compiler rejects in one. **Where** `astli-sema/src/typed.rs`,
`astli-sema/src/lower/body.rs`

### Nothing in a covergroup is evaluated

Its names resolve and are read ([S39](sema.md#decisions)), but a bin's
values, ranges and transitions are not evaluated, so no bin is checked
against what its cover point can take, and a bin is no name: `cp.low` in
a cross's `binsof` resolves nothing past `cp`. A covergroup sampled by
`@@(begin f)` leaves its event opaque, and one that `extends` a base
class's is opaque whole. **Revisit when** a rule
checks coverage, or `check` is to report what a compiler rejects in a
covergroup. **Where** `astli-sema/src/lower.rs`

### A method defined through an interface port is unchecked

`task port.name; ... endtask` defines, in a module, a method the port's
interface declares with `extern` and exports through a modport. Its name
belongs to the interface, which sema does not connect to the module's
definition, so the definition is opaque: its names count as uses, but none
is resolved, and its body is not typed. **Revisit when** `check` is to
report what a compiler rejects in such a body, or a call through the port
needs the definition. **Where** `astli-sema/src/lower.rs`

### A modport restricts only where sema knows which one

What a port reaches is held to its modport ([S76](sema.md#decisions))
where its declaration names one, or its connection selects one by name
or passes on a port that names one. A generic port's, `interface.mp bus`,
is not, as its members resolve nowhere; nor is a port whose modport comes
down through two instances, the parent's port naming none either. A
modport expression listed as an `output` is not held to be assignable, a
member written of an input that is an unpacked struct is not told, and an
import's prototype is not compared with the subroutine's declaration.
**Revisit when** a body keeps the modport its port is given, which costs
a body per modport, or a design is found that a compiler rejects for one
of these. **Where** `astli-sema/src/check.rs`

### A clocking block's signal is found only beside it

`cb.name` resolves to what the block names it for only in the block's own
file, after the block ([S38](sema.md#decisions)); through an interface
port or a virtual interface, `bus.cb.valid`, it has its type
([S87](sema.md#decisions)) but resolves to nothing, so a testbench driving
an interface through its clocking block drives nothing sema sees.
**Revisit when** a drive through a clocking block is to be checked from
another file. **Where** `Resolver::hierarchical`

### A declaration a macro wrote gets no name lint

Its user can change it only in the macro ([S10](sema.md#decisions)), often
a library's, so `unused-*` and `undriven-signal` skip it, and `unconnected-input` an instance a macro writes. A macro that declares a signal no one reads, or an instance that leaves an input out, goes unreported.
**Revisit when** a project asks for the macro's definition to be reported
once instead. **Where** `astli-lint/src/rules/`

### A name spelled anywhere sema cannot see counts as a use everywhere

Whether another file reads a signal through a `bind`, or through a
hierarchical name that does not resolve ([S30](sema.md#decisions)), such
as one going up the tree, is known only by name: any file spelling `sig`
in an opaque region, or naming `up.sig`, keeps every signal called `sig`
from `unused-signal` and `undriven-signal`. **Revisit when** names up the
instance tree resolve against the tree `--top` builds. **Where**
`Linter::maybe_used`

### `check` does not know which generate branches exist

Without a top, an instance in a generate construct may never be built, so
`check` looks for no definition of it, and what its connections get wrong
is a warning ([S13](sema.md#decisions)); `check --top` knows for what its
tops build ([S26](sema.md#decisions)). **Revisit when** the tops are known
without being named: a package's manifest (M10).

### A member of an unnamed generate block is not found by name

`genblk1.sig` is unknown: no path names an unnamed block but its
`genblk` name ([S25](sema.md#decisions)), which only the tree numbers, and
the HIR declares no symbol for it ([S30](sema.md#decisions)). A struct's
member has a type, which `Elaboration::expr_type` gives, and no symbol.
**Revisit when** a lint misses a signal read this way. **Where**
`astli-sema/src/resolve.rs`

### A class's methods are matched by name alone

`check` says that a class lacks a method it inherits `pure` or implements
([S96](sema.md#decisions)), but not that the one it has takes other arguments
or is not `virtual`, nor that two interface classes it takes the same name
from disagree on it, and it follows no interface class to find a member
inherited from one. **Revisit when** a design has such a mistake that `check`
should have found. **Where** `astli-sema/src/classes.rs`

### `check` reports a subset of what typing rejects

`&&` or `||` on a handle, which other tools accept, is not reported, nor
a handle given one of another specialization of its class, or of a class
that implements an interface class and is not related to it
([S94](sema.md#decisions)). A `ref` or `output` argument, and the key an associative
array is indexed by, or a pattern for one gives, are not compared either
([S50](sema.md#decisions)). Of what is given to an unpacked array, a fill
such as `'0`, a replication and the items of a concatenation are not
compared with its elements, nor a `string` given to a dynamic array or a
queue of bytes, which `slang` accepts though the standard asks for a cast.
`new[n]` given to anything but a dynamic array is not reported, nor is
`new[n](a)` given to a queue or a fixed array, or one whose `a` is no array
([S92](sema.md#decisions)). `this` by itself has no type, so neither it nor
`new this` is compared. **Revisit when** a design's mistake hides in one.
**Where** `astli-sema/src/typing.rs`

### What an array method may be called on and with is not checked

An array method has the type the standard gives it
([S88](sema.md#decisions)), and what it is given to is checked, but not the
call: a `find` or a `map` without its `with`, a `reverse` with one, a
`with` whose value is no condition where one is due, a `sort` of elements
no operator compares, a method that returns nothing used as a value, or an
index asked of a `[*]`. **Revisit when** a design gets one wrong.
**Where** `method_type` in `astli-sema/src/elab/call.rs`

### A `let` has a type and no value

A parameter, a width or a generate condition computed from a `let` is told
as unsupported ([S40](sema.md#decisions), [S83](sema.md#decisions)), and so
is a use whose type takes an argument's value, `W'(x)` over a formal `W`.
An argument a formal without a type stands for is typed by itself, where
the expression it is put into may be wider: `add(a, b)` given to more bits
than `a` and `b` have keeps the carry, and its arguments are listed at
their own width. The `let`'s own expression is not checked with the types
a use gives it, nor is an argument that cannot be cast to its formal's
type, or a `let` that uses itself, reported. **Revisit when** a design
computes a constant with one. **Where** `let_type` in
`astli-sema/src/elab/call.rs`

### A type parameter's restriction is not held to

`type enum E` admits only an enum, but sema lowers it as any type parameter,
and neither its default nor an override is compared with the kind of type it
names. **Revisit when** a design's mistake hides in one. **Where**
`astli-sema/src/lower.rs`

### Some names declared twice, and some nets a procedure writes, are not reported

A name is not reported declared twice where either declaration is a
constraint, a prototype or a region left opaque, nor where a body declares again a port its ANSI header or a subroutine's
declares, which completes the port instead ([S56](sema.md#decisions)). A
net written through a hierarchical name or an interface port, or given to
a task's `output` or `ref` argument, is not reported as written by a
procedure. **Revisit when** a design's mistake hides in one. **Where**
`astli-sema/src/check.rs`

### Some names used before their declaration are not reported

A name is declared from where its declaration stands ([S51](sema.md#decisions)),
but some uses are not held to it: a name used before the wildcard import
that supplies it, a function called without parentheses before its
declaration, the head of `a.b` before `a`'s, and what an ANSI port's type
names that the body declares later. They resolve as if declared first,
which finds more than a compiler would, never less. A non-ANSI port's type
is written in the body, but the port stands in the header, so the order
cannot tell the two apart. **Revisit when** real code makes one of these
mistakes. **Where** `astli-sema/src/resolve.rs`

### A pattern variable is in scope in the whole of its condition

A pattern's variables are declared in one scope around the condition
([S63](sema.md#decisions)), so a clause of a `&&&` chain before the pattern
sees them too, where the standard has each pattern's scope start at its
clause: in `n > 0 &&& v matches .n`, the first `n` finds the pattern's
rather than one declared around it. A variable a pattern inside anything but
a tagged union's member or a struct pattern binds has no type sema knows.
**Revisit when** real code names a variable before the pattern that binds
one of its name, or matches some other pattern. **Where**
`astli-sema/src/lower/body.rs`

### `unused-import` does not tell imports of one package apart

A use of a package's member keeps every import of that package in the file
quiet, though only one of them brings it into scope. Accesses do not record
which import a name resolved through. **Revisit when** a file with two
modules importing one package shows it.

### `unused-type` and `unused-subroutine` leave out what a header declares

A typedef or a function an included file declares is not reported, though
no includer uses it: a header of types or helpers is shared, and one module
not using all of it is how it is meant to be used, where reporting it once
per includer would only repeat the header's own span. A header's declaration
no includer uses at all goes unreported with them. `unused-signal`,
`unused-parameter` and `unused-genvar` do report one. **Revisit when** a
declaration used by no includer of its header is worth the repeats, once
findings are merged across the files that include one.
**Where** `astli-lint/src/rules/unused.rs`

### `shadowed-declaration` compares signals, and only above

Only a net, variable, parameter or genvar is compared: a variable named as
a typedef, a subroutine or an instance around it hides that too, and goes
unreported. A name the enclosing scope declares below the inner one is not
yet there to be hidden, so it is not reported either, though a use after the
inner scope ends means the outer one. **Revisit when** a hidden type or
subroutine, or a name declared below, turns up in code that enables the
rule. **Where** `astli-lint/src/rules/shadows.rs`

### A select is compared only where it evaluates

A write to `x[i]` by a genvar is placed per iteration in what `--top`
builds, but at a definition's defaults, where the lint reads it, its bits
are unknown, so it clashes only with a write to all of `x`, and a read of
`x[sel]` keeps `x`'s bits from being compared at all
([S31](sema.md#decisions)). A read of any part of a signal still counts as
using it for `unused-signal`. **Revisit when** the lint reads what `--top`
builds. **Where** `astli-lint/src/rules/drivers.rs`

### `check --top` builds nothing for sure below a definition two files declare

Its generate blocks are undecided and its drivers not compared
([S28](sema.md#decisions)), and so for everything below it, though every
copy may build the same. **Revisit when** a design's filelist, or a
package's manifest, says which one it keeps. **Where**
`astli-sema/src/built.rs`

### Width lints compare a statement's widths, not an expression's

`width-expand` and `width-trunc` compare an assignment's sides, a compound
one's, an initialiser and its declaration, a parameter's value and its
type, a port and its connection, an argument and its input, a `return` and
its function's type, and a comparison's operands, in a body and its
functions and tasks ([S29](sema.md#decisions)). An
operand of `a & b` narrower than the other, or an arm of `?:`, is not
reported on its own, as Verilator would; neither is an instance array's
connection, which may be split across its elements, nor a comparison inside an
instance's override or connection. **Revisit when** a design's bug hides in
one. **Where** `astli-lint/src/widths.rs`, `astli-sema/src/conversions.rs`

### A comparison or a shift is decided only where its width is plain

`shift-overflow` sizes a shift where it takes the width of what it is
given to or compared with, through arithmetic and `?:`; one in a
concatenation, an index, a condition or a call's argument is computed at a
width of its own, and is not sized. `constant-comparison` holds a constant
only against a signal, a select, a member, a concatenation, a call or a
cast, whose width bounds its value: `a + 1` may carry past its own in a
wider comparison. It compares an unsigned operand only with a literal 0,
as a parameter that is 0 at one instance's values is often the first of
a list, as a base address is; and it takes two operands for the same only
if each is one signal, or a member or a select of it by the same
constants: of literals alone by their value, and otherwise as written.
`a[m] == a[0]` in the iteration where the genvar `m` is 0 is right in
every other, as `a[N-1] == a[3]` is where `N` is 4 at another instance;
what that misses is an index written two ways that agree at every
value, as `N-1` and `N-2+1` do. **Revisit when** a design's bug hides
in one. **Where** `astli-lint/src/widths.rs`

### Some attributes are only in the tree

The HIR keeps the attributes of declarations, ports, instances, processes,
statements and design units ([S90](sema.md#decisions)). Those on a
continuous assignment, a generate construct, a `bind`, a struct's member, a
modport's entry, a bin, a port connection, an operator and a call are not
lowered, nor are those of a method defined outside its class. A name in an
attribute's value is no site, so an editor neither finds nor renames it.
**Revisit when** a reader of the HIR honours one of them. **Where**
`astli-sema/src/lower.rs` (`Lower::attributes`)

### Associative arrays and some unpacked unions have no value

An associative array has none, nor has an unpacked union with a member that is
not packed. A constant computed from one is unknown, and so is what a constant
function that declares an associative array returns ([S21](sema.md#decisions),
[S85](sema.md#decisions)); a dynamic array or a queue is known, but a
constant function does not write one of its elements, nor change a queue
held in another, and of its methods only `size()` and those that add and
remove elements run ([S89](sema.md#decisions)). **Revisit when** a
design's constant needs one.
**Where** `astli-sema/src/elab.rs`

### A constant function does not walk every `foreach`

One over an associative array is unknown, as its keys are values sema does
not hold, and so is one whose position left empty holds a dynamic array, a
queue or a string walked inside it, which has no one size
([S84](sema.md#decisions)). A `foreach` over a `[*]`, which the standard
does not allow, is not reported: its variable has no type. **Revisit when**
a design's constant needs one. **Where** `astli-sema/src/elab/call.rs`

### A select outside its range is looked for only where expressions are typed

`check` reports a constant index or slice outside an unpacked array of
constants ([S67](sema.md#decisions)), and `select-out-of-range` a constant
select outside any other vector or fixed array, in what `--top` builds;
`reversed-select` is `check`'s there for one whose ends are the other way
round. None looks in a type's dimensions, a generate condition, a constant
function's body or an instance's overrides, which the walk that types
expressions does not reach, nor into a dynamic array or a queue, whose size
a constant does not give. A range of `[-1:0]`, and an index past what an
`int` holds, are taken for a width left at a placeholder 0, as `[W-1:0]`
and `W-1` of an unsigned `W` are, and not reported as outside, though a range
written `[-1:0]` is one too. **Revisit when** a design's mistake hides in one.
**Where** `astli-lint/src/operations.rs`

### `mixed-signedness` reports a signed operand only where its sign is lost

A relation, a division and a remainder read a signed operand of an
unsigned one as a different number whenever it is negative, so each is
reported. Any other operator, or `?:`, reads it differently only in the
bits it is extended to with zeros where it would be with its sign, so it
is reported only where it is narrower than the bits kept of it: the other
operand's, or, through `+`, `-`, `*`, the bitwise operators, `<<`, `?:`
and a cast, as many as what the result is given to keeps, so `a + b` of
two bytes given to a byte passes. A signed operand that cannot be negative
is let through, but what it cannot be is guessed: a constant sema does not
evaluate, a variable a `for` header assigns, which counts up from zero in
every loop seen, a shift or a power of one that cannot be negative, a sum
or a product of ones that cannot, `int'(x)` of a narrower unsigned `x`, a
count such as `$clog2(n)` or `q.size()`. A constant mask lets through what
it clears, as in `flags & 'h80`. **Revisit when** a design's sign bug hides in one of these.
**Where** `astli-lint/src/operations.rs`

### `$sformatf("%m")` is unknown

A body is shared by the instances of its definition with the same
parameters ([S45](sema.md#decisions)), so a constant naming its instance
has no one value. `%t`, `%g` and the raw specifiers are unknown too.
**Revisit when** a design's constant needs one: `%m` in a package names the
package, which is one body. **Where** `astli-sema/src/elab/format.rs`

### A genvar has a value only in the tree

A parameter in a generate loop that reads its genvar is unknown at a
definition's defaults, outside any iteration; in the tree, each iteration
gives it one ([S23](sema.md#decisions)). **Revisit when** a reader without
a top needs it. **Where** `astli-sema/src/elab.rs`

### A nested definition sees no value of the one around it

A module or checker declared inside another is instantiated as any
definition is, its body shared by every instance with its overrides
([S22](sema.md#decisions)) and inside no other body, so a parameter it
reads from the definition around it has no value in the tree. **Revisit
when** a design's nested definition reads one: its body would be built
inside the instance of the one around it, as a generate block's is.
**Where** `astli-sema/src/elab/tree.rs`

### The tree has no `config`, nor a `defparam` or `bind` along a path it cannot follow

A `config`'s library choices, and an instance of a checker named with its
package, `p::pc`, or one a procedure holds, are in regions the HIR leaves
opaque, so the tree has none of them; one a wildcard or an explicit import
makes visible is in it. A `defparam` or a `bind` into chosen instances
reaches nothing along a path that starts up the tree, past its definition;
that passes an element of an array of instances, which shares its body with
the others; or whose index sema cannot evaluate ([S55](sema.md#decisions)).
Nor does a `defparam` of a parameter of its own body, nor a `bind` whose
name alone names both a definition and an instance, which is read as the
definition. The corpus has no `config`, and each of its paths starts at a
top or within its definition. **Revisit when** a design needs one in its
tree. **Where** `astli-sema/src/lower.rs`, `astli-sema/src/elab/tree.rs`

### Drivers through an interface are compared only in what `--top` builds

Without a top, nothing says which interface instance a port is connected to,
so a write through `bus.data` is compared with nothing
([S54](sema.md#decisions)). In what the tops build, a write is not compared
either where nothing says for sure which interface instance it reaches:
through an index sema cannot evaluate, an array of interfaces spread over an
array of instances, or an interface instance named through another,
`u_sub.bus`. **Revisit when** a design's interfaces are driven from more than
one module this way. **Where** `astli-sema/src/drivers.rs`,
`astli-ir/src/drivers.rs`

### What an instance writes through a `ref` port drives nothing

A variable connected to a `ref` port is shared with the instance, not
driven by it, so the connection is no driver. What the instance's body
writes through the port is a procedural write to the connected variable,
which would clash with an `always_comb`, an `always_ff` or an
`always_latch` writing it on the other side, but is compared with
nothing. **Revisit when** a design shares a variable through a `ref` port
with a block that must be its only writer. **Where**
`astli-sema/src/drivers.rs`, `astli-ir/src/drivers.rs`

### A non-ANSI port that is an expression leaves its body unknown

A port in a non-ANSI header that joins signals, `{a, b}`, or connects a
name to an expression, `.x(a)`, stands for no one signal of its body, and
a port in the HIR is a signal, so it is left opaque. Its definition's ports
are then unknown, and so is its body: an instance's connections to it go
unchecked, and a name its body declares nowhere is not reported.
**Revisit when** a design uses one, with a port in the HIR that stands for
an expression. **Where** `astli-sema/src/lower.rs`

### An `alias` joins no nets

Sema resolves the nets an `alias` names, and each counts as read and
driven, but it does not make them one: what drives one of them is not
compared with what drives the others, and nothing checks that they are
nets, of one type and width, or that no bit is aliased to itself. The
corpus has no `alias`. **Revisit when** a design uses one to join nets
that are driven apart. **Where** `astli-ir/src/drivers.rs`,
`astli-sema/src/check.rs`

### A typed body does not type an array's connections

An array of instances gives each element a part of what a connection
holds, so its connections stand by themselves, not given to the port's
type ([S81](sema.md#decisions)). **Revisit when** a reader of typed bodies
emits a design with an array of instances. **Where**
`astli-sema/src/typed.rs`

### No check reads what a `bind` adds

A typed body holds the instances a `bind` adds, typed as a body of their own
([S81](sema.md#decisions)), but `conversions` does not list them: a width
that a bound connection or override changes, a mixed signedness in one, or
a select out of range in what it is given, is not reported, and the
lint rules that read conversions do not see them. **Revisit when** a design
is checked that binds checkers whose connections matter to its users.
**Where** `astli-sema/src/conversions.rs`

### A bind that names an implicit net is not lowered

A name in the value of a `bind`'s connection that its target does not
declare, whether the target declares it by a use or the connection does,
`.o(link)` read by another, has no type or value, and `check` says nothing
of it, as either may be legal. The graph has the connection as opaque, so a
top marked `synthesis = true` reports it as an error. In an override and in
`.name` such a name is an `undeclared-name` unless the target declares it
implicitly. **Revisit when** a design to be lowered binds one. **Where**
`astli-sema/src/resolve.rs`, `astli-ir/src/lower.rs`

### A typed body lists no label, local constant or iterator

Every `Place` leads to a declaration the typed body of its frame lists,
but for three kinds, and for
[a file's top level](#a-files-top-level-has-no-typed-body). A reader takes
each from its symbol instead, which `Design::symbol` gives. A label's
holds the scope of its block or the HIR id of its statement, which the
typed statement keeps. A `localparam` or an enum's member that a block or a
subroutine declares is folded at each of its uses, and
`Elaboration::value` and `symbol_type` give its value and type in the
frame's body. The iterator of an array method's `with` is one element of
the array its symbol holds, whose type `symbol_type` gives
([S81](sema.md#decisions), [S88](sema.md#decisions)). **Revisit when** a
reader of typed bodies emits labels, local constants or a `with`. **Where**
`astli-sema/src/typed.rs`

### A file's top level has no typed body

A name declared at a file's top level, outside any package, stands at the
file's body in a typed body, but neither what the tops build nor
`Built::packages` has a frame for that body, so no typed body holds its
declarations ([S81](sema.md#decisions)). `check` types them all the same,
in a frame of its own; the width rules of `lint` do not. **Revisit
when** a reader of typed bodies meets a design that declares at the top
level. **Where** `astli-sema/src/built.rs`

### An unnamed generate block after a region left as written may be misnumbered

A generate construct the parser kept as written is not counted, so an
unnamed block after it is named `genblk` and too small a number
([S25](sema.md#decisions)). **Revisit when** a hierarchical name through one
needs resolving. **Where** `astli-sema/src/elab/tree.rs`

### A generate loop builds at most 65,536 blocks

Past that the loop is undecided, and a walk of the tree takes the blocks
past the 1M it enters for undecided ([S24](sema.md#decisions)), so a loop
that never ends, or loops nested deep, cost no more. `check` tells the first
block past the 1M, but `elab` and `lint` say nothing. `check` counts the
blocks of all its tops together, so a second top may be cut where it
alone would not be. In a module no top builds, checked at its defaults, a
loop and all of the module stop at 8,192, and nothing is told of those past
that. **Revisit when** a design needs more. **Where** `astli-sema/src/elab/tree.rs`,
`astli-sema/src/elab.rs`

### A `` `timescale `` reaches only the rest of its file

A file that sets no time unit takes 1ns/1ns ([S41](sema.md#decisions)),
where a compiler reading a filelist takes the last `` `timescale `` of a
file before it, so a testbench relying on another file's `1ns/1ps` gets
`1.5ns` rounded to 2. `--single-unit` reads a filelist as such a compiler
does. **Revisit when** a package's values depend on a `` `timescale ``
another file sets: a build's order would decide it.
**Where** `astli-sema/src/lower.rs`

### A tolerance range is not evaluated

`x inside {[a +/- d]}` and `[a +%- d]`, the ranges SystemVerilog 2023 added,
are unknown, and so is a `case … inside` that reaches one; neither the
corpus nor sv-tests writes one. **Revisit when** a constant needs it.
**Where** `astli-sema/src/elab/expr.rs`

### Part of a stream, and what one unpacks into, is unknown

A stream's operand `a with [i +: n]` is left opaque, so the stream has no
type even where the range is constant, and a stream given to an unpacked
array, a struct or a string has no value ([S49](sema.md#decisions)); nor
has a `matches` clause, which compares a value with a pattern. One that
streams a queue, a dynamic array, a string or a handle has no type, as its
size is known only once the design runs. **Revisit when** a constant or a
width rule needs one. **Where** `astli-sema/src/elab/expr.rs`, and
`with_call` in `astli-sema/src/lower/body.rs`

### A constant function runs at most a million statements

Past that, or 64 calls deep, its value is unknown
([S17](sema.md#decisions)). A queue filled one element at a time meets it
after some 5,000, as changing a long one counts for more
([S89](sema.md#decisions)). **Revisit when** a design needs more.
**Where** `astli-sema/src/elab/call.rs`

### Some hidden names lead to no region

A name or `pkg::name` whose resolution is unknown leads to the region left
opaque or the package two files declare that hides it, the first its
lookup meets. Two causes lead nowhere closer than `Unresolved`: a class
whose base sema cannot see, and a scope made opaque only by a statement of
its own, which is no member to point at. Nor does a member `a.b` of an
instance or a block whose scope holds a region. **Revisit when** a report
at a root ([D24](plan.md#4-decisions)) meets one of them. **Where**
`Design::lookup_at` in `astli-sema/src/design.rs`

### Some unknowns are `Invalid` for want of a closer reason

A value or type unknown where no operand is gives `Invalid`, what the
standard makes an error. A few of those are rather a shape sema has no
case for: an expression kind evaluation does not reach, a pattern for a
type with no slots, a conversion between two types it does not relate.
**Revisit when** a report at a root names one wrongly. **Where**
`Elaboration::unevaluated` in `astli-sema/src/elab.rs`, and the
`value::derived` and `types::derived` fallbacks

### Some roots of an unknown `check` does not report

`check` reports what it does not read at the root ([S83](sema.md#decisions)),
but not every root: a root inside a constant function's body is told at the
call only where the function runs a statement sema does not, and not
otherwise; a type a typedef in another scope leaves unknown is not followed
to the typedef; a parameter defined through itself (`Cycle`) is not told;
and a limit is told only where the tops build it, as a definition's defaults
may run a loop no instance runs. Each leaves the check it would have fed
undone, as before, but silent. **Revisit when** a design passes `check --top` with one
of them hiding an error. **Where** `Roots` in `astli-sema/src/unread.rs`

### Some of what is read through an interface is not checked

An interface has a type ([S87](sema.md#decisions)), but a method called
through one has only its result's: the arguments of `bus.send(x)` are not
held to the formals of `send`. An interface's own interface port,
`v.bus.data` where `v` is a virtual `pair_if (bus_if bus)`, is connected by
the instance `v` refers to, which only running decides, so it is untyped,
and told. A port that selects another modport than its instance's
connection is told only where both write one, and two virtual interfaces
compared with `==` are not held to one type. **Revisit when** a design
hides an error behind one of them. **Where**
`astli-sema/src/elab/interface.rs`, `astli-sema/src/typing.rs`

### `$unit` is the file's own

Each file is its own compilation unit ([D17](plan.md#4-decisions)), so a
name declared at the top of one file is not seen from another, nor what an
`import` there makes visible. OpenTitan's fault-injection interfaces name
UVM's `UVM_MEDIUM` without importing `uvm_pkg`, found in its flow through
an earlier file's import, 18 names the corpus gate counts undeclared.
A filelist read with `--single-unit` has one `$unit`; a package has no
order to read one in. **Revisit when** a package cannot `import` or
`` `include `` what it needs instead.

### A method defined in another file than its class is not read

`function int C::f();` is lowered into the class `C` its own file declares.
With `--single-unit` the class may be in a file before it, and the method is
then left opaque and told as unsupported, and what no file declares is
unknown in the files after it rather than an error. **Revisit when** a
testbench read so splits a class. **Where** `member_of_class` in
`astli-sema/src/lower.rs`

## Index

### A body taking its ports from an `extern` has unknown ports

A body written `module m (.*);` takes its ports and parameters from the
`extern` declaration of `m`, which may be in another file. Its own ports
are left unknown instead, so its instances are checked leniently and what
it names is not reported. **Revisit when** a design writes one. **Where**
`astli-sema/src/lower.rs`

### An `extern` declaration is not held to its body

Where a file declares a definition's body as well as an `extern` of it,
the body is the definition, and the two are not compared, though the
standard has their ports and parameters match. **Revisit when** a design's
macro model drifts from its extern. **Where** `astli-sema/src/design.rs`

### A reference is a name in a place, not a resolved name

The head of a type and the name left of `::` count as references even where
they name a local typedef or class, so a file declaring a module of the same
name is kept without need. The error only ever keeps a file, but `pickle`
renames such a local name along with the declaration it shares a name with.
**Revisit when** name resolution exists. **Where** `astli-index/src/names.rs`

### A file that declares nothing is never needed

`--top` drops a file of `` `define ``s alone. Each file is its own unit
([D17](plan.md#4-decisions)), so its definitions reached no other file
anyway. Under `--single-unit` they do, and it is kept, but a file that
declares a module besides its macros is still dropped where no top builds
the module, and what is wrong in it then not told. `files`, whose list would
lack those macros, does not take the flag. **Revisit when** `files` is to
prune a filelist read as one unit.
**Where** `astli-index/src/index.rs`

## The word IR

### The list of assertions is of concurrent assertions and reads no default clocking

An immediate assertion is not listed, but a concurrent one in its `else`
or `pass` statement is, as `Unsupported`. An assertion of a `program` is
listed. A label of an assertion in a named block of a procedure is not
told: the assertion is listed without it.

A concurrent assertion in a procedure is queued where the procedure
reaches it (16.14.6). It is read only where that is the same as a static
assertion: in an `always` that holds nothing but assertions, or in an
`always` or `always_ff` with one event control and no other timing
control, whose event is one `posedge` or `negedge` with no `iff`, for an
assertion that is written with that clock or with none. A clock is
inferred from the event only if the procedure uses none of its terms
besides the event and its assertions; if it does, the assertion has no
clock. `posedge clk or negedge rst_n` and `iff` are refused, though the
standard infers a clock from them. `initial`, `final`, `always_comb`,
`expect`, another written clock, a condition or a loop before the
assertion, and the `else` of an immediate assertion: each is `Unsupported`
with its reason.

A `default clocking` is not applied: an assertion that relies on one says
`no clock, a default clocking`, as the event of a clocking block is not
typed. A `default disable iff` is applied in the module that declares it
and its generate blocks; one of a module that declares the module of the
assertion is not, and the disable condition says so. The `disable iff`
condition is not sampled, where the values of the property are
(16.12), so a sampled value function in it is not read: it says it has no
clock. A `$isunknown` inside an assertion, or a `===` or `!==` with an `x`
or a `z`, is not folded: the graph holds no `x`, and a consumer must see
that the test stood there, so the property is `Unsupported`. An operand
after one with another clock, as `c` in `a ##1 @(posedge clk2) b |-> c`, is
`Unsupported` unless it writes its own, since the typed body does not tell
which of the two clocks it. The declared value of a variable is marked
unread where it is an array, a structure or reads another variable. A
sampled value function with a clocking event, or a number of cycles that is
no constant of at least 1, is `Unsupported` too. **Revisit when** a tool
needs one of them. **Where** `astli-ir/src/assertions.rs`

### Some processes are opaque

One that

- has a loop only a value ends, `i <= height`, though the value's range
  bounds it,
- calls a function that calls itself, that a class declares, or that writes
  an argument from within an expression,
- writes one bit or word of many, by a computed index, and waits for no edge
  without having written them all, or shares them with another process, unless
  each is an `always` that writes a memory by nonblocking assignments at the
  same edge: a memory whose two ports have clocks of their own is opaque,
- resets a register asynchronously on some paths only,
- waits for more than two edges, for an `edge` or with an `iff`, or for an
  edge within its body,
- reads a variable of a block before writing it, or gives one its initial
  value, unless it is written `automatic`: a module that is `automatic` as a
  whole is not told from any other,
- calls a system task that this crate does not know to be ignored, as
  `$timeformat`.

A gate is opaque too, and so is the table of a primitive a design declares.
Below a synthesized top `check` reports each as `unsupported-construct`, and so
it does the next section's, and a register that resets asynchronously to what
is no constant, or to an input that two instances give different ones. Such a
node says which bits it reads and writes, not what it computes
([`ir.md`](ir.md)), and errs towards too much: a write in a branch whose
condition is a constant 0 counts, and so do all the reads and writes of a
function, whatever it is called with. **Revisit when** a design to be lowered
has one of them. The benchmarks have three such loops and two such memories,
and what else is opaque in them writes a `z` or is for simulation.
**Where** `astli-ir/src/process.rs`, `astli-ir/src/uses.rs`

### Some assignments and connections are opaque

Those that write a `z`, to an index that is computed, or to a `<<` stream;
that call a function whose call in a process would be opaque; and an `alias`.
So is a connection to a module no file declares. A
drive strength and a delay are ignored, as synthesis ignores them. **Revisit
when** a design to be lowered has one of them.
**Where** `astli-ir/src/expr.rs`

### An array of interfaces of more than one dimension has no signals

What a module reads and writes through one is `beyond` the module.
**Revisit when** a design to be lowered has one. **Where**
`astli-ir/src/scopes.rs`

### `initial-value-only` misses a variable of a block

A static variable declared in a process with a constant, `int k = 4;`, that
nothing writes holds only its initial value too, but lowering folds it into
what reads it, and the graph keeps no trace. Nor is an open `input var` port,
or a two-state variable that nothing drives, reported: what they hold is
their type's 0, not a value the design declares, and the lint rules
`unconnected-input` and `undriven-signal` have them. **Revisit when** a
design relies on one; no benchmark has any. **Where**
`astli-ir/src/check.rs`, `astli-ir/src/held.rs`

### A memory is printed as one register

The graph writes and reads an array by row, but `elab --verilog` prints it as
one register as wide as all its words. A tool that reads the Verilog finds no
memory in it: a RAM becomes flip-flops, and Yosys runs out of time or memory
on one of 32,768 bits, as Vortex and BlackParrot have. **Revisit when** a
design with such a memory is to be synthesized from the Verilog. **Where**
`astli-ir/src/verilog.rs`

### `diff` proves little

Two values that are written differently are compared with at most 500 random
inputs, and with all only where they have 12 bits, so a difference that few
inputs show is told as `?`, as one that is none is. What is opaque is compared
by its text, where a parameter may have another value than before. **Revisit
when** `?` is common in the changes of a real project: a SAT solver could decide
most of them. **Where** `astli-ir/src/diff/joint.rs`

### `diff` reads a revision from its repository alone

A revision is checked out into a temporary directory, where a dependency whose
`path` leaves the repository, or a file that git doesn't track, is not found.
Two directories compare such versions. **Revisit when** a project needs it for
a revision. **Where** `astli-cli/src/cmd/diff.rs` (`Checkout`)

### A name into another module is not followed

`u_core.state_q`, read or written from the module holding `u_core`, makes the
node `beyond` its module, and nothing in `u_core` says so. A method called
through an interface port does too. So `multiple-drivers` compares what is
written this way with nothing. **Revisit when** a design meant for synthesis
has one. **Where** `astli-ir/src/uses.rs`

### Some drivers of a `uwire` are not counted

A `uwire` may have one driver, and `multiple-drivers` compares those written
in its module and the outputs connected to it. It does not count what an
`inout` port joins to it, or what is connected to an input port that the
module assigns as well. A net declared by its use alone, or a port without a
net type, under `` `default_nettype uwire `` is taken for a `wire`. **Revisit
when** a design has one. **Where** `astli-ir/src/drivers.rs`

### What only may drive a signal counts only where nothing else drives it

The ports of an instance of an unknown module have no direction, so each
signal connected to it may be driven by it. So may one named in an undecided
generate block, or in a region sema did not read, as a call of an undefined
macro. Where something else drives the signal, clocks and resets are followed
to that alone; otherwise one missing definition would make the clock it is
given a clock of its own everywhere. **Revisit when** a clock is found with
a second driver that only may be one. An `extern` declaration says the
directions of a module's ports. **Where** `astli-ir/src/clocks.rs`
(`Walk::step`)

## The simulator

It is a preview ([`sim.md`](sim.md)), so these are where it stands rather
than where it stays. What is not there is refused before a run starts, at its
place in the source.

### A testbench has no clocking blocks, `force` or calls into a module

Nor has it a `let`, a covergroup, an `event` that is assigned, or a `program`.
A task of another module, or of an interface through a `virtual` one, can't be
called. **Revisit when** a testbench needs one: in `common_cells` one has a
clocking block and one a `let`. **Where** `astli-sim/src/bench/translate.rs`

### A class can't pass arguments to the one it extends by `extends`

`extends base(3)` is refused, and `super.new(3)` does the same. So is a shallow
copy, `new h`, and `process`. **Revisit when** a testbench has one. **Where**
`astli-sim/src/bench/translate/classes.rs`

### Objects that refer to each other are never freed

A handle counts for the object it refers to, so a ring of them outlives its last
use. **Revisit when** a run's memory grows for it. **Where**
`astli-sim/src/bench/objects.rs`

### A testbench reads memory images and plusargs, and no other file

`$readmemh`, `$readmemb` and `$value$plusargs` work, `$fopen` and what takes
its descriptor, `$sscanf` and `$writememh` do not. An image goes to an array of
one dimension. **Revisit when** a testbench reads one. **Where**
`astli-sim/src/bench/input.rs`

### `--release` simulates as `dev` does

Its build through C, which pays off after some million cycles, takes no
testbench. **Revisit when** a run through `astli run` takes minutes.
**Where** `astli-sim/src/bench/mod.rs`

### A name reaches down from a module, not up or to what is no signal

`i_dut.state_q` is found, as is `gen_lane[1].i_lane.count`. A name that begins
above its module, and a variable that a task or a block of another module
declares, are not. **Revisit when** a testbench reads one.
**Where** `astli-sim/src/bench/translate.rs`

### `randomize` gives up on constraints that draws rarely meet

It knows the range or the choices that a comparison, an `inside` or a `dist`
gives a variable, and tries 10,000 draws for the rest. Then the run ends and
says so. A `solve … before` changes nothing. `soft`, `unique` and `foreach` in
a constraint, `randc`, a `rand` handle or dynamic array, `rand_mode`,
`constraint_mode` and `randomize(x)` of an object are refused. **Revisit when**
a testbench needs them: a solver is a large dependency. **Where**
`astli-sim/src/bench/randomize.rs`, `astli-sim/src/bench/translate/randomize.rs`

### Clocked assertions and bound checkers are left out

A run says how many. A bound instance is taken for a checker if it has only
inputs. Most hold clocked assertions, or are written for a formal tool and use
what a simulator can't run. **Revisit when** the simulator reads the list of
assertions that `Modules::assertions` gives. **Where** `astli-sim/src/bench/translate.rs`,
`astli-sim/src/flat.rs`

### The hardware gets a 0 for each `x` and `z`

Nor does it give one back: a register is 0 until its reset, or random if a seed
is asked for. A testbench that checks that an output is `x` fails.
**Revisit when** the simulator has four states (V2 in `sim.md`).
**Where** `astli-sim/src/bench/run.rs`

### An initial value written with an `x` in hardware is not kept

`logic [3:0] q = 4'bxx01` that no process writes reads as a constant whose `x`
bits are 0, also in a testbench's own module. **Revisit** with four states.
**Where** `astli-sim/src/flat.rs`

## Packages

### HTTPS needs a CPU from about 2013, unless built with `aws-lc-rs`

The released binaries fetch over HTTPS with graviola, which needs adx, aes,
avx, avx2, bmi1 and pclmulqdq on x86_64, and aes, neon, pmull and sha2 on
aarch64, and builds on those two architectures alone. A CPU without them
fetches over SSH and from a path still, and refuses an HTTPS URL, naming
what it lacks; a Raspberry Pi 4 is one. Building `astli-cli` with
`--features aws-lc-rs` runs anywhere, at the cost of a C library that takes
half of a clean build. **Revisit when** someone needs the released binary
on such a machine: both providers could be built in and chosen at runtime.
**Where** `astli-resolve/src/tls.rs`

### Only what the last lock names is fetched in parallel

Before resolution, the roots' own repositories and every repository the
last lock still reaches are fetched, eight at a time: cheshire's 26 take 12
seconds from a cold cache rather than 29, whatever the number of cores,
since a fetch mostly waits on the network. The last lock counts even where
`astli update` sets it aside, since an update mostly reads again what the
last resolution read. A repository it does not name is fetched when
resolution first needs it, in turn, so a first run without a lock, or one
that resolves past it to new packages, waits on each beyond the roots'.
**Revisit when** such runs matter: fetching a package's dependencies in
parallel as soon as its manifest names them overlaps those waits too.
**Where** `astli-resolve/src/resolve.rs`

### A mirror `gix` opens reads the repository variables `git` sets

`git` sets `GIT_DIR` for a hook or a `rebase --exec` it runs, and a user may
set `GIT_WORK_TREE` or `GIT_INDEX_FILE`. They name the repository astli was
started in, never a mirror, so each `git` and `git-lfs` astli starts runs
without them. `gix` still applies `GIT_WORK_TREE`, `GIT_INDEX_FILE` and
`GIT_SHALLOW_FILE` to a mirror it opens, and allows them only together with
every other `GIT_*` variable it reads, `GIT_SSL_NO_VERIFY` and
`GIT_ALLOW_PROTOCOL` among them. With `GIT_WORK_TREE` set, a mirror takes
that directory as its work tree and a branch can resolve to the wrong
commit; nothing is written to that repository. The `git-lfs filter-process`
`gix` starts for a checkout gets the mirror's `GIT_DIR` from `gix`, but
inherits the rest, `GIT_COMMON_DIR` among them. **Revisit when** `gix` can
open a repository without the variables that name one, as it does for a
submodule, or when astli can clear them in its own process without
`unsafe`. **Where** `astli-resolve/src/mirror.rs` (`Mirror::open`,
`Mirror::write_tree`)

### A load that cannot read one dependency reads the package without any

A run that loads what it can, as a language server's does, keeps why the
dependencies could not be settled or read as a problem, and reads the
package as if it required nothing. A resolution either holds every
package or fails, so one dependency the cache lacks costs the design all
the others, `path` ones and a workspace's siblings among them. A fetch,
the server's or `astli fetch`, puts back every one at once. **Revisit when** a design with one
dependency missing is read in an editor often enough to matter: the
resolver would have to resolve around a package it cannot read, dropping
what requires it alone. **Where** `astli-cli/src/settle.rs` (`loaded`)

### `upstream_name` in a `Bender.yml` is ignored

A bare version's URL is its remote's with the dependency's own name, even
where bender would put `upstream_name` there instead. No corpus manifest
needs it: the one that writes it gives a `git` URL anyway. **Revisit when**
one does. **Where** `astli-package/src/requirement.rs`

### A header a macro names is not seen by discovery

Discovery reads each `` `include `` as written, in every branch, so it cannot
know what `` `include `HEADER `` names. A `.sv` file included only that way
is taken for a unit. The corpus has one such include. **Revisit when** a
package has a unit that fails alone for this reason. **Where**
`astli-package/src/files.rs`

### Only walked files are found by path suffix

The suffix index holds the files the walk yields, which are `.sv`, `.svh`,
`.v` and `.vh`. A header of another extension, such as `.inc`, resolves only
beside its includer or through `include-dirs`. **Revisit when** a package
relies on one by suffix; walking every file a package holds would close it.
**Where** `astli-package/src/walk.rs`

### A filelist carries four things

Sources, `+incdir+`, `+define+` and nested `-f`/`-F`. `-y`, `-v` and
`+libext+` are rejected by name rather than skipped.
Library lookup is elaboration's job. **Revisit when** something can resolve a
module name to a file. **Where** `astli-cli/src/filelist.rs`

### A `[top.NAME]` table sets a parameter to an integer or a string

A TOML integer is at most 64 bits and two-state, so a wider or four-state
value, or a real, is set with `-G` alone. **Revisit when** a top needs one
in its table. **Where** `astli-package/src/tops.rs`

### `files --top` takes a point without reading its values

`files` elaborates nothing, so `--top 'tb_fifo[Depth=16]'` writes the list of
`tb_fifo` without asking whether its sweeps give that point; no parameter
changes which files a top reaches, so the list is right for any point that
exists. **Revisit when** `files` elaborates. **Where**
`astli-cli/src/cmd/files.rs`

### A finding a point meets names its module, not the point

What only one point of a test elaborates is told once, at its file, with the
hierarchy from the test's module, `tb_fifo.g_deep`, so which point met it is
left to the reader, or to a check of that point alone. **Revisit when**
diagnostics carry the top they were met under. **Where**
`astli-cli/src/cmd/check.rs`

### `astli_sweep` is read on a body's own parameters only

A sweep on a parameter in a generate block, or on anything but a parameter,
is not read and says nothing, nor does `test --list`, which runs no check,
report the parser's error for one in a `#( ... )` list: the test is listed
without it. **Revisit when** a bench is found sweeping one of those.
**Where** `astli-cli/src/marks.rs`

### `-D` and `+define+` on one command line ignore their relative order

The argument parser does not report argv positions, so the dash form always
wins. It only matters when one command line defines the same name both ways.
`-I` and `+incdir+` are alike: every `+incdir+` is searched first, which
matters only when two of the directories hold a header of the same name.
Every command that takes the flags merges them in the one place. **Revisit
when** the parser reports positions. **Where** `BuildArgs` in
`astli-cli/src/cli.rs`

### A raw pickle's `` `undefineall `` may clear a compiler's own definitions

Each file ends with it, so that the next starts from the `+define+`s alone,
as its own unit would. The standard clears what `` `define `` defined, and a
compiler may count its command line's `+define+`s among them. **Revisit
when** a design pickled raw needs a definition given where it is compiled.
**Where** `astli-cli/src/cmd/pickle.rs`

### `pickle` holds every file's tree until it writes

With `--expand`, which names to rename is known only once every file is
summarized, so each tree is kept, as a green node that can cross threads,
rather than expanded twice. `cheshire` writes 430 of its 578 files, 9 MB.
**Revisit when** a design is too large for that. **Where**
`astli-cli/src/cmd/pickle.rs`

### A parallel run holds the output of files waiting to be written

Output is ordered, so each file's output waits for the ones named before it.
Threads stop taking files once the output waiting passes 64 MB, a budget
picked rather than measured, and the file they all wait for may hold any
amount. **Revisit when** a run holds more than printed output, as the
formatter's rewritten buffers will. **Where** `astli-cli/src/cmd/each.rs`

### A file named inside a profile's arg is not fingerprinted

A whole arg that names a file relative to the manifest is part of the
fingerprint, but a path inside one, such as `-CFLAGS -Isrc` or
`-LDFLAGS lib/libm.a`, is not found, since the flags are Verilator's and
what each takes changes with its versions; a header or library it names
changing leaves the build fresh. Such a path is also relative to the build
directory, where the C++ compiler and linker run. **Revisit when** the
manifest names C and C++ sources, include directories and libraries of its
own (#313). **Where** `astli-cli/src/cmd/build.rs` (`named`)

### A listed member holding a `.git` finds no workspace from inside

`[workspace] members` may name a directory holding a `.git`, a submodule
say, and a run elsewhere in the workspace counts it a member; but a run
inside it looks for a workspace only as far as its own repository's root,
so it is a package of its own there, with a lock of its own. Looking past a
`.git` file would find, from a git worktree checked out inside another
checkout, a workspace the worktree is no part of. **Revisit when** a
listed submodule is worked on in place often enough to matter: a `.git`
file whose `gitdir` is under the enclosing repository's `.git/modules`
marks a submodule apart from a worktree. **Where**
`astli-package/src/workspace.rs` (`workspaces_above`)

### A run in a member reads every member, though it needs only the root

A `Workspace` holds its members read, so a run in a member that reads only
the workspace root's tables, `fmt` and `lint` for its `[fmt]` and `[lint]`,
expands `[workspace] members` and reads each member's manifest all the same,
or without the list walks the repository. Whether the package is a member is
told from its path alone (P35); only what comes after costs the rest. With
the list that is a few directories and a manifest per member, tens of
milliseconds on hundreds of members. **Revisit when** that shows in a
profile: the members would be read on first use, as `Target` reads the
workspace. **Where** `astli-package/src/workspace.rs` (`Workspace::find`),
`astli-cli/src/config.rs` (`read`)

## Language server

### A buffer is found by its path as spelled, not by the file

An open buffer is held under its path made absolute and cleaned of `.` and
`..`, and a read prefers it only under that spelling. A file reached through
a symbolic link, or by a path that differs only in case on a filesystem that
ignores case, reads from the disk while the client edits it. **Revisit when**
a design reads one file through two such paths. **Where**
`astli-lsp/src/buffers.rs` (`key`)

### A file a buffer starts to include stays a unit until discovery runs again

Which files are units and which are headers is decided by discovery, and a
root's plan is kept across edits ([L20](lsp.md#decisions)). A buffer that
adds an `` `include `` of a file the plan compiles on its own leaves it a
unit, so its declarations are in the design twice, until a watched file
changes or the design is made again. A buffer that drops the last include of
a header does not make it a unit either. **Revisit when** a design is edited
that way often enough to matter: discovering again when an edit adds or
drops an `` `include `` would cost a walk of the package for that edit
alone. **Where** `astli-cli/src/host.rs` (`plan`)

### A client that cannot register watched files tells the server nothing of the disk

The server learns that a manifest, the lock or a source file on disk changed
only from `workspace/didChangeWatchedFiles`, which it registers for where
the client allows dynamic registration. Elsewhere a design is discovered
again only once all its files are closed and one is reopened, and a source
changed on disk and not open is read again only when an edit to another file
makes its design due. **Revisit when** a client in use cannot register: the
server could watch the files itself, at the cost of a watcher per platform.
**Where** `astli-lsp/src/server.rs` (`watches`)

### A header the watch does not name changes on disk unseen

The server registers watchers for the manifests, the lock and the source
extensions the package walk takes, under the client's workspace folders. A
header with another extension, such as `.inc`, or one outside every
workspace folder, a dependency's in the store among them, can change on
disk while no buffer holds it, and the designs that read it keep the old
text until an edit to another file makes them due. A buffer of it is seen
at once. **Revisit when** a design includes such a header and it changes
under a running server: the server could register a watcher for each file
its loads read outside the globs. **Where** `astli-lsp/src/server.rs`
(`watch`)

### A file only a feature compiles is not linted in an editor

The server loads a package with its default features, as `check` with no
arguments does, and hands each file of that design the levels `lint` reads
it at. `lint` reads every feature's files as written, so a file only
another feature compiles has no levels in the server: neither the tree
rules nor the design's run over it, though `astli lint` lints it.
**Revisit when** such a file is edited often enough to matter: the levels
could be read over every feature's files, as `lint` reads them, while the
design stays the default one. **Where** `astli-cli/src/host.rs` (`leveled`)

### A waiver that waives nothing is not reported in an editor

`astli lint` reports a name in an `astli_allow` under which no finding of a
rule that ran was waived, as `unused-waiver`, once both passes have run over
the file. The server lints a buffer's tree and its design's snapshot at
different times and over different text ([L22](lsp.md#decisions)), so no
moment holds both passes over one text; and it lints only the units that
hold an open file ([L21](lsp.md#decisions)), so a waiver in a header that
only a unit not open uses would look stale. **Revisit when** a snapshot
carries what the design rules made of each file's waivers along with the
text it read, so that the buffer's pass can join it while the text is
unchanged, and a header is judged by every unit that includes it.
**Where** `astli-lsp/src/diagnostics.rs`

### Each load makes its design's linter, and what its tops build, again

Only the units that hold an open file are checked and linted, but the
linter resolves every file of the design to know what each reads and
writes, and where the manifest names tops, what they build and what only
it gets wrong are found over the whole design. Each is made again on every
load, which comes after every edit. On OpenTitan, release, ten cores
(`scripts/lsp-rebuild.py`), this step takes about 60 ms after a load with
one unit open, as long as the load itself after an edit to that unit; with
`prim_assert.sv` open, which 595 units include, every one of them is
checked and linted, and it takes about 330 ms. **Revisit when** an editor
feels it: what the linter gathers of a unit could be kept with the unit,
what is built kept while no unit changes, and a header read through a few
of the units that include it rather than all. **Where**
`astli-lsp/src/diagnostics.rs` (`of_design`)

### A dependency the store lacks is told at the manifest's dependencies

A resolution that fails says what it lacks in its message, not where the
manifest requires it, so the server places why the package is read
without its dependencies at the line their table starts on, or the first
line of the manifest. **Revisit when** a resolution's errors name the
requirement they are about. **Where** `astli-cli/src/settle.rs`
(`dependencies_line`)

### What `check` says of the list it would write is not published

Besides its findings, `check` tells two things of the filelist `files`
would write for the design: a file of a dependency with no manifest of its
own that binds into what the tops build, a note, and a header a tool given
the list would find in another include directory than astli did, or in
none, a warning. The server publishes neither. Each is about the list, not
the file being edited, and has no place in it: the first names a
dependency, the second a header's path. **Revisit when** an editor user
asks why `check` warns of what the editor does not show: each could be a
problem at the file it names, as a name declared twice is. **Where**
`astli-cli/src/host.rs` (`analysed`), beside `listing::foreign_binds` and
`Listing::misfound`

### A macro call in another call's argument is not found from a cursor

A unit's expansion lists the calls its files write outside any other call,
and the lookup finds the call under the cursor among them. A call written
in another call's argument, as the inner one of `` `MIN(`MIN(a, b), c) ``,
is placed by the call around it, so its name leads nowhere: definition does
not reach its `` `define ``, nor references its calls, and it is no `macro`
token. The names its arguments give are found where they are spelled, as
any other, and references from the `` `define `` find the call, as they
read every expansion. **Revisit when** a reader asks for one: the origins
list every expansion (`Origins::expansions`), and the one whose call is
spelled at the
cursor could be found among them. **Where** `astli-lsp/src/cursor.rs`
(`Cursor::here`)

### An expansion nothing lays out loses its first line's indentation

Hover lays out what a call expands to by parsing it in a wrapper for each
thing a macro commonly stands for ([hover](lsp.md#hover)). A fragment that
parses as none of them, such as a body that opens a `begin` its caller
closes, is shown as written, its lines after the first without the
indentation they share. The expansion starts at the body's first token, so
how far its first line was indented is not in it, and a block opened there
shows its lines level with its opener. **Revisit when** a reader asks for
it: the `` `define `` as written holds that indentation. **Where**
`astli-lsp/src/hover/expansion.rs` (`tidied`)

### A place in another file edited since the load is placed in the text the load read

Definition and references answer only where the text their snapshot read
of the cursor's file is the buffer's ([L26](lsp.md#decisions)), but a
place they find in another open file is counted in the text the snapshot
read of that file, which an edit since may have moved. That edit has made
the design due, so the answer is right again once it loads. **Revisit
when** it misleads: the places in an open file whose text differs could be
left out, or mapped through the edits since. **Where**
`astli-lsp/src/cursor.rs` (`Cursor::location`)

### A name in an opaque region is no reference

A region the parser kept as written is looked into for the names it
spells, each a loose name that sema looks up in the scopes around it
(`Names::loose`), but what the text is, and so what the name is, is not
known: `sig` in it may be a signal of that name, a port of an instance, or
no name at all. References answer a flat list of places, with no way to
say one is less certain than the rest, so a loose name is left out, as
definition leaves it. OpenTitan spells 23,218 of them, of 776,210 names
used. **Revisit when** a reader misses one: those that resolve to the
declaration asked about could be listed, if a client comes to tell an
uncertain place apart, or once the parser reads the regions they are in.
**Where** `astli-lsp/src/references.rs` (`symbol`)

### What `.*` connects and a pattern's key are no references

`.*` connects each port it is left to with the name of it where the
instance stands, and `'{low: 1}` names a member of a struct, but neither
is a site: what `.*` connects is kept beside the sites
(`Names::wildcard`), and a pattern's key is looked up as a name, which a
member is not. References to a port, to a signal `.*` connects, or to a
member leave them out. **Revisit when** a design that connects by `.*`
asks where a signal is read: each `.*` of a unit could be a reference to
each port and each name it connects, and a key one to the member of the
pattern's type. **Where** `astli-sema/src/sites.rs` (`sites`)

### Hover writes a union's value as its bits

A struct's value is written by member, but a union's, packed or not, is
written as a vector of its bits, or the literal `elab` prints: which
member a reader means is nothing the value keeps, and writing each would
say one value several times. **Revisit when** a design's unions are read
in a hover: the member a tag beside it names, or the first, could be
shown. **Where** `astli-lsp/src/hover/value.rs` (`Said::packed`,
`Said::value`)

### A header several units include is coloured as the first reads it

Semantic tokens read a file through the first unit that holds it. A name a
header uses means what each unit that includes it declares, and where two
disagree, a parameter in one and a net in the other, the header is
coloured as the first has it, with no sign that another reads it
otherwise. Asking each unit would make each one's sites on every edit, and
the kinds almost always agree. **Revisit when** a design's headers are
seen coloured wrongly: the units could be asked in turn, and a name they
disagree on left without a token. **Where** `astli-lsp/src/tokens.rs`
(`first`)

### A non-ANSI port's declaration in the body has no token

In `module m (x); input x; …`, the port is declared at its name in the
port list, and the body's `input x` declares no symbol of its own, so the
name there is no site and gets no semantic token; every use of `x` gets
one. **Revisit when** lowering keeps the body's declaration as a site of
the port. **Where** `astli-sema/src/sites.rs` (`sites`)

### A code action is answered as a literal, whatever the client takes

`textDocument/codeAction` answers code actions that carry their edits, and
does not read whether the client said it takes them
(`codeActionLiteralSupport`): one that takes only commands is answered
what it cannot apply. A command would need the server to apply the edit
itself, on `workspace/executeCommand`, for clients that predate a part of
the protocol every current editor has. **Revisit when** a client without
it is used with the server. **Where** `astli-lsp/src/actions.rs`
(`Fixable::actions`)

### An instance a macro call writes has no inlay hints

Inlay hints are placed only at text the file writes and uses where it is
written ([inlay hints](lsp.md#inlay-hints)). An instance a macro's body
writes, one written in a call's argument, and an actual that is a macro
call, are placed through the call: the text is spelled in the
`` `define `` or the argument, where one place may stand for each of
several expansions, each a different instance. So none of them is hinted,
though an argument used once could be. **Revisit when** a design that
wraps its instances in macros is read in an editor: a hint at an
argument's text could be placed there where every expansion of the call
gives it alike, as the units of a header are agreed. **Where**
`astli-lsp/src/inlay.rs` (`File::written`)

### A lone `\r` does not end a line

The protocol ends a line at `\n`, `\r\n` or `\r`; astli's line table, and so
every position the server reads or writes, ends one at `\n` alone, as a
diagnostic's line does. A file whose lines end in `\r` alone is one line to
the server, and its positions disagree with the client's. **Revisit when** a
real design ends its lines so. **Where** `astli-text/src/lines.rs`

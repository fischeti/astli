# Preprocessing

A compiler sees preprocessed text. A formatter never does: it has to lay out
source that may not be valid under any single set of definitions, and leave
its preprocessed meaning unchanged under *every* set at once.

## Two output modes

`astli-preproc` produces two token streams from the same machinery.

| | **Raw** | **Expanded** |
| --- | --- | --- |
| Consumer | formatter, in-buffer LSP requests | compiler, semantic LSP requests |
| Macros | `MACRO_CALL` atoms | expanded |
| `` `include `` | not followed | followed |
| Conditionals | every branch, as regions | evaluated |
| Origin map | not needed | per token ([D9](plan.md#4-decisions)) |

An LSP needs both. Folding, semantic tokens, document symbols and formatting
cannot come from the expanded stream: it has dropped branches and inlined
other files. The raw tree is the spine, joined to analysis through the origin
map.

## Raw mode: three levels

**A — directives are structure, not trivia.** A directive owns its line, with
`\` continuations folded in. A `` `define ``'s formals may run over several
lines without them (22.5.1): the newline ending it is the macro text's, which
starts after the `)`. Preprocessing depends only on the token sequence
and line ownership, so whitespace changes that keep both are invisible to it.

**B — macro references are grammar atoms.** UVM code puts calls in item,
member, statement, expression, port and type position, so a `MACRO_CALL`
(`TICK_IDENT` plus an optional `MACRO_ARG_LIST`) is admissible in all of them,
including inside a `VERBATIM` run. Arguments are balanced token soup, never
parsed as expressions. Four in five `` ` `` tokens in the corpus are macro
references.

A call's shape depends on arity: `` `FOO (a + b) `` is a call if `FOO` has
formals and a nullary reference plus an expression if not. So raw mode tracks
`` `define `` and `` `undef `` without expanding anything. Arity is unknown for
95% of references, since their definitions are in headers D6 never follows. The
rule for those: **a `(` anywhere on the same line opens an argument list,
unless a definition in scope says the macro is nullary.** Requiring the `(` to
touch the name misreads 256 calls, because house styles align them
(`` `uvm_field_int   (x, UVM_DEFAULT) ``). The same-line rule misreads 12, all
one `` `define WITH iff `` in one file. It is also wrong in the cheaper
direction, because a spurious argument list still reproduces its bytes.

**C — conditionals are structured regions.** `CONDITIONAL_REGION` holds every
`CONDITIONAL_BRANCH`. A region is **live** when each branch balances its
delimiters on its own, the pairs the fallback counts to find where a run
ends. A live region's branches are each parsed in the enclosing context: as
the entries of the body or list around them, with
what an entry before the region said of those after it, as a `type` in a
parameter list or an `import` in a modport does. Among a list's entries a
branch may open with the comma that ends the entry before the region, and
a region that a comma or the list's end follows ends the entry before it,
so a name followed by one is a name rather than a type the region
declares. A **ragged** one is left to the fallback, except for
directives and declarations inside it, which are self-contained. Either way a
branch is read alone: the parser puts a fence at its end, where every rule
and every lookahead sees the end of the file, so its `` `else ``, its
`` `endif `` and what follows cannot change how it is read. An independent
count over the corpus found 96.4% of 1366 regions live, and the same with macros
expanded. That figure is historical: the parser's rule has moved since, and
the tree does not record which regions were live, so nothing re-runs it. The
ragged ones were three
idioms, and in 48 of 49 every branch opened the same thing that closes after
`` `endif ``, so a later version could format them.

```systemverilog
`ifdef SYNTHESIS
  always_comb begin        // ragged: `begin` is closed after `endif
`else
  always_ff @(posedge clk) begin
`endif
```

## The transparency invariant

> For every macro environment *E*, `preprocess(format(src), E) ==
> preprocess(src, E)`.

This follows from three properties checkable on one file without any
environment:

1. the raw token sequence, directives included and whitespace excluded, is
   unchanged;
2. every directive still owns its line;
3. no `\` continuation boundary moved.

Assert it inside `format`. It costs one re-lex and turns silent corruption into
a refusal. Two traps:

- **Never reformat a `` `define `` body.** `` `" `` makes whitespace inside it
  observable, and reindenting a continued body breaks (3). The space before a
  `\` outside `` `" `` and not after a ``` `` ``` is the exception, so that
  the `\`s can line up, as is the indentation of a line the formals continue
  on, which moves with the `` `define ``.
- **Escaped identifiers** end at whitespace, which is therefore significant.

## Expanded mode

**Rescanning by recursion.** A body and an argument are each contiguous text in
some buffer. So a nested reference is delimited in place and expanded by
recursing into its range. Nothing is re-lexed, and every token's spelling
stays a real location. The cost: a call cannot be assembled from two pieces of
text ([limitation](limitations.md#a-macro-call-cannot-be-assembled-from-two-pieces-of-text)).

**Scope and placement are separate.** A range is walked in a frame of two
parts: a scope, the formals its names resolve to with the scope the call is
written in behind them, and a placement, the expansion that places what it
emits. A body's frame has both of its own. An argument's has the caller's
scope, so `` `define OUTER(x) `INNER(x + 1) `` cannot let `INNER`'s `x`
capture its tokens, and the current expansion's placement, which is what a
diagnostic reports. A default and a call a paste builds name no formal, and
are placed by the expansion too. Whatever an expansion places is
substitution text, an argument written in a file as much as the body: its
comments are dropped, its ` `` ` and `` `" `` act, and a directive in it
ends at a continuation and is not kept as trivia, as other preprocessors
read an argument too. A token is placed with `Origins::through`, and so is a call's
own span, which is how the chain of expansions is read back without a
parent link.

**What a call records.** A call that expands records an `Expansion`: its
name, the whole call, and the `` `define `` directive it read, as placed.
A built-in's name and call are its one token, and it has no directive. A
call that does not expand, to an undefined macro, one reaching itself, or
one whose arguments do not bind, records nothing: its tokens stand, and a
diagnostic says why. `Expanded::calls` lists each call a file writes, the
outermost ones, so a reader at an offset finds the call there, one that
writes nothing included, and `Expanded::written_by` the tokens whose trace
holds it.

**` `` ` and `` `" `` make text in no file.** The result goes into a synthesised
buffer (`Origins::add_synthesised`). A paste resolves against tokens already
emitted, since either side may be a formal or a call, and is re-lexed. A
`` `name `` a paste builds is looked up only once whole, with the argument
list that follows it: UVM picks helpers as `` `m_uvm_``TYPE``_resize(ARG) ``.
A `` `name `` the paste joins nothing to has ended, and is a reference of
its own, so `` `UVM_NAME``-1 `` is `UVM-1`.
A `/` pasted onto a `*` opens a block comment, which a `*` pasted onto a `/`
closes, and onto a `/` a line comment to the end of the body's line: the
standard leaves them two tokens, but the tools such code targets read a
comment, and common_cells builds a synthesis pragma that quotes an argument
so. The comment is one token, trivia to the parser, its text substituted.
A `` `name `` written right after a name, as `` u_`__LINE__ ``, continues
it where what it expands to begins as a name would go on: the standard
joins only with ` `` `, but other tools read `u_5`, and macros name each
instance they write so. Joined only where written side by side, so
`` `TYPE`NAME `` stays two names.

**Includes** are walked at top level wherever the directive is, because the
text is a file and not substitution text. The include chain is recorded per
file (`include_trace`); the expansion chain is recorded per token. One macro
table spans the whole include tree. Quoted names search the include
directories, then the build's files for the one path that ends in the name;
two such paths are `include-ambiguous`, and the directive is kept.
`Build::resolve` is that search, over a `Reader`, and whatever lists the
headers a file needs calls it too. The first candidate the reader holds is
the file: one that cannot be read, a Git LFS pointer, a permission, text
that is not UTF-8, a device or pipe that is not empty, as `/dev/null`
is, since it may never end, or more than
`MAX_FILE_LEN` bytes from any reader, is `include-not-found` with the
reason, as a compiler would stop at it rather than look on. The store (`Origins::add_included`)
is handed the path and text, and refuses a path already open in the chain.
§22.4
searches only the include directories (and the working directory, which a
check does not depend on), and Verilator does just that; slang and VCS search
the including file's directory first, as C does, which a header can then rely
on and a conforming tool given the same directories misses. An include inside
a macro body resolves where the macro is used. A name that is not a literal is expanded first, and is taken as one
token. Cycles are caught by cleaned path, with a depth limit of 200 as the
backstop.

**Conditionals.** A branch not taken is not text: its defines never register,
its includes are never followed, and an undefined macro inside it is no error.
That is what makes include guards work. A region does not cross a file
boundary, and a macro body's region is evaluated where the macro is used.
The bodies of the branches not taken in a file's text are kept, as
written, in `Expanded::skipped`, for an editor to grey out; one in a macro
body is not, since each call decides it again.
There, the name a branch tests is the one its tokens make once substituted,
so `` `ifdef D``arg `` tests `DUNSET` when `arg` defaults to `UNSET`: how
assertion and message headers make an argument optional.

SystemVerilog 2023 lets a branch test a parenthesised expression, as in
`` `ifdef (A && !B) ``: names joined by `!`, `&&`, `||`, `->` and `<->`, each
name true when defined. They bind as the logical operators do, `!` tightest,
then `&&`, then `||`, and `->` and `<->` loosest, grouping to the right.
`` `ifndef (e) `` is `` `ifdef (!(e)) ``. The directive owns its expression
up to the closing parenthesis, which the formatter writes as it was spaced.

**Directives in a macro body** run where the macro is used. A body's
lines are what its continuations separate, so a directive there ends at the
body's next `\`, and the text after it is the macro's again. A
`` `define `` or `` `undef `` there takes effect for the rest of the
expansion and after it, as one written in its place would. Where it names a
formal of the macro around it or holds ` `` ` or `` `" ``, its text is
substituted first, so a definition can take the outer macro's arguments, or
a name pasted from them, as `` `define name``_SET(dst, src) ``. No macro in
it is expanded then, since a body is expanded where it is used. The
substituted text is new, so it is read again from a synthesised buffer,
which a diagnostic shows as the text the reference stands for; one with
nothing to substitute is defined from the body's own tokens.

**Kept directives** are those a compiler still needs after preprocessing, such
as `` `timescale `` and `` `default_nettype `` ([D20](plan.md#4-decisions)).
Each of their tokens is emitted as `DIRECTIVE_TRIVIA`, with the macros in the
operands expanded, since the definitions themselves are gone.

**Encrypted envelopes**, `` `pragma protect begin_protected `` through
`end_protected` and VCS's `` `protected `` through `` `endprotected ``, reach
the preprocessor as the one `ENVELOPE` token the lexer makes of each, and are
emitted as they are, with no macro read inside ([D21](plan.md#4-decisions)).
A conditional with no `` `endif `` that holds one is not reported, since its
plaintext may hold the `` `endif ``.

**Recoveries.** Each one keeps the surrounding tokens rather than guessing at
intent, and reports a diagnostic (`astli-preproc/src/diagnostics.rs`):

| Problem | Recovery |
| --- | --- |
| undefined macro; call missing its required arguments | the reference's tokens stand |
| too many arguments | extras dropped |
| formal with no argument and no default | expands to nothing |
| a macro that reaches itself | stands as written |
| unclosed `` `" `` | quotes to the end of the body |
| ` `` ` with nothing on one side | operator dropped, with a warning; silently where it opens or closes an argument, which substitution puts beside a delimiter |
| include not found | directive kept as trivia, marking the text missing there |
| include cyclic, or deeper than 200 | directive expands to nothing |
| conditional with no name | branch never taken |
| conditional whose parenthesised expression does not read | branch never taken |
| conditional in a macro body whose arguments make no name, or not one identifier | branch never taken |
| region with no `` `endif `` | runs to the end of its text; unreported if an encrypted envelope stands in it |
| stray `` `endif `` / `` `else `` | consumed |
| `` `elsif `` or `` `else `` after a region's `` `else `` | branch never taken |
| encrypted envelope with no `end_protected` | runs to the end of the file |
| `` `define `` whose formals have no `)` | runs to the end of the file |
| text the lexer cannot read, such as a string cut off at its line's end | kept as written, and reported once: a body's or a default's where the macro is defined, an argument's at the call |
| `` `line `` without a positive number, a quoted name and a level of 0-2 | kept as written, renumbering nothing |
| `` `timescale `` with a magnitude but 1, 10 or 100, no time unit, or a precision coarser than its unit | kept as written |
| `` `unconnected_drive `` without `pull0` or `pull1`; `` `nounconnected_drive `` with an operand | kept as written |
| `` `pragma `` with no name | kept as written |
| `` `define `` of a directive's name | defined, but the name still means the directive |

In raw mode, an undefined macro is the normal case and is not reported.

## The oracle

`astli-preproc/tests/it/differential.rs` compares token sequences against
`slang -E --comments` over the corpus, comments included and whitespace
dropped. Nothing is filtered out. Files `slang` declines for want of include
paths or defines are counted, not skipped. 1940 files agree, and 155 differ
only where `slang` departs from the standard: whitespace before a
continuation leaking into a later `` `" ``, a comment surviving in a macro
body, and a header included again once its guard is defined skipped whole,
the comments outside its guard with it. A third preprocessor agrees with us
on all but a block comment in a body, which it keeps too when asked to keep
comments. Widening the comparison found two real bugs that
targeted tests had missed, which is the argument for running the oracle
against everything.

## Cost of a table per file

Each file starts from a table of its own, as its own compilation unit
(3.12.1), holding only the predefined macros and the build's. In one unit
over a filelist's files ([D17](plan.md#4-decisions)), `Session::expand_from`
starts each from the table the file before it left.
`astli parse -I` seeds raw mode's arities by running a full expansion and
keeping only the final table. On a typical file that is 3.4 ms, over half of
it re-reading the same headers. Caching the table per build is unsound,
because include guards make a header's effect depend on the table at the
include site. The lever is a byte store shared across a run;
[limitations](limitations.md#every-include-reads-and-lexes-its-file-again)
has what re-reading costs the commands that expand, and when a store would
pay.

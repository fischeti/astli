# Language server

> **Status:** the loop is built: the handshake, the buffers, positions,
> cancellation and panics; and each open file's design is loaded when it is
> opened and again after edits, reusing every unit the edit left alone.
> Formatting is answered from the buffer, document symbols and folding
> from its raw tree, and workspace symbols from the loaded designs' indexes,
> on the pool; diagnostics are published from the buffer and the snapshot,
> the branches the build did not take among them, and their fixes and
> waivers offered as code actions. A position is looked up in the snapshot, and go to
> definition, references, document highlights, hover and inlay hints answer
> from it; semantic tokens say what each name of a file is.
> Milestone M12 in [`plan.md`](plan.md#5-milestones).

`astli lsp` is a language server for reading a design more than for writing
one. More and more of a design is written by an agent and read by a person,
and what a reader asks of an editor is to follow a name to its definition, to
see a type, a width, a parameter's value or what a macro call turns into, and
to have the problems marked where they are. An agent reads the same way:
Claude Code calls definition, references, hover and symbols as a tool, and
takes the diagnostics a server publishes after each of its edits.

It needs no setup. A server has to know a design's files, include directories
and defines before it can say anything across files, and the others ask the
user for them, as a filelist or as flags. astli already finds them: the
server reads the package the open file is in as `check` with no arguments does
([`packages.md`](packages.md)), and `astli.toml` is all the configuration
there is.

## What a request reads

A request is answered from one of two places. The buffer's raw tree has every
conditional branch and every macro call as written
([`preprocessor.md`](preprocessor.md)), is parsed on each edit in milliseconds,
and needs nothing but the buffer. A snapshot is the whole design, expanded,
lowered and elaborated, as `check` builds it.

| Request | Reads | Gives |
| --- | --- | --- |
| Document symbols, folding | the raw tree | definitions, classes, subroutines, declarations, instances, blocks, each with its range; every branch of a conditional |
| Formatting | the buffer | `astli fmt`'s output under the package's `[fmt]`, as an edit of the lines that differ |
| Diagnostics | both | the raw parse's and the tree lint rules' at once; the preprocessor's, the expanded parse's, `check`'s and the design lint rules' from the snapshot, and the branches the build did not take |
| Code actions | what was published | the edits `lint --fix` would apply, one finding or the whole file |
| Workspace symbols | each snapshot's index | every module, interface, program, checker, primitive, package and class of the packages and their dependencies |
| Definition, references, highlights | the snapshot | where a name is declared and used, a macro's `` `define `` and calls, an `` `include ``'s header |
| Hover | the snapshot | a declaration's type and width, a parameter's value, a macro call's expansion |
| Inlay hints | the snapshot | the formal a positional connection or override lands on, what `.*` connects, the value of an override or a parameter where every body agrees on it |
| Semantic tokens | the snapshot | what a name is |

## Buffers, units and snapshots

The server holds three things.

**Buffers.** The text of each open file, as the editor last sent it, and its
raw tree. They are a `Reader` that prefers a buffer to the disk, which every
read of a source file goes through. A tree is not `Send`, so the trees are
held on the main loop beside the buffers rather than in them, each parsed
when a request first asks for it and parsed again once its buffer's text
differs.

**Units.** A compilation unit, lowered: its HIR, its origins, its summary and
its parse diagnostics. A unit is a function of its own text, its build, and
the text of every file it included, and of nothing else, since units share no
macro state. That is the cache's key.

**A snapshot.** The design, the index and the elaboration over one set of
units, never changed once built. A request reads the snapshot that was
current when it started.

An edit is debounced, then the units that read the changed file are lowered
again and a new snapshot is built from them and from every unit the edit left
alone. A rebuild an edit overtakes is abandoned. A change to `astli.toml`, to
`astli.lock` or to which files exist runs discovery again.

## Where a snapshot ends

A snapshot is one design root's: the package the file is in, found from its
directory as `check` with no arguments finds it
([P1](packages.md#decisions)), or outside any package the file alone, as
`check` reads a file named. Every open file with the same root shares its
snapshot, and files of several packages, or of none, have one each. A
workspace member is a root of its own, read as `check` in its directory reads
it, its dependencies and the siblings it requires among them; a sibling's
file opened is the sibling's snapshot. A header belongs to the root of the
directory it is in, and is read through the units that include it.

A snapshot holds every design `check` analyses of its package: one for each
set of defines the package's tops give, which is one for most packages. Each
has its elaboration, its index, and each unit's path, origins and parse
diagnostics, and beside them is what the loader found wrong, as data: a
manifest that does not read, a dependency the store lacks, a file that cannot
be read. It also carries, as data, what only the manifest says of what is
reported ([Diagnostics](#diagnostics)). It is made of library types alone,
so a handler in `astli-lsp` reads it without the driver.

## Staying current

The server asks the driver two things of a design, through the trait `astli-lsp`
defines and `astli-cli` implements: which design root a file is in, asked
once when it is opened, and to load a root through a `Reader`. A load is
handed a copy of the buffers as they were when it started, each buffer's
text shared rather than copied, and whether to discover again.

An open, a change or a close of a buffer overtakes at once every load of the
design the buffer is in and of every design whose last load read the file or
asked whether it exists, and makes each due 100 ms later, a due time the
next edit pushes back. A load runs on a thread of its own, not on the pool
its units are lowered on: it waits for them, and a pool thread that waited
would hold one they need. It asks between units whether a later edit
overtook it; one that was stops lowering and is dropped. One that was not
is swapped in whole, and the snapshot it replaces is dropped on the pool.
If a buffer the load read changed before the load reached it, as a file
outside the root opened while the load had yet to read it, the snapshot is
still taken, as the nearest there is, and the design is due again. A load
not taken that discovered the package leaves the next to discover it.

Generations are counted for the whole server, never per design, so that a
load of a design closed is never taken for one of the design opened again.
Once no open file is in a design, its load running is overtaken and the
driver forgets what its loads kept for the next.

A root's plan, the packages, their files and builds, is kept from one load
to the next, and discovery runs again only when the client says a manifest,
the lock or a dependency's `Bender.yml` changed, or that a source file was
created or deleted. The server registers for `workspace/didChangeWatchedFiles`
where the client can register it dynamically. A source changed on disk that
is not open makes due the designs that read it. A client that cannot
register tells the server nothing of the disk: a design is discovered again
only when it is made again, after its files are closed and one is reopened.

A load reads the dependencies offline, from the lock and the store as they
are, and never writes the lock, so that the first snapshot is there at once.
One that could not settle or read them is swapped in all the same
([L24](#decisions)), and then the server fetches them on a thread of its
own, as `astli fetch` in the root's directory would: it settles them,
writing the lock if the resolution changed it, and checks out every commit
it locks into the store ([L10](#decisions)). The fetch is shown as
work-done progress where the client takes it, and what it says goes to the
client's log. Once it ends, the design is discovered and loaded again,
with the dependencies or with why the fetch failed. A root is fetched at
most once until the client says a manifest, the lock or a `Bender.yml`
changed, so a fetch that fails, or a dependency that still does not read
after one, is not tried in a loop; one running is never started twice. A
lock the fetch writes is such a change, and settles on the next fetch,
which finds nothing to write. `astli lsp --offline` never fetches, and
`--locked` fetches without writing the lock, failing where it would change.

The driver keeps each unit lowered, per root, keyed by its path and its
build, and with what lowering it read: every file's text, and the answer to
every question of whether a file exists, which is how an include directory
is searched. A unit is reused while every one of those reads gives the same
answer again, compared exactly; the text a unit's origins hold is what a
read is compared with, so the cache keeps no second copy of the sources. A
load keeps the units it used or made and lets the rest go; one that stopped
short keeps them over the units kept. Each load takes a ticket as it starts,
and what it keeps, plan or units, is kept only if no load that started
later kept its own already, and the root has not been forgotten since.

### What a rebuild costs

On OpenTitan, 1953 units, on ten cores, release, as the server logs each
load (`scripts/lsp-rebuild.py`, five servers of five edits each; the 100 ms
debounce comes on top):

| Load | Units lowered | Median | Range |
| --- | --- | --- | --- |
| Cold, on opening a unit | 1953 | 637 ms | 626–688 ms |
| After an edit to one unit | 1 | 57 ms | 55–65 ms |
| After an edit to `prim_assert.sv`, which 595 units include | 595 | 305 ms | 294–347 ms |
| Cold `astli check`, for comparison | 1953 | 1.10 s | |

The server holds 0.80 GB once loaded, where a cold `check` peaks at 0.83
GB. Edits to one unit leave it near 0.85 GB. Edits to the header raise it to
a plateau: over a hundred edits, every other one to the header, it stays
between 1.16 and 1.34 GB and ends at 1.20 GB. While a header's snapshot is
swapped in, the old and the new copies of its 595 units are alive at once,
and the allocator keeps that peak's pages for the next rebuild; telling it
to return freed memory at once does not lower the plateau. Of the 57 ms
after one unit's edit, about 40 go to reading every source again to see
that the kept units still hold, and lowering the one that does not; 13 to
15 to `Design::new`, 3 to the index and 2 to the elaboration. That is fast
enough that nothing finer is built ([L6](#decisions)). Comparing each file's
modification time rather than its text would save most of the 40, but
would no longer be exact.

Finding the open files' diagnostics follows each load
([Diagnostics](#diagnostics)), and the script logs it apart: about 60 ms
with `uart_core.sv` open, most of it the linter's view of the whole design,
and about 330 ms once `prim_assert.sv` is open too, since each of the 595
units that include it is checked and linted
([limitations](limitations.md#each-load-makes-its-designs-linter-and-what-its-tops-build-again)).

## From a cursor to a meaning

Sema answers by id: what an expression resolves to, what type a symbol has in
a body. A request starts from a path and an offset. Between the two is a
lookup `astli-sema` builds per file, the spelled span of every name of the
file's HIR, sorted by offset, which says what stands there: a use and what it
resolves to, a declaration, or one of the names that is not an expression, an
instance's definition, the formal a connection names, an import's package or
item, a `bind`'s target, a struct's member.

Three things make it more than a table of spans.

- **A name a macro wrote** is spelled in the `` `define ``'s body or in an
  argument, so one offset there may stand for a use in every expansion. The
  answer is each of them.
- **A header** has no unit of its own. It is read through a unit that
  includes it, and a place in it is its path, whichever unit's origins found
  it.
- **A macro call** means its expansion. A unit's expansion lists the calls
  its files write, so the call under a cursor is found, one that expands to
  nothing too, and with it the tokens it wrote and the `` `define `` it read.

A value depends on the instance. A definition's body at its defaults always
exists; where the manifest names tops ([P32](packages.md#decisions)), the
bodies the definition has under them are found by walking down from each.

### The lookup

Every request that starts at a position goes through one lookup. On the
loop it takes the snapshot current for the file's design and the buffer's
text; on the pool it finds each unit, of each design of the snapshot, whose
origins hold the file, its own text or each inclusion of a header, and in
each the byte the position names and what stands there: each name the
unit's sites give, the macro call whose `` `NAME `` the cursor is on, the
`` `include `` it is on, and the name of a `` `define `` it is on, read off
the text since no site holds it, outside a branch the build skipped. Each
place is answered per unit, since a
header's name may mean something else in each unit that includes it, and a
request says what several agree on once.

A unit's sites are made the first time a request asks for them, and kept
with the unit for as long as its snapshot lives. Its macro calls, and the
branch bodies its expansion skipped, the driver keeps in the snapshot as it
lowers the unit, with the build it was expanded with: they are a few ids
and spans a unit, and a build its units share, where its expanded tokens
are the size of the text it read ([L25](#decisions)). A call is
found among the calls a file writes outside any other, so one written in
another's argument is not found
([limitations](limitations.md#a-macro-call-in-another-calls-argument-is-not-found-from-a-cursor)).

A position is in the buffer's text, and the snapshot may have read older
text. Where a unit read the file otherwise than the buffer holds it now,
the edit has made the design due already, and the lookup answers
`ContentModified`, which tells the client to ask again, rather than answer
from places the text no longer has ([L26](#decisions)). A file not open,
one whose design has not loaded, and one no unit of its design holds,
answer nothing.

A place the snapshot holds leaves the server as a `file:` URI and a range in
the negotiated encoding, counted in the text the unit's origins hold of the
file, as diagnostics are placed; an open file is named by the URI the client
opened it with.

On OpenTitan, release, a lookup in `uart_core.sv` takes 3 ms, most of it
finding the unit among the 1953. The first in `prim_assert.sv` after a load
takes 45 ms, making the sites of the 595 units that include it, and each
after it 4 ms.

## The loop

One thread runs the server (`astli-lsp`), started by `astli lsp`, which
hands it the driver's host and points `term` at the client's log. It takes
each message from the client in turn, owns the buffers, and sends every
response. A request that reads only the buffers is answered there; one over
the design is handed to the pool with the snapshot it reads, and its answer
comes back on a channel the loop waits on beside the client's. So does each
load of a design when it ends, and the loop wakes when the next design is
due. A handler is an arm of the server's dispatch, answering at once or
handing its work to the pool.

`initialize` announces only what is built, each capability added by the
change that implements it: so far the position encoding, incremental
text document sync, document symbols, folding ranges, formatting,
workspace symbols, definition, references, document highlights, hover,
inlay hints, semantic tokens of the whole file and of a range, and code
actions of the kinds `quickfix` and `source.fixAll.astli`. A
request the server does not know is answered `MethodNotFound`, and a
notification it does not know is dropped. After `shutdown` every request is
refused as `InvalidRequest`, and `exit` ends the process with 0, or with 1
if `shutdown` did not come first, as the protocol has it.

A buffer is held under the path its `file:` URI names, made absolute and
cleaned, and the store is the `Reader` every read of a source file goes
through. A URI of another scheme, a client's `untitled:` buffer, is not held,
since no design reads it. Each change of an incremental `didChange` is read
against the text the one before it left. A position past the end of its line
is the line's end, before its `\r\n`, and one past the last line the end of
the text; one inside a character is that character's start.

## Formatting

Formatting reads the open buffer and nothing else of the design, so it is
answered on the loop. The layout is the `[fmt]` of the file's package, which
the driver reads for the server, since only it reads manifests: the package
the file is in, as `astli fmt` run beside the file finds it, so a dependency's
file takes its own package's, and a file outside any package the defaults.
The manifest is read on each request, so an edit to it counts from the next
format on. The client's formatting options, a tab size and the like, are
ignored ([L2](#decisions)).

The answer is an edit per run of lines that differ between the buffer and
`astli fmt`'s output, each replacing whole lines, and no edit for a file that
is formatted, not open, or one `[fmt] exclude` names. A refusal, and a
manifest that does not read, give no edit and a `window/showMessage` with
what `astli fmt` would say, since a format on save that does nothing would
otherwise say nothing.

## Symbols and folds

Both read the buffer's raw tree alone, so they answer before any design is
loaded, and a declaration in a branch no build takes is listed like any
other. A symbol's range is its construct, without the comments ahead of it,
and its selection range its name.

| Listed | Kind | Detail |
| --- | --- | --- |
| module, program, checker, primitive | module | the keyword, but for `module` |
| interface, package, class, covergroup | interface, package, class, class | `covergroup` |
| function, task; a method, a constructor in a class | function, method, constructor | a function's return type, or `task` |
| property, sequence, `let` | function | the keyword |
| modport | interface | `modport` |
| typedef: enum, struct or union, other; nettype | enum, struct, type parameter | `nettype` |
| enum variant, struct member | enum member, field | a member's type |
| parameter, localparam; type parameter | constant; type parameter | what is written before the name |
| port, in a header or the body | property | its direction and type, a header's taken from the port before it; one a header only names and the body declares is the body's alone |
| net, variable, genvar | variable | what is written before the name |
| instance, named gate | object | the definition's name, or the gate |
| labelled block, labelled statement | namespace | |
| `always`, `initial`, `final` | event, named by its block's label or its keyword | the keyword, when labelled |

Each name of a declaration of several is a symbol whose range is the whole
declaration, so the cursor anywhere in it finds one. A block without a label
is not a symbol, and what it declares is listed in the symbol around it, as
is a generate `if`, `for` and `case`. Not listed: what a macro call stands
for and what it is given, a `VERBATIM` region, a macro's `` `define ``, an
`extern` prototype of a module, an import, a constraint, a clocking block,
and the variables a `for` header declares. A client without
`hierarchicalDocumentSymbolSupport` is given the same symbols flat, as
`SymbolInformation`, each naming the one around it, since such a client may
not read a nested answer at all.

A fold covers a definition's or a subroutine's body from the line its header
ends on, a parameter or port list, an instance's connections, a block, a
`case`, a `generate` region, an enum's or a struct's body, each branch of a
conditional, a `` `define `` over several lines, and a run of `//` lines or
a `/* */` over several, as a comment. A group of ports, parameters,
connections, items or statements that a blank line sets apart, as the
formatter aligns it, folds as a region when it opens with a comment on lines
of its own: from that heading, which stays in view to name the group, to the
group's last line. A comment between two items of one group heads nothing,
so a fold never cuts a group the formatter keeps whole. One closed by a
token of its own at the start of its last line, `endmodule`, `end`, `)`,
ends at that token; for a client that folds whole lines only, on the line
before it, so the closer stays in view.

## Workspace symbols

Workspace symbols read the index of every design of every snapshot loaded
when the request arrives, the package and its dependencies alike, and run
on the pool, stopping between designs once the request is cancelled. Before
any design has loaded the answer is empty. Listed are the declarations at
the top level: modules, programs, checkers and primitives as modules, and
interfaces, packages and classes, each kind as document symbols give it. A
declaration several designs or roots hold, or a header several units
include, is answered once. Not listed: an `extern` prototype, which its
definition stands in for, and a macro, which no index holds; what a
declaration holds inside it is the file's document symbols'.

The query matches a name ignoring case when its characters are in the name
in order, and an empty query matches every name. Matches are sorted by how
they match: the name itself, then a name it starts, then one that holds it
whole, then one that holds its characters apart; then shorter names first,
then by name, file and place. An answer holds at most 128, a screen of a
fuzzy finder, since a short query over a large design matches thousands.

A symbol's range is its name. The index gives a line and a column counted in
characters, so the column is counted out in the text the unit's origins hold
of the file, a header's included, and the range converted to the negotiated
encoding from there. An escaped name's range covers its backslash. A name a
macro wrote is placed at the outermost call, where the name is not spelled,
and is an empty range there.

## Diagnostics

Each open file's findings are published as `textDocument/publishDiagnostics`
under the buffer's version, in two steps that read different things and
find different things, so that what the buffer alone can say is shown at
once and what needs the design follows it.

**From the buffer**, on the loop, when the file is opened, on each change,
and whenever a snapshot of its design is swapped in: what the raw parse
found malformed, the waivers that do not read, and the tree lint rules, at
the levels of the file and under its waivers, as `astli lint` in the file's
directory reads it. The raw parse keeps a region its grammar does not cover
as written; that is not published, since a macro standing for syntax is one,
and the expanded parse says what a compiler would not read. The levels are
the snapshot's, so until the design is first loaded a buffer publishes what
its raw parse found and nothing else.

Neither step reports `unused-waiver`, which `astli lint` tells once both
passes have run over one text: here they read different text at different
times, and only the units an open file holds
([limitations](limitations.md#a-waiver-that-waives-nothing-is-not-reported-in-an-editor)).

**From the snapshot**, on the load's thread once the driver hands the
snapshot back, before it is swapped in: what each unit's expansion and
expanded parse reported, `check` of the unit, and the design lint rules; where
the manifest names tops, also what only what the tops build gets wrong and
the built rules, and among the load's problems, a name declared more than
once. Only the units that hold an open file are checked, the file itself or
a header it includes, and of each only what lies in an open file of the
same design root is kept ([L21](#decisions)). A header's findings are those of every unit that
includes it and is reported, each published once
([L22](#decisions)). What is built from the tops and the linter's view of
the design are made once a load, for the whole design, and only if a unit
needs them. An edit that overtakes the load stops this step too, between
units and before each of those is made. How long this step took is logged
on a line of its own, after the load's, and not counted in it. A panic in
this step is caught apart from the load and logged: the snapshot is swapped
in all the same, with nothing from its design, and its problems placed
unless placing them is what panicked, since a snapshot lost would be lost
again on every load while the file that makes it panic is open.

Which units are reported, at which levels, and from which tops is the
driver's, read from `astli.toml` ([P8](packages.md#decisions)): it hands the
server, in the snapshot, whether `check` and whether `lint`'s design rules
report each unit, the levels `lint` reads each file of the root package at,
and each top's body. The server runs the checks the commands run over them
([L23](#decisions)).

The two steps overlap in nothing but a parse error both parses find, and in
what they read: the buffer step reads the text as it is now, the snapshot's
the text its load read. So what is published for a file is both sets, a
finding with the same range, code and message once, and

- a snapshot's findings, and the load's problems placed in an open file,
  are taken for the file only if its load read the buffer's text as it is
  now; otherwise the design is due again already, and the file keeps what
  it had;
- a change drops those of the changed file that do not end before the
  first character it changed, since their places may no longer be theirs,
  and keeps the rest until the next snapshot, so that typing at the end of
  a file does not blank everything above it. A finding with a related
  place in the same file that does not end before it is dropped too, since
  for a client that takes no related information the place is a line of
  the message ([L22](#decisions));
- a file that closes, or whose findings are gone, is published an empty
  list.

The load's problems that have a place are published at their file, open or
not, usually `astli.toml`: they cost nothing more than the load, and the
manifest's is often what explains the rest. One without a place is shown
the user with `window/showMessage` when a load first finds it, and only
then, since a design is loaded on every edit; a note is only logged. Where
the dependencies could not be read, the package is read without any of them
([limitations](limitations.md#a-load-that-cannot-read-one-dependency-reads-the-package-without-any)),
and every name they declare would be unknown. Why is placed in the
manifest, at the line its dependencies start on, since a resolution that
fails says what it lacks but not where it is required. The snapshot says
so, and then only its problems and each buffer's own findings are
published, and the design's held back ([L24](#decisions)). Once a fetch of
them has failed, the problem says why too, until one succeeds.

A finding is placed as the CLI places it ([C1](cli.md#decisions)): at the
outermost macro call when a macro wrote what it is about, through the
unit's origins and in the negotiated encoding. Its labels, the text a macro
call stands for, each call of the macro chain and each `` `include `` that
reached the file are related information, each at its place; for a client
that takes none, a line of the message each. Notes and help join the
message, a line each. An error is an error, a warning a warning, a note
information. The `source` is `astli` and the `code` the finding's, and a lint
rule's code links to its group on the rules page of the site, which lists
it.

An open file's diagnostics are published under the URI the client opened it
with, and a related place in an open file names that URI too: a client
matches a URI to its documents as written, and may escape a character, or
write a drive letter, otherwise than the path's own URI does. A file not
open is published under the URI its path makes, and cleared under the one
it was last published under.

### What the build did not take

The body of each conditional branch the build left out, under the
package's defines and those a unit's files define before it, is published
with the design's findings as a hint tagged `Unnecessary`, code
`inactive-code`, which most editors fade and leave out of a problems list
([L32](#decisions)). Its range is the lines the body is written on, not
the directives around it, and its message says why where the directive
says so plainly: the name an `` `ifdef `` or `` `ifndef `` tests, or that
an `` `else `` follows a branch taken; an `` `elsif `` or an expression
says only that it is not built. A body with nothing but space in it is not
published.

A file is read by every unit, of every design of the snapshot, that holds
it, and a header by each time a unit includes it. A body is faded only
where each of them left it out, since a header's branch one unit takes is
code to the reader of that unit: where one skips an outer branch and
another takes it and skips a branch inside, the inner body is faded. A
branch in a macro's body is decided at each call, and is never faded. As
the design's findings, it is taken only from a load that read the buffer
as it is, dropped by a change at or before it, and held back where the
dependencies could not be read ([L24](#decisions)). It has no fix, so no
code action.

## Code actions

`textDocument/codeAction` offers the fixes of what was last published for
the file, and only while that was published for the buffer's version
([L29](#decisions)). A fix is a finding's edits of its file's text
([S43](sema.md#decisions)), kept beside the diagnostic when it is
published, as bytes of the text it was found in, and converted to a range
of the buffer in the negotiated encoding when an action is made. Only the
tree rules fix what they find, so a fix comes from the buffer step, which
runs on every change and reads the text as it is now. A finding the design
step keeps across a change loses its fix, since its bytes are those of the
text before. A fix is kept only where every edit is in the file the finding
is told in, as written: not in a header it includes, nor in the text a
macro call placed. A file the raw parse did not read whole is offered no
fix, as `lint --fix` leaves it alone.

The fixes are gathered on the loop and the actions made on the pool, each
checked to parse whole once applied, as `lint --fix` drops a pass that
would not.

- **A quick fix**, `quickfix`, for each diagnostic the request's
  `context.diagnostics` names that was published with a fix: one with the
  same range, code and message. A diagnostic the client still holds from
  an older version names a range or a message the server no longer has,
  and is offered nothing. It is marked preferred, since a fix keeps what
  the code means.
- **A waiver**, `quickfix` too, for each diagnostic the request names that
  a lint rule published, matched as a quick fix is, whether or not it has a
  fix ([L34](#decisions)): "waive `rule` here", never preferred and never
  part of fix all, since it changes what the build reports rather than the
  code. It writes the attribute [S7](sema.md#decisions) makes a waiver, on
  the innermost node of the buffer's raw tree that takes an attribute and
  holds the diagnostic's range: an item, a statement, a port. A node with
  an `astli_allow` already gains the rule in its string, after the names
  it lists; otherwise `(* astli_allow = "rule" *) ` goes before the node's
  first token, which `fmt` keeps on the node's line, or a design unit's
  above it. Where the result would not waive the finding, the parser
  reading the attribute as another node's, the next node out is tried. It
  is not offered for a finding in a directive, a `` `define `` or an
  `` `endif ``, which no attribute reaches: the node around it is a body,
  a block or a region, and its waiver would cover all of it for one line.
  Nor is it offered where the node is a design unit and the range lies
  past its header, nor where the node is a lone `;`, whose finding its fix
  deletes, nor where no node holds the range. A `check` finding has no
  waiver ([S73](sema.md#decisions)), and nor have a parse error, an
  `invalid-waiver` or a branch the build did not take. A finding in a
  header or in the text a macro call placed is published where it is
  reported, at the outermost call in the file, and the waiver goes there,
  which is where `lint` reads it. The edit is checked to parse whole, and
  the waivers read from the result to cover the finding.
- **Fix all**, `source.fixAll.astli`, the file fixed as `lint --fix`
  fixes it, by the same function of `astli-lint`: the buffer linted again
  at the levels it was published with and every fix applied, one
  overlapping a fix before it left for the next pass, pass after pass,
  eight at most. Its first pass finds what was published, in the same text
  at the same levels. It is offered while something published has a fix,
  and its edit is one per run of lines that changed, as formatting's.

`context.only` keeps the kinds it names or a kind under one: `source`
asks for fix all, `quickfix` for the quick fixes and the waivers. Without it, both are
offered. An edit names the buffer's version where the client takes
versioned edits (`workspace.workspaceEdit.documentChanges`), so a client
whose buffer moved on since refuses it; otherwise it is the edits of the
file's URI. A file not open, or with nothing to fix, is offered nothing.

## Definition

`textDocument/definition` is answered on the pool from the lookup, and
stops between units once the request is cancelled. What it goes to is the
place a name is declared, its name and not the whole declaration, which
lowering does not keep ([S74](sema.md#decisions)).

| At the cursor | Goes to |
| --- | --- |
| a name used that sema resolves | its declaration; an implicit net, its first use |
| a declaration, a struct's member declared | itself, so that a client can tell it is there |
| an instance's definition | the definition |
| `.name(…)` or `.name` of a connection or an override | the port or the parameter; `.name` also the name it connects |
| a positional connection or override | the formal it lands on, only where no name inside it is under the cursor |
| an import's package and item, a `bind`'s target | theirs |
| a struct's member used | its declaration in the struct, in the body of the definition around it at its defaults |
| `` `NAME `` of a macro call | the name its `` `define `` defines; nothing for a built-in, a `+define+`, or a macro no `` `define `` defines |
| the name a `` `define `` defines | itself |
| an `` `include `` | the start of the header it read |

A definition or a package that several files declare goes to each
declaration, as the index groups them. A name a macro wrote goes,
from the `` `define ``'s body, to what it is in each expansion, and from a
call's argument, to what it is at that call. A name nothing declares goes
nowhere, and so does a name in what the parser kept as written, which may
stand for several things. A target in a dependency's checkout is a file
like any other.

Each place is answered once, in the order found, as a `LocationLink` where
the client takes links, whose origin is what the cursor was on, and as a
`Location` otherwise ([L27](#decisions)).

## References

`textDocument/references` is answered on the pool from the lookup, and
stops between units once the request is cancelled.
`textDocument/documentHighlight` is the same answer kept to the cursor's
file, and reads only the units that hold it. A file whose buffer differs
from the text its snapshot read answers `ContentModified`, as the lookup
does ([L26](#decisions)). A reference is a place that means what a name at
the cursor means, so the cursor on a use and on the declaration find the
same places.

| At the cursor | Finds |
| --- | --- |
| a name used, or declared | each use that resolves to it, a scoped or a hierarchical name's too |
| a definition or a package | each instance, import, scoped name, type, `bind` and hierarchical name that names it, and each file's declaration of it |
| a port or a parameter | its uses, and each connection or override that names it, `.name` among them, or lands on it by position, the whole expression given |
| a package's member | its uses, scoped or not, and each import that names it |
| an implicit net | its uses, the first its declaration |
| a struct's member, used or declared | each `a.b` that names it, as definition finds a member, at the defaults of the definition around it |
| `` `NAME `` of a macro call, or the name a `` `define `` defines | each call that read that `` `define ``, one another macro's body or argument writes too, and the name in the `` `define `` |

Sema goes from a use to its declaration and not back, so the way back is a
scan: each unit's sites, made once a snapshot and kept with the unit as
the lookup keeps them ([L25](#decisions)), each compared with what the
cursor's mean. A unit is scanned only where a text its origins hold, a
header's or a pasted name's too, spells the name, or for a formal the name
of its definition, since a positional connection spells no formal; a
macro's calls are read off the expansions of each unit whose origins hold
its `` `define ``'s file ([L30](#decisions)).

A name declared in a header is a symbol in each unit that includes it, and
a name a macro's body writes is one in each expansion, so two places mean
the same when what they name is spelled at the same byte of the same file;
a definition or a package means the same by its name, as several files may
declare one and each use names the one sema chose. Each place is answered
once, sorted by file and place. Without `context.includeDeclaration` the
declarations are left out; a highlight keeps them, and marks no place a
read or a write, which the sites do not say. Not found: a name in what the
parser kept as written, which may stand for several things
([limitations](limitations.md#a-name-in-an-opaque-region-is-no-reference)),
and what `.*` connects or a pattern's key names
([limitations](limitations.md#what--connects-and-a-patterns-key-are-no-references)).

A reference in another open file edited since the load is placed as
definition places it
([limitations](limitations.md#a-place-in-another-file-edited-since-the-load-is-placed-in-the-text-the-load-read)).

On OpenTitan, release, on ten cores, as a client times the request over
five servers with four files open (`uart_core.sv`, `prim_flop.sv`,
`tlul_pkg.sv` and the header defining `` `ASSERT ``): a signal of
`uart_core.sv`, which 27 units spell, takes 6 to 17 ms the first time
after a load and 6 ms after it; `prim_flop`, 490 places in the 659 units
that spell it, 14 to 21 ms and then 7 to 9; `tl_h2d_t`, 1168 places in 251
units, 10 to 17 ms; `` `ASSERT ``, 1603 calls, 10 to 13 ms. Making the
sites of all 1953 units at once takes 16 ms, and the scan of what is kept
2 to 5 ms. The four requests keep about 10 MB of sites.

## Hover

`textDocument/hover` is answered on the pool from the lookup, as markdown
with code in `systemverilog` blocks, over the range of what it is about.
What the design does not keep, the declaration as written and the comment
above it, is read from the raw tree of the file that declares it, parsed
once a request ([L28](#decisions)).

| At the cursor | Says |
| --- | --- |
| a declaration, or a name used that sema resolves | its kind, a port's direction, its type as elaborated with its width where the type does not show it, and the declaration as written: of several names, what comes before the first and its own; a definition's or a subroutine's header up to its `;` |
| a parameter, an enum member | also its value at the defaults of the definition around it, and where there are tops, each distinct value the bodies they build take, with the path of an instance that has it |
| an instance, or the definition it names | the definition's header as written, and what its overrides evaluate to in the body it builds, as values are said |
| `.name` of a connection or an override, a positional one | the port or the parameter, as its declaration is said |
| a struct's member, used or declared; an import's package and item; a `bind`'s target | what it refers to, as its declaration is said |
| an implicit net | that it is one, one bit wide |
| `` `NAME `` of a macro call | its `` `define `` with the comment above it, and what this call expands to; a built-in, what it stands for |
| an `` `include `` | the header it read, by its path under the design root |

The comment directly above a declaration, on lines of its own and with no
blank line between, is shown above it in its block, the six lines nearest
it; without one, a comment after it on its line is shown after it. A
declaration shows eight lines at most. A comment opening a file is above
the first declaration unless a blank line is between them, as a licence
header often is not.

A value is said at the defaults ([L12](#decisions)): of a parameter of a
definition with parameters, "at `fifo`'s defaults", and of a package's or
a file's, plainly. Where there are tops, each value the bodies they build
of the definition take follows, four at most and a count of the rest, or
once that every body agrees with the defaults.

A value is written by its type, on one line, as a reader of the source
would rather than as the one decimal literal `elab` prints:

- A value of an integer atom type, `int`, `byte`, `shortint`, `longint` or
  `integer`, signed or not, is a plain decimal number with its sign, where
  every bit is known. A type keeps its width, sign and states rather than
  its keyword, so an atom type is a vector `[n-1:0]` of 8, 16, 32 or 64
  bits that is two-state or signed, and a vector written out alike, `bit
  signed [31:0]`, is plain too.
- Any other vector of 32 bits or more is hex, `_` every four digits from
  the right: `32'h1000_0000`, `40'shff_ffff_ffff`. A digit whose bits are
  all `x` or all `z` is that letter, `32'hffff_xxzz`, and a value all one of
  them a single one, `64'hx`; a digit that mixes known and unknown bits has
  no hex digit, so that value is binary, grouped alike. A narrower vector,
  or an atom with an unknown bit, is the literal it is, `8'd240`, `32'sbx`.
- A struct, packed or not, is an assignment pattern by member, `'{Addr: 32,
  Speed: Fast}`, and an array, packed or not, one by element, the first
  written first: a packed one's first is its most significant. Each member
  and element is in its own type's form.
- An enum is its member's name, the member's value read in the body the
  value is, as a parameter may give it, then in the body that declares
  it. A value no member has is its base type's form, as is an enum
  member's own value.
- A union is its bits as a vector
  ([limitations](limitations.md#hover-writes-a-unions-value-as-its-bits)).

An aggregate is cut so the line stays short: a struct after 8 members, an
array after 4 elements, and either once the line is about 160 characters, with
`… n more`; one nested below 3 levels of aggregates is `'{…}`. A struct
or union type with no name is cut in the type line to its first 4
members, one nested in it to `struct {…}`, as the declaration below it
shows the rest; laid out over lines it would push the declaration as
written, which shows it whole, out of the popup.

What a call expands to is not in the snapshot: the unit is expanded again
with its build, reading the texts its origins hold, so it reads what the
load read, and the call is the one at the same place among its calls. On
OpenTitan's largest unit, `spi_device_reg_top.sv` at 560 kB with
`prim_assert.sv` included, `astli preprocess` takes 11 ms, so no expansion
is kept. The expansion is laid out by the formatter, twenty lines at most,
as the first of what a macro commonly stands for that it parses as with no
error: a module's items, statements, an expression, a data type, ports,
parameters. Neither the parser nor the formatter takes a fragment, so each
is a wrapper that makes the expansion a file, starting it on a line of its
own, the one place where both a body's indentation and an expression's
alignment come off with the wrapper's. An expression starts a line as a
case item, and must parse after `=` too, since one with a `:` of its
own, `MSB:LSB`, ends the item's values there and leaves the rest a
labelled statement. Where the formatter's text around the expansion
is not the one the wrapper predicts, that form is passed over. Expressions
come before types, as a select is laid out differently as either and is
more often a signal's. What parses as none of them is the text it renders
to, without the spaces each `\` left and the indentation its lines after
the first share, and cut at the end of the last line within 400
characters.

Each unit that holds the file is asked, and what they say is said once,
apart by a rule: a name `.name` connects and the port it connects to are
both said, and a name a macro wrote that means one thing in every expansion
is said once. Nothing is said of a name sema does not resolve, a keyword,
or a macro no `` `define `` defines.

## Semantic tokens

An editor colours SystemVerilog by its own grammar, so the server adds
only what resolution knows: what each name is. A keyword, a literal, a
comment, an operator, a system task and a compiler directive get no token,
which keeps the answer small and leaves the theme's colours for them as
they are. `textDocument/semanticTokens/full` and `/range` are answered on
the pool, from the sites of the first unit, of the first design, whose
origins hold the file, and the macro calls it lists there
([L31](#decisions)).

| A name that is | Type | Modifiers |
| --- | --- | --- |
| a module, program, checker, primitive; a class, a covergroup | `class` | |
| an interface; a modport | `interface` | |
| a package; an instance, a named block or statement, a clocking block | `namespace` | |
| a parameter, a localparam | `variable` | `readonly` |
| a type parameter | `typeParameter` | |
| a port, of a definition or a subroutine | `variable` | its direction: `input`, `output`, `inout` or `ref` |
| a net; an implicit net | `variable` | `net` |
| a variable, a genvar, a `with`'s iterator | `variable` | |
| a typedef: of an enum, of a struct or union, of anything else; a forward typedef | `enum`, `struct`, `type`; `type` | |
| an enum member | `enumMember` | `readonly` |
| a struct's or a union's member | `property` | |
| a cover point | `property` | |
| a function, a task, a property, a sequence, a `let` | `function` | |
| `` `NAME `` of a macro call; of a built-in | `macro` | `defaultLibrary` for a built-in |

Every name a declaration declares has `declaration` too. A name used is
what it refers to; `.name` of a connection or an override, the port or the
parameter; an instance's definition, an import's package and item, and a
`bind`'s target, what they name. A member after a dot is a struct's only
where the type before it, in the body of the definition around it at its
defaults, is a struct or a union; otherwise it may be a method, and has no
token. No standard type is an instance, and `namespace` is what a
hierarchical name reaches into, as a package is what `::` reaches into; a
custom type would be coloured by no theme. `parameter` is an argument in
the protocol, and a parameter here is a constant, which themes colour as
`variable.readonly`. A port's direction and a net have no standard
modifier, so theirs are the legend's own, and a client that does not know
them colours the name as the variable it is.

No token is given to a name sema leaves unresolved, to one in a region the
parser kept as written, to a constraint or a nettype, or to a positional
connection, whose names are tokens of their own. A token is a name written
in the file where it is: a name a `` `define ``'s body spells is a token
there only where it means one thing in every expansion, and a name pasted
together by a macro is in no file. A macro call written in another call's
argument is not listed among the unit's calls, so it gets no token
([limitations](limitations.md#a-macro-call-in-another-calls-argument-is-not-found-from-a-cursor)).
Two sites at one span agree, or the span gets the formal's where one is
`.name` connecting a name to a port of that name, or gets nothing. Every
token is one name, so none spans lines, which a client need not accept.

Positions are counted in the negotiated encoding in the text the unit read,
each relative to the one before as the protocol has it. A buffer that
differs from that text answers `ContentModified`, as a lookup does
([L26](#decisions)), and a file whose design has not loaded, or which no
unit holds, answers nothing. Since an editor asks for tokens on each edit,
before the design is loaded again, each snapshot swapped in sends
`workspace/semanticTokens/refresh` to a client that takes it, which asks
again.

A header several units include is read through the first: what its names
are is almost always the same in each, and where it differs, as a name the
header uses that one unit declares as a parameter and another as a net, it
is coloured as the first unit has it
([limitations](limitations.md#a-header-several-units-include-is-coloured-as-the-first-reads-it)).

On OpenTitan, release, `spi_device_reg_top.sv`, 560 kB, has 23,763
tokens. The first request after a load takes 23 ms in the server, most of
it making the unit's sites; each after it 4.4 ms, and 11 ms for the client,
which reads the 370 kB answer. That is fast enough on each edit that
neither `full/delta` nor a cache of the answer is built.

## Inlay hints

`textDocument/inlayHint` is answered on the pool from the lookup at the
start of the requested range, so a buffer that differs from the text its
snapshot read answers `ContentModified` ([L26](#decisions)), and a file not
open or not loaded answers nothing. Each unit that holds the file gives
its hints between the range's two ends; one that several units give alike
is given once, and two that differ at a place, as a header's instance may
mean something else in each unit, are both left out.

| Kind | Where | Says | Answered |
| --- | --- | --- | --- |
| formal | before a positional override or connection | the parameter or port it lands on, `clk_i:` | yes |
| `.*` | after it | the ports it connects, those no other connection beside it takes | yes |
| value | after an override, or a parameter's declared value, that is not a literal, nor a concatenation or pattern of literals | what it evaluates to, `= 32'h1000_0000`, as hover writes a value | yes |
| port | before a named connection, `.name(…)` or `.name` | the port's direction and type, as its declaration would write them | no |

Nothing is hinted that the text says already: a named connection has no
formal, an argument written as the formal's name, `clk_i` given to
`clk_i`, has none, nor a value written as hover would write it, as an enum
member's name. Nothing is hinted at an instance of a definition no file
declares, a gate, or an argument past the last formal.

A hint is placed only at text the file writes and uses where it is
written. What a macro wrote, and what a macro call's argument gave it, are
placed through the call, so their one place in the `` `define `` or in the
argument may stand for every expansion, and none of it is hinted
([limitations](limitations.md#an-instance-a-macro-call-writes-has-no-inlay-hints)).

A value, and a port's type, depend on the body, so each is hinted only
where it is one for sure ([L33](#decisions)): in a package or at a file's
top level, in a definition without parameters, or where the manifest
names tops that build the definition around it, when its defaults and
every body they build agree. An override's is what the instance's body is
given, from each body of the definition the instance stands in. A
definition with parameters and no tops is known only at its defaults,
which a hint cannot say, as hover does, and a definition's instances
seldom all keep.

A label holds 32 characters at most: a longer value is cut to `…`, and a
list of ports to the names that fit and `…`, and the whole is the hint's
tooltip.

Which kinds are answered is a table in the server, since an editor
switches hints on and off as a whole and the server has no settings
([L2](#decisions)). Counted over the corpus packages' own files, each
asked for its whole text, release, with every kind answered and no tops:

| Package | Files | Lines | formal | `.*` | value | port |
| --- | --- | --- | --- | --- | --- | --- |
| common_cells | 214 | 24 395 | 19 | 6 | 16 | 2 459 |
| axi | 92 | 35 496 | 34 | 15 | 30 | 3 405 |
| cva6 | 96 | 39 435 | 0 | 6 | 121 | 2 484 |
| cheshire | 12 | 7 185 | 1 | 2 | 13 | 786 |

A port's type would stand at nearly every connection, since real code
connects by name: six to eleven in a hundred lines, and in `axi_cdc.sv` 54
in 254 lines, one on nearly every line of each instantiation. The other
kinds are a few in a thousand lines, and where they are dense they are
what a reader would otherwise count out or look up: what a `.*` connects,
a package's computed constants, 96 of cva6's 121 values in the opcode masks
of `instr_tracer_pkg.sv`.

## Decisions

| # | Decision | Why |
| --- | --- | --- |
| L1 | The server is for reading: diagnostics, navigation, hover, inlay hints. Rename, completion, and structure kept from a half-typed buffer are not part of this design | They are what a reader and an agent use. Completion needs a tree from a buffer missing its closers, which the parser gives up whole ([limitations](limitations.md#a-construct-missing-its-closer-falls-back-whole)), and rename needs every reference to be certain. Both build on what is here, so they can follow it. |
| L2 | No setup: the package the open file is in, found and read as `check` with no arguments does ([P1](packages.md#decisions), [P17](packages.md#decisions)), with its `[fmt]`, `[lint]` and `[top.*]`. A file outside any package is read alone. The server has no configuration file and no settings of its own | Include directories and defines are what a server cannot guess and a user will not keep current by hand. Discovery has them. A second place to configure them would disagree with the first. |
| L3 | Standard protocol only: no request, view or command a client must be written for | Every editor and every agent's client then has all of it. A hierarchy view or an instance picker is a client per editor, and the first is `astli elab`'s job. |
| L4 | A crate of its own, `astli-lsp`, which the driver starts behind `astli lsp`, over stdio. It depends on library crates alone: what it needs of a loaded design, choosing the package, settling dependencies, the analysis, it defines as a trait, which `astli-cli` implements and hands in. It writes nothing to the terminal; the driver sends what `term` writes to the client's log through a handle the crate gives it, and maps how the server ended to an exit code | The driver is large, and the server will grow to thousands of lines. Loading a design is the driver's ([D18](plan.md#4-decisions)), and turning the dependency around keeps it there without lifting it into a library first. Like `astli-package` and `astli-resolve`, the crate serves the driver alone and promises no API. |
| L5 | `lsp-server` with `gen-lsp-types`. The main loop is synchronous, and owns the buffers and their raw trees; work over the design runs on the pool, against a snapshot | The pipeline is synchronous and its parallelism is rayon's; a tree is not `Send` ([D13](plan.md#4-decisions)), so it stays on the thread that parsed it. An async framework brings a runtime for nothing that waits. |
| L6 | A cache of lowered units under a whole rebuild: an edit lowers again the units that read the changed file, and the design, index and elaboration are built anew. No `salsa` | Expanding, parsing and lowering is what the cache keeps, and its key is exact. Cold, `check` takes 30 ms on ibex, 0.2 s on ara and 1.1 s on OpenTitan on ten cores, so the rest is measured before anything finer is built. [S4](sema.md#decisions)'s queries stay functions of ids, which is what a finer scheme would need. |
| L7 | A snapshot is immutable and swapped whole. A request reads the one it started on, a rebuild checks between units whether an edit has overtaken it, and the snapshot it replaces is dropped off the request's path | No request sees half of an edit, and none takes a lock to read. Dropping a design takes tens of milliseconds, which is why a command leaks it. |
| L8 | A place leaves the server as a path and a range. A `SourceId` and a `FileId` mean something within one snapshot alone, and each unit keeps its own origins | A `FileId` is a position in the design's list, which shifts with the file set, and a header has a `SourceId` per unit that includes it. With nothing outliving a snapshot, no identity has to be stable, and one store across units is not needed. |
| L9 | Positions are UTF-8 where the client accepts it, and converted to UTF-16 code units through the line table otherwise | Spans are bytes. The protocol's default is UTF-16, and a diagnostic's column, which counts characters, is neither. |
| L10 | A load reads the dependencies from the lock and the store, offline, and writes no lock. One that finds them missing is swapped in, and then the server fetches them in the background, as `astli fetch` does, writing the lock where the resolution changes it; then it loads again. Once a root until a manifest, the lock or a `Bender.yml` changes. `--offline` never fetches | The first snapshot should not wait on the network, and an offline load locks nothing it could not check out. A fresh clone should work once opened, as it does under any command, and the lock the fetch writes is the one `check` would write. Once a change, since a fetch that failed fails again until something it reads changes. |
| L11 | Diagnostics are published, for the packages [P8](packages.md#decisions) reports on, in two steps: the buffer's own at once, the design's when its snapshot is built. A finding in what a macro wrote is at the outermost call, and its labels and its macro and include chain are related information | The first step is as fast as typing and needs no design. Published diagnostics are what an agent's client takes. One place per finding is what the CLI already settled ([C1](cli.md#decisions)). |
| L12 | No active instance. A value is shown at its definition's defaults, and where the manifest names tops, with the distinct values it takes under them and the instances that have each; an inlay hint shows a value only where they agree | Which instance a reader means is client state the protocol has no place for. A definition's bodies are few, since instances with equal parameters share one ([S22](sema.md#decisions)), so all of them fit in a hover. |
| L13 | A panic in a request is caught and answered as an error. The formatter's stack overflow on a chain a thousand links long stays ([limitations](limitations.md#a-chain-of-postfixes-or-mixed-operators-2048-deep-overflows-the-formatter)) | A command that panics ends; a server that does takes every open file's state with it. An overflow is not caught, but only a fuzzer writes such a chain, and a client starts a server that died again. |
| L14 | Formatting is the whole file, returned as an edit of the lines that differ. No range formatting | The formatter lays out a file, not a part of one. A whole-document edit moves the cursor and reopens folds in most editors. |
| L15 | Every editor but VS Code starts `astli lsp` from its own configuration, upstreamed where the editor keeps a list of servers. The Claude Code plugin names it in a `.lsp.json`. VS Code gets a thin extension that ships the binary and has no view, command or setting beyond the binary's path | The binary is the product, and is already built for each platform. VS Code starts no server without an extension, and one that downloads nothing and configures nothing is one a user never has to think about. |
| L16 | Only work on the pool is cancelled: `$/cancelRequest` sets the request's flag, which its work reads between steps, and a request cancelled before its answer is sent is answered `RequestCancelled`, whatever its work made. A request answered on the main loop has been answered before the cancellation is read | Requests over the design are the ones that take long. One answered on the loop has already been answered by the time the loop reads the next message. A flag the work reads costs nothing until it is set, and the work decides where it can stop. |
| L17 | A panic is caught around each message on the main loop, and around each piece of work on the pool, and told to the client's log; a request's answer is `InternalError`. What `term` writes, which a command writes to stderr, goes to the client's log as `window/logMessage`, without colour. The standard panic hook still writes to stderr | A panic on a rayon thread that reached rayon would abort the process. Stdout is the protocol's, and nothing in astli writes there but a command's result; stderr a client may not show. The hook's line names where the panic was, which a bug report wants. |
| L18 | A snapshot is one design root's: the package an open file is in, as `check` with no arguments finds it, or the file alone outside any. Files of one root share it; a workspace member is a root of its own | It is what `check` would say in the file's directory, which is what a user compares the editor with. A root is cheap to find from a path and never depends on what else is open, so opening a file never changes another's design. A member's file read inside a sibling's design would be read with the sibling's build, and which sibling would depend on the order files were opened. |
| L19 | A unit is cached under its path and build, valid while every file it read reads the same and every file it asked after exists as it did. No hash, and no knowledge of the preprocessor | What a unit read is all it depends on, and recording it at the `Reader` catches what a list of included files would miss: a header created earlier on the include path. Comparing with the text its origins already hold is exact and costs no memory. |
| L20 | A root's plan is kept until a manifest, the lock or the set of source files changes, as `workspace/didChangeWatchedFiles` says; edits debounce for 100 ms | Discovery walks the package and settles its dependencies, which an edit to a source file does not change. 100 ms is longer than the pause between keys and short enough that the design is current by the time the reader looks. |
| L21 | Diagnostics are published for open files only, and the load's problems at their file. Of a design, only the units that hold an open file are checked and linted | `check` over a whole package is what a cold run costs, 1.1 s on OpenTitan, and a design is loaded again on every edit. The files open are the ones being read; CI's `check` covers the rest. A problem is the load's, found whatever is open, and the manifest's is the one that explains why the rest is missing. |
| L22 | What is published for a file is the buffer's findings and the snapshot's together, one with the same range, code and message once. A snapshot's, and the load's problems placed in an open file, are taken for the file only if its load read the buffer's text as it is now; a change keeps those of the changed file that end before the first character it changed, related places in the file and all, until the next snapshot. A header's are those of every reported unit that includes it | Neither step shows a finding at a place its text no longer has, and neither waits for the other. The text before an edit is unchanged, so what is found there is placed exactly, and the design's findings above the cursor do not blink out at each key. A header means something in each unit that includes it, as `check` reports it through each. |
| L23 | What the driver's policy decides comes as data: the snapshot says whether `check` and whether `lint`'s design rules report each unit, the levels `lint` reads each root file at, and each top's body; the server runs the checks the commands run over them. The tree rules' levels are the snapshot's too | Which files are reported ([P8](packages.md#decisions)), the levels, the waivers and the tops are the manifest's, which only the driver reads, and levels can extend a style that is a dev dependency, which only discovery finds. As data, a finding is the same whether `check` or the server runs it, and no second copy of the policy can disagree with the first. |
| L24 | A snapshot whose dependencies could not be read says so, and then only its problems and the buffers' own findings are published; why is a diagnostic in the manifest, with why the last fetch failed if one did | The package is then read without any dependency, so every name one declares would be reported unknown, a wall of findings that says nothing. A fresh clone is that case until the fetch ends, and an offline server or a fetch that fails leaves it so: the manifest's diagnostic says which dependency the store lacks, beside the requirements, and names the command. |
| L25 | A request at a position goes through one lookup, which gives each unit that holds the file, the byte, the sites there, the macro call and the `` `include ``. A unit's sites are made on the first ask and kept with it; its macro calls and skipped branches the driver keeps in the snapshot, and not its expanded tokens | Definition, references, hover and inlay hints all start from what stands at a place, and finding it is the same for each. Sites take a walk of the unit's HIR, which a header's 595 units make 45 ms of, so they are made once a snapshot rather than once a request, and only for the units asked about. A unit's calls are ids into the origins the snapshot keeps already. Its tokens would cost as much as its text again, for every unit, to show the expansion of a call a reader hovers, which expanding that one unit again from its build, kept in the snapshot, gives when asked. |
| L26 | A lookup in a file whose buffer differs from the text its snapshot read answers `ContentModified` | The position is in the buffer's text, and the snapshot's places are in the text it read, so any answer would be placed where the text no longer is. The edit has made the design due already, and the client asks again. Mapping the position back through the edit would need the edits kept since the load. |
| L27 | Definition answers every place what stands at the cursor leads to, each once: a name's declaration, each declaration of a definition several files declare, what a macro-written name is in each expansion. A declaration answers itself, as links where the client takes them | A name in a header or a macro's body means one thing per inclusion or expansion, and a reader asking where it is declared wants all of them, not the first unit's. An answer of itself lets a client say "this is the definition" rather than nothing. A link's origin tells the client what the answer was for, which a macro call or a positional connection spans more widely than the word under the cursor. |
| L28 | Hover shows a declaration as written, read from the raw tree of its file, with the comment above it in the same code block. A value is said at the defaults and for each distinct value under the tops, an integer atom type's as a plain number | Lowering keeps a declaration's name and not its range ([S74](sema.md#decisions)), and the raw tree has every declaration as written, the ones a branch hides too, so a hover reads the one file it shows. A comment in SystemVerilog is plain text, which markdown would mangle, and in the block it is shown as written. A sized literal says a value exactly, and `32'sd8` for an `int` is noise where `8` says the same. |
| L29 | A code action is made from what was last published for the file, while that was published for the buffer's version; a quick fix for each diagnostic the request names that was published with a fix, and fix all as `lint --fix` fixes the buffer, at the levels it was published with | A fix is bytes of the text its finding was found in, and the buffer's findings are found again on every change, so what was published for the version is what the fix is right for. Matching the client's diagnostics against what was published, rather than finding again what lies in the range, offers nothing for a diagnostic the client holds from an older text. Fix all lints the fixed text again, as `lint --fix` does, since a fix that overlaps another is right only for the text the other leaves; its first pass is what was published, the same text at the same levels. |
| L30 | References scan each unit's kept sites for those that mean what the cursor's mean, a symbol or a member by where its name is spelled and a definition by its name, in the units whose text spells the name. No table from a declaration to its uses is kept. A name in an opaque region is not listed | The sites are what costs, and the lookup keeps them already; a table built from them would be built again on every edit, for a request a reader makes now and then, where the scan takes milliseconds. A header's symbol is one per unit that includes it, and a reader means one. Whether a text spells a name is a superset of where a use may be, where the index's references are not: a name sema finds among the definitions, as the head of `top.sig`, is no reference in a summary. The protocol's answer is a flat list with no place to say one is uncertain, and an opaque region's name may mean any declaration of it. |
| L31 | Semantic tokens say what a name is, from the first unit that holds the file, in standard types where one fits and with a custom modifier for a port's direction and a net. Nothing the grammar colours gets a token, and no `full/delta` | The grammar already colours keywords, literals and comments, and a token over them would fight the theme for nothing. Asking every unit that includes a header would walk each one's HIR on every edit, 595 of them for `prim_assert.sv`, to settle a disagreement that almost never arises. A custom type is coloured by no theme, where a custom modifier on `variable` falls back to the variable's colour. The whole of a 560 kB file takes 4.4 ms. |
| L32 | A branch the build did not take is a hint diagnostic tagged `Unnecessary`, published with the design's findings, and only where every unit that reads the file left it out. Not a `comment` semantic token | The protocol has no token for inactive code. A `comment` token recolours the code as a comment, which hides what it is from a reader who still reads it as code; a faded hint keeps the grammar's colours and stays out of the problems list. Published as a diagnostic, it is versioned, kept across a change and cleared as every other finding is, and it is the design's, as which branch is taken depends on the build. A header's branch taken by one unit is code there. |
| L33 | Inlay hints are the formal a positional argument lands on, what a `.*` connects, and a value that is not a literal where it is one for sure: in a package, at a file's top level, in a definition without parameters, or where the tops build the definition and every body agrees. A port's direction and type at a named connection is built but not answered. Only text written and used in the file is hinted; a label is cut at 32 characters, the whole in its tooltip | An editor switches hints on and off as a whole, so a kind that floods is worse than one missing: counted over the corpus, a port's type is six to eleven hints in a hundred lines, one at nearly every connection, and the others a few in a thousand. A value at a definition's defaults is what hover marks as the defaults', which a hint cannot; most instances override them. A macro's text stands for every expansion at one place. |
| L34 | A waiver is offered as a code action for each lint finding the request names, fix or not, on the innermost node that takes an attribute and holds it, and not for one in a directive or a design unit's body; never preferred and never in fix all | A design rule's finding has no fix, and a waiver is the one thing an editor can do with it. It is a quick fix because an editor lists those beside the diagnostic, which is where a reader decides; not preferred, since it hides a finding rather than settling it, and an editor applies a preferred one without asking. The innermost node waives the least. No attribute reaches a directive, and the node around one is a body or a block, whose waiver would hide every finding of the rule in it for one line. Offered only for what the request names, it adds one action beside a diagnostic, not one per finding of the file. |

## Prior art

slang-server is the closest in what it shows, and the model for hover and
inlay hints: a symbol's type, width and value, the macro a token came from,
port and parameter names at a positional connection. It reads its design from
`.slang/server.json`: slang's flags, a `.f` file or a command that prints one,
and include directories. Without them it indexes the workspace and compiles
only the definitions the open file names, which its documentation says misses
macros an earlier file of the unit defined, and deep or upward hierarchical
names. A full design is elaborated again on each save. Its hierarchy view and
its choice of an active instance per module are its VS Code client's, which is
what L3 and L12 decline.

verible's server needs a `verible.filelist` at the root before it follows a
name across files. svls is svlint in an editor, and configures include paths
and defines in `.svls.toml`. svlangserver indexes by glob settings. Sigasi
and DVT read a project file or an argument file.

rust-analyzer, ruff and ty are the shape of L5: `lsp-server`, the generated
protocol types, and scheduling and cancellation written on top. ruff and ty
are also L15's: the server is a subcommand of the one binary, and their
VS Code extensions bundle it per platform.

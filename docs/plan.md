# Project plan

> **Status:** lexer, preprocessor, parser, formatter v0, the crate APIs, file
> selection and pickling, sv-tests, syntactic lint and names in a definition
> done (M1–M9), then elaboration, discovery and terminal output (M11, M10,
> M15), conformance and structure (M14, M18). M12, M13, M16, M17, M19 to
> M24 are open.

## 1. What this is

SystemVerilog language tooling in Rust, built around one lossless syntax tree.
The name is Swiss German *Ästli*, "little branch", which is also an AST, in the
line of Zurich's Zopfli and Brotli. Every library crate is prefixed `astli-`,
`astli` re-exports them all, and the driver is `astli-cli`, whose binary is
`astli`.

Existing options are unsatisfying: `verible-verilog-format`'s output is not
what I want, `slang` is excellent but C++ and not built for formatting, and the
Rust attempts (`sv-parser`, `moore`, `svls`) are slow, abandoned, or not
lossless. A tool written in Rust that needs an elaborated design links a
C++ compiler, or runs one as a process of its own and reads what it writes.

### Objectives, in priority order

1. **A formatter I actually want to use**, correct on `` `ifdef ``-heavy,
   UVM-macro-heavy code and not only on textbook RTL.
2. **A reusable lossless syntax layer** for a linter, an LSP, refactoring.
3. **A standalone preprocessor crate.** The Rust ecosystem has nothing good.
4. **A design read whole**, for `astli lint` and `astli check`: name
   resolution, constants, types, elaboration ([`sema.md`](sema.md)).
   `check` reports what the standard makes an error, and says where astli
   could not read the design, so a run that finds nothing has read all of
   it ([D24](#4-decisions)).
5. **A design found, not listed:** `astli` run without a filelist, and its
   dependencies resolved as Cargo does ([`packages.md`](packages.md)).
6. **A design built, run and tested:** `astli build`, `astli run` and
   `astli test` drive a simulator as Cargo drives `rustc`, keeping what it
   compiled ([`build.md`](build.md)).
7. **A frontend other tools build on:** each body a design builds as one
   typed view, elaborated, sized and resolved, with a reason wherever it is
   unknown, so a synthesis or analysis tool written in Rust needs no C++
   compiler beside it ([D23](#4-decisions)).
8. **The hardware a design describes:** registers, latches and the logic
   between them, inferred from each body and exact wherever astli reads the
   design, for structural lint, clock and reset domain crossings, and the
   tools that lower it further ([D23](#4-decisions), [D25](#4-decisions)).

### Non-goals

- Optimising logic, mapping it to cells, writing netlists. The hardware
  astli infers has one fixed form per construct, and every choice between
  equivalent forms is its reader's. Printed as Verilog, it is the same
  design in a smaller language.
- Replacing the simulators that `build` drives. One of astli's own is an
  experiment beside them ([D26](#4-decisions)), and no objective until it
  has shown its worth.
- Full Annex A coverage before shipping; see [D3](#4-decisions).
- A separate Verilog-95/2001 mode.

`slang` is the reference to consult when a design question has a non-obvious
answer. Understand its choices; don't transliterate them or reuse its type
names.

## 2. Architecture

```mermaid
flowchart LR
    syntax["astli-syntax<br>lexer, SyntaxKind"] --> preproc["astli-preproc"]
    preproc -->|raw: formatter, LSP| parse["astli-parse<br>→ rowan tree"]
    preproc -->|expanded: compiler| parse
    parse --> fmt["astli-fmt"]
    parse --> index["astli-index"]
    parse --> sema["astli-sema<br>HIR, elaboration"]
    sema --> lint["astli-lint"]
    sema --> ir["astli-ir<br>the word IR"]
    ir --> lint
    preproc --> package["astli-package<br>astli.toml"]
    package --> resolve["astli-resolve<br>fetch, versions"]
    ir --> sim["astli-sim<br>the simulator"]
    index & sema --> lsp["astli-lsp<br>the server's loop"]
    text["astli-text<br>spans, Origins, Diagnostic"] -.-> preproc & parse & diag["astli-diag"]
    fmt & index & lint & ir & diag --> umbrella["astli<br>re-exports"]
    fmt & index & lint & ir & diag & resolve & lsp & sim --> cli["astli-cli<br>the driver"]
```

| Crate | Holds |
| --- | --- |
| `astli-text` | Source ids, spans, the buffer store (`Origins`) and its origin map, `Diagnostic`. No dependencies. |
| `astli-syntax` | `SyntaxKind` (tokens *and* nodes, one enum), the `logos` lexer, keywords, the `rowan` `Language` impl, and `ast`: typed views generated from `astli.ungram`. |
| `astli-preproc` | Directives, the macro table, expansion, includes, conditionals. Both output modes. No grammar. |
| `astli-parse` | The event-based parser, the tree builder, `SyntaxTree`. |
| `astli-diag` | Rendering a diagnostic with its expansion and include chain (`ariadne`). |
| `astli-fmt` | `format`, and the transparency check that guards it. |
| `astli-index` | What each file declares and uses at the top level (`Summary`), and those names resolved across files (`Index`). |
| `astli-sema` | The HIR one file's tree lowers to, and the analyses over it ([`sema.md`](sema.md)). |
| `astli-ir` | The word IR: the hardware each module of an elaborated design describes, as a graph ([`ir.md`](ir.md)). |
| `astli-sim` | The simulator: a whole design's word IR as machine code in memory ([`sim.md`](sim.md)). Behind `--sim astli`, a preview (D26). |
| `astli-lint` | Lint rules over one file's raw tree, over a file of an elaborated design, and over what its tops build; their groups and levels ([`sema.md`](sema.md)). |
| `astli-package` | A package's root and its `astli.toml`, read whole: `[package]` interpreted, `[fmt]` and `[lint]` handed to the driver ([`packages.md`](packages.md)). |
| `astli-resolve` | Dependencies fetched with `gix` into a cache every design shares, a mirror per repository and a checkout per commit, and their versions chosen with PubGrub ([`packages.md`](packages.md)). |
| `astli-lsp` | The language server's loop: the protocol, the client's buffers, positions in the negotiated encoding, work handed to the pool, and the snapshot of each open file's design, kept current as buffers change ([`lsp.md`](lsp.md)). Loading a design it asks of the driver, through a trait. |
| `astli` | The umbrella: each library crate re-exported whole as a module, but `astli-package`, `astli-resolve`, `astli-lsp` and `astli-sim` ([`api.md`](api.md)). |
| `astli-cli` | The driver: one subcommand per stage (`lex`, `preprocess`, `parse`, `fmt`, `lint`, `check`, `elab`), `files` and `pickle`, `build` and `run`, the dependency commands, filelists, parallelism, rendering. |
| `astli-wasm` | The stages behind `wasm-bindgen`, for the explorer page: the page's files in, JSON out, offsets in UTF-16 code units. A file's stages, and `check` and `elab` over the design the files make, assembled from the libraries without the package the command reads. Never published. |
| `astli-fuzz` | Random input for the parser, the formatter, `check` and `lint`, what each is held to for any input, and the command a nightly workflow runs. Never published. |

What each crate *exposes* is in [`api.md`](api.md). Corpus-wide research tools
(`metrics`, `verbatim-report`, `unformatted`, `lint-report`,
`consts`, `bender-lock`) stay examples, as does `show`, a tour of how
diagnostics render. The rule is that a
per-file dump belongs to the driver and a question about the corpus stays an
example.

**Two token streams, one grammar.** Raw mode keeps directives, macro calls and
every conditional branch as structure and follows no include. The formatter and
the LSP's in-buffer requests read it. Expanded mode expands macros, follows
includes and evaluates conditionals, with per-token provenance. The parser is
generic over the stream and does not know which one it has. An expanded tree
spans every file its expansion read ([D19](#4-decisions)).
[`preprocessor.md`](preprocessor.md) has the design.

**Trivia.** Whitespace and comments are tokens in the tree, placed by the
builder: leading trivia goes to what follows, and a same-line comment stays
with the token before it. The formatter plans its own comment placement on top
of that ([`formatter.md`](formatter.md#design)).

**Diagnostics.** `Diagnostic` lives in `astli-text` so that every producer can
construct one without a new dependency edge. Its `Span` says which expansion
placed the token, so a message about a macro-produced token can point at the
call the user wrote. The expansion chain is derived at render time. The message
is a pre-rendered `String` and the code a `&'static str` newtype, because
`astli-text` cannot see `SyntaxKind`. The preprocessor, the parser and sema
each keep their codes in one `diagnostics.rs` catalogue; a lint finding's
code is its rule's name, and `invalid-waiver` sits with the waivers that
report it. `files` finds three of sema's problems from the index alone, and
spells their codes, `declared-twice`, `unknown-definition` and
`unknown-package`, where it reports them. The lexer reports nothing: `LEX_ERROR` tokens in
the tree are the record. Parser diagnostics sit beside the events and are
truncated by rollback, so almost everything a speculative rule could say is
withdrawn; what survives is a run left unclosed at end of file. What the
parser kept as `VERBATIM` is read off the finished tree instead: in raw mode
as a `not-parsed` warning that `parse` prints and `fmt` does not, since there
it is often the right result; in expanded mode as an error among the parse's
own, at its first token, which `check` reports ([D22](#4-decisions)). Only
expanded mode reports undefined macros, since in raw mode they are the normal
case.
Rendering uses `ariadne` with `IndexType::Byte`: its default counts characters,
and one multi-byte character puts every later caret on the wrong line.

**Parallelism** runs on one `rayon` pool, which the driver sizes from `-j`: the driver gives it a file per task, and the libraries split a design's bodies on it ([D13](#4-decisions)).
Output stays in the order files were named, so runs can be diffed. Measured
4.9x on 8+2 cores over 3000 files.

## 3. Formatter model

- **Trivia is placed, never skipped.**
- **Separation is requested, not written.** Rules request a minimum
  separation, resolved when the next token is written. This gives no trailing
  whitespace and indentation without call sites.
- **Whitespace is discarded, its signal kept.** Blank lines become a gap
  width.
- **Line breaking** uses a Wadler-style document IR; **alignment** is a
  post-pass ([D4](#4-decisions)).
- **Preprocessor transparency is an assertion inside `format`**, not only a
  test ([D5](#4-decisions)).

## 4. Decisions

| # | Decision | Why |
| --- | --- | --- |
| D1 | `logos` for lexing, `rowan` for the tree | `rowan` is the Roslyn lossless-tree model. Lexer modes only where one earns itself; `` `define `` bodies turned out to need one rule, not a mode. |
| D2 | Hand-written recursive descent, event-based, with snapshot and rollback | SV is not LL(k): `foo bar;` and `(a)(b)` need lookahead or backtracking. A formatter must give bytes back on a wrong guess, which is undo, which checkpoints cannot do. |
| D3 | **Verbatim fallback from day one** | An unparsed construct becomes a byte-exact, balanced `VERBATIM` node at an item, member or statement boundary, so a useful formatter ships at partial grammar coverage. |
| D4 | Column alignment is a post-pass over emitted lines | lowRISC requires aligned connections and encourages aligned declarations. Runs of same-shaped siblings align. A blank line ends a run and a comment line does not: one annotates a group, the other ends it. A long trailing comment gives up its column first. A row whose other columns would take it past the width splits the run: the rows on either side, and a run of rows that do not fit, align among themselves, so no table has holes. Precedent: gofmt's `tabwriter`. |
| D5 | Formatter is preprocessor-transparent, asserted | [`preprocessor.md`](preprocessor.md#the-transparency-invariant). |
| D6 | Formatter never follows `` `include `` | Each file is formatted alone. |
| D7 | Few knobs: indent (2), width (100), `max-pad` (12), in `astli.toml` only | Opinionated is cheaper and what people want. No flag or variable per knob, so every run in a project formats the same. |
| D8 | MIT OR Apache-2.0 | Rust norm. |
| D9 | Provenance per token, not per byte, carried by the span | Tokens are emitted, not text, so a macro argument token keeps its own call-site span. No role-swapping flag. A text `-E` mode would need its own path. A buffer seen through an expansion gets its own `SourceId`, so a `Span` keeps the buffer's offsets and needs no second location type. |
| D10 | Line table built eagerly when a buffer is added | One vectorisable pass, 4 bytes per line, far cheaper than lexing. A lexer-callback table would put `astli-text` under the lexer and make `line_col` partial. |
| D11 | Node kinds are hand-authored, not Annex A's productions | 122 of 747 productions are pure aliases and 80 are `*_identifier`; the expression grammar does not survive the trip. Generating from it leaves ~660 kinds nothing builds and kills the formatter's exhaustiveness check. |
| D12 | The crate split runs from the parser end | `logos` derives on `SyntaxKind`, which holds node kinds too, so a lexer-only crate would carry them anyway. |
| D13 | The driver sizes the pool, and the libraries split a design's bodies on it | `-j` then bounds every thread a run uses, wherever the work is split. Nothing inside a file is worth splitting (the largest lexes in 5 ms), but a design's bodies are. Sessions and `SyntaxNode` are `!Send`, so workers return rendered bytes. |
| D14 | `usage` for the CLI, not `clap` | The same declarations produce completions and docs. Commands stay plain functions, so it is cheap to replace. |
| D15 | Formatter output is a function of the file's bytes | No include path, `+define+` or filelist reaches `fmt`, not even to learn macro arities; otherwise editor and CI disagree. Definitions in the file itself still count. |
| D16 | Typed views are generated from a hand-written tree grammar, `astli.ungram` | It describes the tree, not Annex A, so D11 stands. The generated code is checked in, and a test fails when it is stale. Where two children could be of one type, only position tells them apart, and those accessors are written by hand. The corpus is held to the grammar's node shapes, which catches wrong nesting that a round-trip cannot; that gate reads the grammar, not the views. Sema's lowering and the lint rules read them. The formatter does not use them: a rule must write every token once and in order, so it matches a node's children exhaustively, which proves nothing else is there, where an accessor only finds its child. |
| D17 | Each file is its own compilation unit. `check`, `lint` and `elab` read a filelist's files as one under `--single-unit`, which is never inferred nor set in a package's manifest, and is an error without a filelist | The standard requires both. Separate units need no file order and parse in parallel; one unit is what older flows expect, a defines file listed first. In one unit the order changes what the files mean, and only a filelist states it: files can be ordered by what they declare, as every such order means the same, but not by their defines, where two definitions of a macro or an `` `ifndef `` fallback make each order another design. One unit invites code that relies on its order, so a package never gets it. Only expanded mode can tell them apart. Caliptra and OpenTitan need it, whose filelists name files of macros among the sources. The files stay apart in the design, each with its own tree and HIR, rather than being joined into one: what a finding is reported in, the levels and waivers it is linted with, whether a top reaches it and the threads that check it all go by file. They share one session, so each is expanded, parsed and lowered after the one before, which about doubles the time a `check` takes on four threads: 1.3 to 2.4 s on OpenTitan. |
| D18 | Three versions: the libraries the umbrella re-exports share one, measured by their API; `astli-cli` has its own, measured by what its users see, and owns the changelog and the `vX.Y.Z` tag; `astli-package`, `astli-resolve`, `astli-lsp` and `astli-sim` each have their own and promise no API. The bare name is the umbrella | Each library exposes the types of those below it, so a break low down breaks everything above, and versions of their own would let release-plz ship that as a patch; sharing one costs an unchanged library a new number and nothing else. The command promises something else, its flags, output and files, so a library's API break is no break of it, and a fix to it needs no new library minor. The crates that serve only the driver follow what it needs, and no one else should depend on them. A `!` marks a break of the command alone, since release-plz counts every commit in the command's changelog toward its version; a library's API break is found by cargo-semver-checks. A command marked a preview, `elab`, promises nothing of what it writes, so a change to it is no break: what it prints is still finding its shape, and calling each change a break would hold that back or bump the command for nothing anyone relies on. The libraries are the point, so they get `astli`, and the binary lives in `astli-cli`. |
| D19 | An expanded tree's text is `render`'s: each token's spelling, with a space or newline added where two would paste; `Parsed::span` maps a token back to its placed `Span` | A tree over many buffers has no file to index, and rowan tokens hold only text. Text that lexes back to the same tokens can be printed as it is, which is what pickling writes. A table from offset to span costs 16 bytes a token. |
| D20 | Expansion keeps each directive that means something after preprocessing, its tokens as trivia and the macros in its operands expanded: all but conditionals, `` `define ``, `` `undef ``, `` `undefineall ``, an `` `include `` it followed, and `` `__FILE__ ``/`` `__LINE__ `` | Dropping them loses a `` `timescale `` or `` `default_nettype `` from pickled or preprocessed output. An `` `include `` not found marks where text is missing, which sema must not assume away. As trivia they reach `render` and the expanded tree, and no reader of either needs to change. |
| D21 | An encrypted envelope, `` `pragma protect begin_protected `` through `end_protected`, or VCS's `` `protected `` through `` `endprotected ``, lexes as one `ENVELOPE` token, which is trivia, raw and expanded alike. A construct still open at the end of the file, or a conditional with no `` `endif ``, with an envelope in it, is taken to close there, unreported; a definition one stands in or closes is `encrypted` in the HIR, and lint's unused and undriven rules leave it alone. `Summary::encrypted` flags the file, and `reachable` keeps it and what it needs whatever the tops | Ciphertext is neither code nor macros, and has to be written back byte for byte, which trivia is; lexed, it may hold what reads as a directive, a quote or a comment, so the lexer takes it before any of those can start. Decrypted, an envelope is replaced by plaintext that may hold anything, and vendors encrypt a file's body through its `endmodule` and include guard: an error there would be on every such file, and the module's header still declares its ports. What it declares, reads and drives is hidden, so the file is kept, as bender keeps one by default, and its signals are not judged. |
| D22 | The fallback is raw mode's: there it keeps what only expansion could parse, a conditional that splits a construct or a macro standing for syntax, and what no compiler would take either. In expanded mode a construct the grammar cannot read is an error, `not-parsed`, at its first token | A raw file is every configuration at once, and the formatter must take each file a compiler takes in one of them ([D3](#4-decisions)). An expanded stream is what a compiler reads, so there the grammar may reject only what a compiler rejects. |
| D23 | Below the HIR a design has two levels, each built from the one above, a body at a time, in parallel, and kept by no one but its reader. The **typed body** is behavioural: a body's members as built, each generate construct replaced by the blocks it builds, each expression at the type its context gives it with its conversions written out, each name resolved to the frame that declares it, and statements left as statements. The **word IR** is hardware: registers, latches and word-level operations lowered from a typed body's processes, one fixed form per construct and nothing optimised but operations on constants and a mux of equal values ([`ir.md`](ir.md)). It is exact: it computes what the RTL computes under synthesis semantics, two-state values with an undefined one for `x`, and no event schedule. A process that does not lower is one opaque node, which lists the bits the process reads and writes, names it, and says why. It is printed as plain Verilog, which is how it is held to the source, by simulating both | Every reader of a built body typed it again, astli's own and a synthesis frontend outside it alike. Hardware needs less than the language has: a queue, a delay and a class never lower, so they stay at the level that holds statements. A graph of dependencies alone would serve a crossing rule and nothing after it, and telling a synchronous reset from an enable that loads a constant already takes the process's real mux tree, which is why the graph keeps the tree and names no synchronous reset, so being exact costs a discipline, not a second lowering. An opaque node is read two ways: a lint rule takes it to depend on all it reads, and a synthesis frontend refuses it. A simulator reads both: the design from the word IR, and a testbench, with its delays and its schedule, from the typed body (D26). CIRCT splits the same way, behavioural processes above its `comb` and `seq` dialects. |
| D24 | What sema does not read, it says. An unknown still absorbs what is derived from it, and its root is a finding with its cause: a construct not modelled, a header not found, a declaration two files make, a budget spent. The libraries have no mode for it: an unknown carries its reason, and its reader decides. `check` reports each root, an error where a top builds it and a warning elsewhere, and one flag makes them all warnings; `lint` and the language server stay silent on them | Silence was chosen when sema read little of the language, and a false error cost more trust than a missed one. It reads most of it now, so what is left unknown is mostly astli's own gap, and a `check` that passes having skipped a module says something untrue. A tool that builds on astli must refuse what it cannot see, and can only if told. One root reported, not what follows from it, keeps a missing header one finding. `check`'s findings have no waiver, so a user who meets a gap needs the flag. |
| D25 | Whether code is hardware is `check`'s to say, and only of a top its project says is synthesized: `synthesis = true` in its `[top.NAME]` table ([P32](packages.md#decisions)). Such a top is read as a synthesis tool reads it, with `SYNTHESIS` defined unless its `defines` say otherwise, a define of the table as any it writes, and whatever it builds that does not lower to the word IR is an error: `not-synthesizable` where no tool builds hardware of it, `unsupported-construct` where it is astli that does not lower it. So is a variable that hardware reads and only its initial value sets, `initial-value-only`, but for a `const`. `check --synthesis` says the same of the tops `--top` names, for a run that reads no table. `check --top` lowers every top, and compares its drivers there, but no other is judged, and none is taken for hardware by where its file is | A class, a queue, a delay and an `initial` block are legal and read whole, and a testbench is made of them, so `check` says nothing of them where the project has not. Where it has, a queue is no judgement of style but a design no tool can build, which a level or a waiver would only hide. What synthesis ignores, an `initial` block, an assertion or a `$display`, is no error. An initial value that is all a bit ever holds is one, though the IR has it as the constant it is in simulation: silicon has no time zero, so the bit is undriven there and nothing in simulation shows it, and a `localparam` or an `assign` says the same soundly. A register's initial value stays a lint rule's to report, as the register is there without it and FPGA designs set one on purpose. Neither a `const`, which nothing else may set and which MemPool's and Spatz's boot ROMs are written as, nor a ROM an `initial` fills, which an FPGA design loads no other way, is an error. What is synthesized is a module in a configuration, not a module: under a testbench's table a design holds behavioural models, and under its synthesis table the macros that replace them, so the flag stands where a build's features and defines already do, and a model needs no word said of it. Every synthesis frontend defines `SYNTHESIS`, and without it a module holds simulation code none of them reads; as the table's own define, `files` writes it with the rest. Only the project knows which tops it means, as a package's `dev` files are not all of its testbenches. A synthesizable module instantiates none that is not, so all of what the top builds is judged. With `check` clean, the top's word IR holds no opaque node. |
| D26 | astli has a simulator of its own as an experiment, a preview behind `--sim astli` that no release waits for, until it shows its worth. It runs the word IR, compiled to machine code, and is two-state and cycle-based ([`sim.md`](sim.md)) | The word IR has done the hard part of a simulator, and a prototype on it started CVA6 in 0.5 s, against 17 s for Verilator, and ran 1.35 times as fast once built through C. What is left, clocks, testbenches and years of corner cases, may still not be worth it, so Verilator stays the default. |

## 5. Milestones

Milestones are independent unless one names another it needs, so several
may be open at once and they need not close in order. Open work is tracked
as a [GitHub milestone](https://github.com/fischeti/astli/milestones) with an
issue per step, which is where their state lives; this list says what each
one is for, and where the design it produced is written down.

- **M0 — Scaffolding.** *Done.* Workspace, `prek` hooks, CI.
- **M1 — Lexer.** *Done.* Gapless round-trip over the corpus, and kind
  audits, since round-trip alone proves nothing about kinds.
- **M2 — Preprocessor.** *Done.* Agrees with `slang -E` over the corpus
  ([`preprocessor.md`](preprocessor.md#the-oracle)).
- **M3 — Parser + RTL subset.** *Done.*
  ([`grammar-coverage.md`](grammar-coverage.md)).
- **M4 — Formatter v0.** *Done.* Idempotent and transparent over the
  corpus ([`formatter.md`](formatter.md)).
- **M5 — Crate APIs.** *Done.* Revisited with the formatter as their first
  caller ([`api.md`](api.md)).
- **M6 — File selection and pickling.** *Done.* `astli files` and
  `astli pickle`, the first readers of expanded mode and of names across
  files (below).
- **M7 — sv-tests.** *Done.* Scored by `scripts/sv-tests.py`.
- **M8 — Syntactic lint.** *Done.* `astli lint` over one raw file
  ([`sema.md`](sema.md)).
- **M9 — Names in a definition.** *Done.* `astli-sema`'s HIR and name
  resolution, `astli check`, and the lint rules that read a design
  ([`sema.md`](sema.md)).
- **M11 — Elaboration.** *Done*, before M10, which it does not need.
  Values, constants, types and the instance tree from `--top`; `astli elab`
  ([`sema.md`](sema.md)).
- **M10 — Discovery.** *Done.* Commands with no arguments read the package
  the current directory is in ([`packages.md`](packages.md#phases)).
- **M12 — Language server.** `astli lsp` over the package the open file is
  in, with no setup, for reading a design: diagnostics, formatting, outline,
  definition, references, hover with a macro call's expansion, and inlay
  hints, kept current as buffers change. In-buffer requests read the raw
  tree, semantic ones a snapshot of the design ([`lsp.md`](lsp.md)).
- **M13 — Package manager.** astli fetches and selects a design's
  dependencies itself, as bender does: dev sources, features and overrides,
  path and git dependencies with versions, a lockfile, a shared store, and
  generators ([`packages.md`](packages.md#phases), phases 2–4).
- **M14 — Conformance.** *Done.* What astli does not understand is an error
  rather than silence, where a compiler would reject it too: an expanded
  tree has no `VERBATIM`, sema lowers what it leaves opaque, and every
  sv-tests test is scored, elaboration included. Raw mode keeps the fallback
  where the formatter needs it.
- **M15 — Terminal output.** *Done.* One look for everything the driver
  writes to stderr ([`cli.md`](cli.md)).
- **M16 — Performance.** astli uses the machine it runs on: no walk
  quadratic in a tree's depth, no file read or lexed twice where once would
  do, no thread held idle, and no slow build script. Measured on opentitan
  and a clean workspace build, before and after each change.
- **M17 — Build and run.** `astli build`, `astli run` and `astli clean`
  with Verilator, leaving room for simulators that compile packages into
  libraries ([`build.md`](build.md)).
- **M18 — Structure.** *Done.* Each thing is modelled once and decided in
  one place: where two crates, two commands or two walks hold a copy of one
  rule, one does, and a type says what its readers would otherwise work
  out. What a command writes stays as it is unless an issue says so.
- **M19 — Valid code accepted.** What a compiler accepts, `check` accepts
  too: no false error and no fallback on legal SystemVerilog. Each issue is
  a case another tool's test suite turned up, written anew, where slang
  accepts what astli rejects and the standard agrees.
- **M20 — RTL diagnostics.** The errors and warnings other tools report on
  synthesizable RTL that astli does not: case coverage and inferred
  latches, assignment legality, ports and connections, selects and members,
  conversions and signedness, and unused and shadowed names. Each goes in
  `check` where the standard requires it, in `lint` where it is a
  judgement ([`sema.md`](sema.md)).
- **M21 — A frontend to build on.** The typed body of each frame a design
  builds, read by `check`, the built lint rules and tools outside astli
  alike, and every unknown reported at its root with its cause
  ([D23](#4-decisions), [D24](#4-decisions)). Held to today's queries over
  the corpus before any reader moves, and to a synthesis frontend reading
  it in place of what a C++ compiler writes.
- **M22 — Inferred hardware.** The word IR of each body
  ([D23](#4-decisions)), grown from a graph of opaque processes to exact
  ones a construct at a time, and clocks and resets followed through the
  hierarchy from a summary of each body, never by flattening the design.
  Then what reads them: `check` for a synthesized top
  ([D25](#4-decisions)), structural lint, and clock and reset domain crossings. Needs M21.
  Held to the source by simulating both.
- **M23 — Simulator, a preview.** The word IR compiled to machine code
  and run, for the loop of editing, building and running a test, and faster
  than Verilator on long runs too ([D26](#4-decisions),
  [`sim.md`](sim.md)). Ready when it is ready: no release waits for it.
- **M24 — Assertions.** Concurrent assertions as data beside the word IR: the
  property and its sampled values typed, lowered when asked for, with what a
  `bind` adds and the value each register is declared with. For tools that
  check properties, and for the simulator, which leaves clocked assertions
  out. Needs M21 and M22.

### M6: `astli files` and `astli pickle`

Replaces `bender-slang`, the C++ bridge behind `bender script --top` and
`bender pickle`. Its design follows what slang's metadata offered; this one
need not. astli does the selection itself rather than bender calling it per
source group: the package model reads none of bender's file model
([P14](packages.md#decisions)).

- **Expanded, not raw.** Raw mode misses a module instantiated by a macro from
  a header, which drops a needed file, and keeps every conditional branch,
  which keeps extra ones.
- **Names.** Declared: `MODULE_DECL`, `INTERFACE_DECL`, `PROGRAM_DECL`,
  `PACKAGE_DECL`, `CLASS_DECL` at the top level. Referenced: an
  instantiation's type, an import's package, the name left of `::`, the head
  of a `TYPE_REF` (interface ports, virtual interfaces, class types,
  `extends`), a `bind`'s target; a file binding at its top level is kept
  with its target's. Closing: an end label, `endmodule : top`,
  renamed with its declaration. A top-level `VERBATIM` is scanned by token
  for declarations and end labels, since a rule giving up inside a module
  leaves all of it unparsed, and any `VERBATIM` for `IDENT [#(…)] IDENT (`.
- **Problems are warnings:** an instantiation or import of a name no file
  declares, or a name declared twice that nothing uses. One declared twice
  and used, or named as a top, is an error ([P7](packages.md#decisions)). A
  file is kept or dropped whole, as in `bender`.
- **Tops are named, never inferred.** `--emit tops` lists names nothing
  references, but many of those do not compile alone, and a compiler handed
  them all reports thousands of errors.
- **Encrypted files** are kept whatever the tops, with what their plaintext
  needs ([D21](#4-decisions)). A name used inside an envelope cannot be
  renamed, so `pickle` warns when renaming with one kept.
- **Each file is its own unit** ([D17](#4-decisions)), as in slang, but where
  `--single-unit` says otherwise of a filelist.
- **No pickle crate.** An expanded tree's text is `render`'s
  ([D19](#4-decisions)), so pickling is writing tree tokens with some
  replaced: the renaming lives in `astli-index`, and the few lines that select
  and write files in the CLI. A general rewriter
  waits for a second user; an LSP rename or a lint fix edits source text by
  span, which is a different shape.
- **Only `--expand` renames**, as `bender pickle` renames only with
  `--expand-macros`. A name a macro writes has no site to rename outside the
  expansion, and in PULP code most are `pkg::` in typedef macros: `cheshire`
  has 238, which leave the design uncompilable.

## 6. Corpus and testing

`scripts/fetch-corpus.sh` fills the gitignored `corpus/`, each repo at the
commit it pins, and writes `corpus/MANIFEST` with them. Add a repo when it
answers a question (`uvm` is the macro torture test).

A repo `scripts/corpus/` holds a manifest for gets that `astli.toml` and its
`astli.lock` copied in, so that it is read as a package: its dependencies
those of its `Bender.yml`, resolved as astli resolves them and pinned where
they conflict, and what is not part of the design excluded. The `check.txt` beside them is what `astli tree` and `astli check`
print there, and `corpus_packages_resolve_and_check_as_expected` holds them
to it, so a fix or a regression in a real design shows as its diff.
`scripts/check-oracle.py --files` holds `astli files` to the files bender
builds. A pin moves on purpose, with the manifests and `check.txt` in the
same commit, since a manifest describes one commit of its repo.

It also fills the gitignored `sv-tests/`, the conformance suite
`scripts/sv-tests.py` runs astli over at the first stage each test names:
parsing, preprocessing, or elaboration through `check --top`. A test passes
when astli rejects it exactly when it should. Kept out of `corpus/` because
its tests are invalid on purpose. Its commit is pinned, not `HEAD`, so that CI
can fail on any change to which tests fail.

The commits are those `scripts/fetch-corpus.sh` pins.

- **Deduplicate by content.** The repos vendor each other; about 1 in 5 files
  is a copy.
- **A figure measured elsewhere names its commits.** The pins in
  `fetch-corpus.sh` move, and `MANIFEST` with them.
- **Oracles:** round-trip, idempotency, `slang` differential, and random
  input. `astli-fuzz` makes it, most of it real files with a few tokens or
  comments changed, and holds the tree's text to the input, a second format to
  the first, the formatter to refusing no file the parser read whole, and all
  of them, `check` and `lint` too, to not panicking. Its tests run the same
  inputs each time, and the `Fuzz` workflow new ones for an hour every night.
- **Trees are held to `astli.ungram`.** Every node's children must be the
  nodes its rule names, in order; tokens are not checked. The cases must
  match exactly, and the corpus has a ratchet.
- **Cases are data.** `tests/data/**/*.sv`, each with the reason it exists as
  a comment, snapshotted beside it: as a `.tree` in `astli-parse`, as the
  formatted `.out` in `astli-fmt`. `UPDATE_EXPECT=1` rewrites the snapshots,
  and the diff is the review.
- **Tests are named for what they need.** A plain `cargo nextest run
  --workspace` skips those that read the corpus, `corpus_*`, fetch from a
  real host, `network_*`, or build with Verilator, `verilator_*`; `-P corpus`,
  `-P network` and `-P verilator` run each kind alone, and `-P all`
  everything (`.config/nextest.toml`).
- **Always pass `--workspace`.** `default-members` is the driver, so without
  it cargo tests only that crate, and doesn't say so.
- **CI runs every profile, each in a job of its own, Verilator's spread over
  several machines, and the doctests, which nextest does not run; no hook
  runs tests.** The plain run takes seconds, so adding it to pre-push costs
  almost nothing when it is wanted.
- **Performance is measured on real designs, whole runs.**
  `scripts/codspeed/main.yml` lists `astli` commands over designs of
  `rtl-bench`, and CodSpeed runs them in CPU simulation on every push to
  `main`. Simulation counts each run's work on one thread, the same on
  every runner, so a change that does more work shows however small; it
  cannot show how work spreads over threads. It is some 240 times slower
  than a run, and the whole list takes 20 minutes, so a pull request runs
  the few of it `pr.yml` beside it lists. `scripts/bench.py` runs either
  list on every core with hyperfine, which is where a change to
  parallelism is measured, against the binary before it. A benchmark of
  one stage over a small file was passed over: the costs worth guarding
  are those of a design, its many files, its headers and its elaboration
  from a top.

## 7. Resuming after a gap

Read this file, then the open milestones' issues, then `git log --oneline docs/`
(the history shows what was reconsidered), then
[`grammar-coverage.md`](grammar-coverage.md) and
[`limitations.md`](limitations.md). `cargo doc --open --workspace` has a doc
comment on every module.

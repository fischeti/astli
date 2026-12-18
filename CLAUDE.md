# astli

SystemVerilog language tooling in Rust. Exploratory; the first product is a
formatter.

## Where things are

- [`docs/plan.md`](docs/plan.md) — objectives, architecture, decisions,
  milestones. Read this before doing design work.
- GitHub issues — the working queue. A milestone is a theme, an issue per
  step, and several may be open at once: `gh issue list --milestone
  "<title>"`. An `area: …` label names the crate or command an issue is about,
  across milestones, and `perf` one about time or memory: `gh issue list
  --label "area: sema"`. A design that lands in steps is a parent issue with
  sub-issues, and an order the steps must keep is a "blocked by" dependency.
  A new issue gets its area label when it is filed.
- [`docs/api.md`](docs/api.md) — the shape of the public API, and why. Read
  this before changing what a crate exposes.
- [`docs/preprocessor.md`](docs/preprocessor.md) — the directive and macro
  design.
- [`docs/formatter.md`](docs/formatter.md) — the style the formatter produces,
  and the printer behind it.
- [`docs/sema.md`](docs/sema.md) — semantic analysis, and the lint and
  check built on it.
- [`docs/packages.md`](docs/packages.md) — discovering a design without a
  filelist, and the package model it grows into.
- [`docs/build.md`](docs/build.md) — `build` and `run`: driving a simulator,
  what is cached where, and profiles.
- [`docs/cli.md`](docs/cli.md) — what the driver writes to the terminal
  besides its results: problems, status, progress, colour.
- [`docs/lsp.md`](docs/lsp.md) — the language server: what each request
  reads, and how it stays current as buffers change.
- [`docs/grammar-coverage.md`](docs/grammar-coverage.md) — what the parser
  handles so far.
- [`docs/limitations.md`](docs/limitations.md) — deliberate gaps and shortcuts,
  and what would justify closing each one. Add to it rather than leaving a
  `TODO` in the code.
- The crates, bottom up. `astli-text` — spans, the file store, reading a
  file. `astli-diag` — rendering a diagnostic, with the macro and include
  chain that explains it. `astli-syntax` — `SyntaxKind`, the lexer, the
  `rowan` tree types, and `ast`, the typed views generated from `astli.ungram`.
  `astli-preproc` — directives, macros, includes. `astli-parse` — the
  grammar. `astli-fmt` — the formatter. `astli-index` — the top-level names
  files declare and use, and which files a design needs. `astli-sema` — the
  HIR a tree lowers to, and what it means. `astli-lint` — lint rules over one
  file's tree, or a file of an elaborated design. `astli-package` — finding
  a package's root and reading its `astli.toml`. `astli-resolve` — fetching
  dependencies into the shared cache, and choosing their versions.
  `astli-lsp` — the language server's loop behind `astli lsp`: the protocol,
  the client's buffers, positions. `astli` — the umbrella, re-exporting each
  library crate as a module but `astli-package`, `astli-resolve` and
  `astli-lsp`, which serve the driver and promise others no API.
  `astli-cli` — the driver, a binary named `astli`, one subcommand per
  stage. `astli-wasm` — the stages behind `wasm-bindgen`, the
  module the explorer page loads; never published, and CI runs it in Node
  through `tests/node.mjs`. A change to what a stage returns updates
  `site/explorer/src/astli.ts`, which types it for the page. `astli-testing` — what the tests and examples share: the corpus
  walker, the snapshot loop, a temporary directory. A dev-dependency only,
  never published.
- `scripts/fetch-corpus.sh` — populates the gitignored `corpus/` and
  `sv-tests/`, at the commits it pins, and `eda-benchmarks/`, PULP's EDA
  benchmark designs, and `rtl-bench/`, craft-eda's, each at the release it
  pins, and copies in the `astli.toml`
  and `astli.lock` `scripts/corpus/` holds for a repo, beside the
  `check.txt` the `corpus_packages` test holds it to;
  `scripts/eda-benchmarks/check.txt` and `scripts/rtl-bench/check.txt` are
  what the `corpus_benchmarks` tests hold each benchmark variant to. `scripts/sv-tests.py` scores astli against
  `sv-tests/`.
  `scripts/consts-oracle.py` holds a repository's or a filelist's constant
  values to `slang`'s, through `pyslang`, `scripts/tree-oracle.py` its
  instance trees, and `scripts/check-oracle.py` what `check` reports on a
  real `bender` build, or with `--files` what `files` selects.
  `scripts/check-mutants.py` scores `check` on the benchmarks with
  realistic mistakes injected, against what `slang` rejects.
  `scripts/lsp-rebuild.py` times `astli lsp` loading a design, and loading
  it again after an edit to a unit and to a header, and what it keeps
  resident.
- `scripts/codspeed/` — the performance benchmarks, whole `astli` runs over
  the EDA benchmark designs: `main.yml`, which CodSpeed measures on every
  push to `main`, and `pr.yml`, the few of them it measures on a pull
  request; `scripts/bench.py` runs either here with hyperfine.
- `site/` — the user documentation on GitHub Pages, a Zensical project;
  `scripts/site.sh` builds it, generating the command and lint rule
  references from the CLI. `site/explorer/` is the explorer page, a
  TypeScript project on CodeMirror that loads `astli-wasm`;
  `scripts/explorer.sh` builds both into `site/content/explore/`, which
  the site serves at `/explore/`.
- `plugin/` — the Claude Code plugin, a skill telling an agent how to use the
  CLI, listed by the marketplace in `.claude-plugin/`. Its version is the
  command's, written by the release-pr workflow, so users get a new skill
  with each release. A change to a command or flag the skill names updates
  `plugin/skills/astli/` in the same PR, as it would the site.
- `editors/zed/` — a Zed extension that starts `astli lsp`, installed as a
  dev extension. A crate of its own, outside the workspace, which Zed builds
  to WebAssembly.
- `editors/vscode/` — the VS Code extension, a TypeScript client for `astli
  lsp` with the SystemVerilog and Verilog grammars it needs, since VS Code
  has none. The release packages it once per platform with that platform's
  binary, and publishes it to the Marketplace and Open VSX at the command's
  version, which the release-pr workflow writes.

Under `reference/`, gitignored:

- `1800-2023.pdf` — the specification. **Never commit or redistribute it.**
  `1800-2023.txt` is its text, and `1800-2023-annex-a.txt` its formal syntax
  alone (`pdftotext -layout`, page headers stripped): check a grammar rule
  against Annex A rather than memory, and search the full text for the rest.
- `lowrisc-verilog-style.md` — the style the formatter targets, from
  `VerilogCodingStyle.md` in `github.com/lowRISC/style-guides`.
- `slang/` — the C++ state of the art. Consult it when a design question has a
  non-obvious answer; don't transliterate it, and don't carry over its type
  names.

**Nothing under `reference/` may be named in committed code**, in comments or
otherwise. It is gitignored, so to anyone reading the crate those names point
at nothing. Give the reason instead of the citation — "SystemVerilog reuses its
punctuation" rather than "slang does it this way". The `docs/` files are the
exception: prior art belongs in a design document.

## Conventions

- Issues hold work that is planned or in progress; `docs/` holds what is true
  now, and why. Progress is never committed, and the docs a change touches
  are the ones its code makes stale. An idea worth keeping that no milestone
  plans is an issue without one.
- Work lands on `main` through a pull request from its own branch, never a
  push. The description says `Closes #N` for each issue the PR finishes, so
  merging closes it, and `Refs #N` for one it only advances. PRs are
  rebase-merged, so each commit lands as it is: fold a fixup into the commit
  it fixes rather than stacking one that undoes it.
- Published on crates.io at 0.x, versioned three ways (D18 in
  `docs/plan.md`): the libraries the umbrella re-exports share one version,
  measured by their API; `astli-cli` has its own, measured by what its users
  see; `astli-package`, `astli-resolve` and `astli-lsp` each have their own
  and promise no API. A breaking change is fine, and goes in the next minor
  version. Do not add deprecation shims, compatibility aliases, or migration
  paths.
- A `!` (`feat(fmt)!:` and so on) marks a break of the command: a flag or
  output that changes, a manifest or lock that no longer reads, a lint rule
  renamed. It bumps the command's minor version, wherever in the workspace
  the commit lands. A library's API break takes no `!`: release-plz finds it
  with cargo-semver-checks and bumps the libraries alone, and raising their
  version in the release PR covers a break the check misses.
- A commit that changes what `astli fmt` writes for input it already formatted
  is breaking for the command, since it fails `astli fmt --check` in CI after
  an upgrade. A fix is not, if the old output was wrong: not transparent, not
  idempotent, or no longer parsing.
- Breaking is measured against the last release, not the last commit: a
  change to something no release has shipped yet is a plain `feat:` or
  `fix:`, since no user can depend on it.
- A command marked a preview promises nothing of what it writes, so a
  change to its output is a plain `feat:` or `fix:` too. `elab` is one: its
  help says so, and each run says so in a note.
- A fix's test is a case in a snapshot directory, or a row or a run in an
  existing test, not a new `#[test]`: the harness already checks what a
  bespoke test would (a tree, transparency, idempotence). A new `#[test]`
  is for behaviour no test reaches yet.
- Comments: be concise, and explain why rather than what. A comment has to make
  sense to someone who never saw the session that produced it — no answers to
  questions I asked, no "as discussed", no narrating what changed.

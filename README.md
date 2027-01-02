<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/fischeti/astli/main/site/content/assets/wordmark-dark.svg">
    <img alt="astli" src="https://raw.githubusercontent.com/fischeti/astli/main/site/content/assets/wordmark-light.svg" width="280">
  </picture>
</p>

<p align="center">
  <strong>The SystemVerilog toolchain in one binary.</strong><br>
  Format, lint, check, build and test your designs, and manage their dependencies, without a filelist.
</p>

<p align="center">
  <a href="https://crates.io/crates/astli-cli"><img alt="crates.io" src="https://img.shields.io/crates/v/astli-cli?label=crates.io"></a>
  <a href="https://github.com/fischeti/astli/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/fischeti/astli/ci.yml?branch=main&label=CI"></a>
  <a href="https://marketplace.visualstudio.com/items?itemName=fischeti.astli"><img alt="VS Code Marketplace" src="https://img.shields.io/badge/VS%20Code-Marketplace-007acc"></a>
  <a href="https://pypi.org/project/astli/"><img alt="PyPI" src="https://img.shields.io/pypi/v/astli?label=PyPI"></a>
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue"></a>
</p>

<p align="center">
  <a href="https://astli.dev/explore/"><strong>Try it in your browser</strong></a> ·
  <a href="https://astli.dev/">Documentation</a> ·
  <a href="https://astli.dev/getting-started/">Install</a> ·
  <a href="https://astli.dev/bender/">Coming from Bender</a> ·
  <a href="https://astli.dev/editors/">Editors</a> ·
  <a href="https://github.com/fischeti/astli/releases">Releases</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/fischeti/astli/main/site/content/assets/demo-dark.gif">
  <img alt="astli formatting, linting, checking and testing a SystemVerilog counter in a shell, beside Neovim showing what astli lsp reports" src="https://raw.githubusercontent.com/fischeti/astli/main/site/content/assets/demo-light.gif">
</picture>

A modern SystemVerilog toolchain in a single binary, written in pure Rust. Much like `cargo` does for Rust, `astli` formats, lints, checks, builds and tests your designs and manages their dependencies, finding your project's files on its own instead of asking for a filelist. `astli lsp` brings the same analysis to your editor.

> [!TIP]
> **Try it without installing anything.** The [explorer](https://astli.dev/explore/) runs astli in your browser, compiled to WebAssembly. Paste a few files, or start from its example, and see every stage side by side: the tokens, the preprocessed text and the syntax tree, the formatted file, what lint and check find, and the elaborated instance tree with its parameter values. Your code never leaves the browser, and a share link holds the files themselves.

```sh
astli fmt          # Format every file in the package (lowRISC style)
astli lint         # Catch common bugs and style issues (using Verible-compatible rule names)
astli check        # Verify undeclared names, port mismatches, and multi-driver conflicts
astli elab         # Inspect the elaborated instance hierarchy for a top-level module
astli diff HEAD~1  # Show what a change does to the hardware, rather than to the text
astli files        # Generate a trimmed, topologically ordered filelist for a top module
astli pickle       # Flatten an entire design into a single self-contained source file
astli run          # Build a testbench with Verilator and run it
astli test         # Build and run every testbench the package marks, in parallel
astli add URL      # Add a git dependency at its latest release
astli update       # Resolve dependencies and pin them in astli.lock
astli fetch        # Download dependencies into a shared local cache
astli lsp          # Run the language server for your editor
```

An `astli` package is simply a directory containing an `astli.toml` manifest. Instead of forcing you to maintain exhaustive lists of source files, `astli` automatically discovers your sources by convention and uses `astli.toml` to manage package settings, features, and dependencies.

> [!TIP]
> **Migrating from Bender?**
> If your project already has a `Bender.yml`, `astli` will automatically read its dependencies whenever none are explicitly defined in `astli.toml`. See the [Coming from Bender guide](https://astli.dev/bender/) for a smooth transition.

Comprehensive CLI documentation is available on the [documentation site](https://astli.dev/), and library APIs are documented on [docs.rs](https://docs.rs/astli).

---

## Why astli?

SystemVerilog workflows have traditionally relied on an assortment of disjoint utilities. A formatter, a linter, a synthesis tool, and a dependency manager often each bundle their own distinct parser, their own dialect quirks, and their own configuration files. As a result, developers are forced to repeatedly describe the same design across filelists, macro defines, and include search paths—and the tools often disagree on how that design should be interpreted.

Rust solved this fragmentation for its ecosystem with `cargo`: one tool, one package model, and one shared compiler frontend. `astli` brings that same experience to SystemVerilog:

- **A single shared frontend**: One preprocessor and one lossless concrete syntax tree (CST) power every stage—formatting, linting, semantic checking, and dependency resolution all share the exact same view of your code.
- **Pure Rust data structures**: While [slang](https://github.com/MikePopoloski/slang) is a phenomenal C++ reference frontend, integrating with it from Rust requires complex FFI bindings, opaque pointers, and hefty C++ toolchain dependencies. `astli` is 100% Rust: syntax nodes are native Rust types that can be walked, transformed, and emitted back to text with comments and formatting perfectly preserved.
- **Zero-configuration discovery**: Run `astli` inside a repository and it discovers your packages and source files on its own.
- **The same answers in the editor**: The language server reads the package exactly as `astli check` does, so what your editor flags is what CI fails on.

---

## Feature Comparison

Each of these tools excels in specific areas, and several remain mature industry standards. `astli` unifies their core workflows under a single parser and package manifest.

| Feature | astli | [slang](https://github.com/MikePopoloski/slang) | [verible](https://github.com/chipsalliance/verible) | [bender](https://github.com/pulp-platform/bender) | [sv-parser](https://github.com/dalance/sv-parser) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Written in Rust** | ✅ | ❌ | ❌ | ✅ | ✅ |
| **Lossless syntax tree** | ✅ | ✅ | ✅ | ❌ | ✅ |
| **Preprocessor** | ✅ | ✅ | ◐ | ❌ | ✅ |
| **Full language coverage** | ◐ | ✅ | ◐ | ❌ | ✅ |
| **Code formatter** | ✅ | ❌ | ✅ | ❌ | ❌ |
| **Linter** | ✅ | ◐ | ✅ | ❌ | ❌ |
| **Name resolution & elaboration** | ✅ | ✅ | ❌ | ❌ | ❌ |
| **Filelist-free design discovery** | ✅ | ❌ | ❌ | ❌ | ❌ |
| **Fetches & locks dependencies** | ✅ | ❌ | ❌ | ✅ | ❌ |
| **Language server (LSP)** | ✅ | ◐ | ✅ | ❌ | ❌ |

*(Legend: ✅ Full support, ◐ Partial support, ❌ Not supported)*

> [!NOTE]
> `astli`'s parser covers modern SystemVerilog, and keeps what it does not recognize as written. `astli check` does not read every construct the parser does, such as a `specify` block, and reports each one it leaves out. For detailed grammar status, see [`docs/grammar-coverage.md`](https://github.com/fischeti/astli/blob/main/docs/grammar-coverage.md).

---

## Scope & Roadmap

`astli` handles the end-to-end path from raw source code to a verified, elaborated design:

- Preprocessing with macro expansion and conditional compilation
- Lossless parsing into a Rowan-based syntax tree
- Cross-file name resolution, constant evaluation, and type checking
- Module elaboration and multi-driver checking
- Dependency resolution, caching, and lockfiles
- Building and testing with Verilator, from the files each top needs
- A language server over the same semantic model

`astli` is an analysis, verification, and tooling platform; it is **not** a synthesis tool, nor does it aim to be one. `astli build`, `run` and `test` hand the design to Verilator, or with `--sim astli` to a simulator of `astli`'s own, which is a preview.

> [!IMPORTANT]
> `astli` is currently pre-1.0. While active development is thoroughly validated against large real-world open-source designs via [`scripts/fetch-corpus.sh`](https://github.com/fischeti/astli/blob/main/scripts/fetch-corpus.sh), command flags and library APIs may evolve before stabilization. `astli elab`, `astli lsp` and `--sim astli` are previews, whose output may change in any release.

---

## Installation

Precompiled binaries are available for Linux (x86_64, aarch64), macOS (Apple Silicon), and Windows.

### Installer

```sh
# Linux and macOS
curl -LsSf https://astli.dev/install.sh | sh
```

```powershell
# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -c "irm https://astli.dev/install.ps1 | iex"
```

### Python Package (`uv` or `pip`)

```sh
# Install with uv (recommended)
uv tool install astli

# Or with pip / pipx
pip install astli
pipx install astli
```

### Cargo (`binstall` or build from source)

```sh
# Prebuilt binary via cargo-binstall
cargo binstall astli-cli

# Or compile from source
cargo install astli-cli
```

For more options, check the [Getting Started Guide](https://astli.dev/getting-started/).

---

## Editors

`astli lsp` reports what `astli lint` and `astli check` find as you type, formats under the package's `[fmt]`, and offers go to definition, find references, hover with elaborated types and parameter values, and inlay hints for positional connections.

- **VS Code**: install [astli](https://marketplace.visualstudio.com/items?itemName=fischeti.astli) from the Marketplace, or from [Open VSX](https://open-vsx.org/extension/fischeti/astli) for VSCodium and Cursor. It bundles the `astli` binary.
- **Zed, Neovim and Emacs**: see the [Editors guide](https://astli.dev/editors/) for the configuration each needs.
- **Claude Code**: the astli plugin teaches the agent the CLI and starts the language server, so it sees the problems after each edit:
  ```sh
  /plugin marketplace add fischeti/astli
  /plugin install astli@astli
  ```

---

## Using astli as a Library

All underlying crates are published on [crates.io](https://crates.io/crates/astli) under the umbrella `astli` crate:

```sh
cargo add astli
```

```rust
use astli::parse::SyntaxTree;
use astli::syntax::ast::{AstNode, ModuleDecl};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Read and parse a SystemVerilog source file
    let tree = SyntaxTree::read("top.sv")?;

    // Traverse the syntax tree and inspect module declarations
    for module in tree.root().descendants().filter_map(ModuleDecl::cast) {
        if let Some(name) = module.name() {
            println!("Found module: {}", name.text());
        }
    }

    // Format the tree according to lowRISC style conventions
    let formatted = astli::fmt::format(&tree, &Default::default())?;
    print!("{formatted}");

    Ok(())
}
```

`astli` re-exports its constituent crates (`astli-syntax`, `astli-parse`, `astli-fmt`, etc.) as modules. You can also depend on individual crates directly if you only need specific functionality. See [`docs/api.md`](https://github.com/fischeti/astli/blob/main/docs/api.md) for architectural details.

---

## Development & Contributing

Because `astli-cli` is the workspace's default root member, you can run the CLI directly without passing `-p`:

```sh
cargo run -- check --top soc_top
```

> [!TIP]
> Because of the default CLI member, cargo commands targeting the entire workspace require the `--workspace` flag:
> ```sh
> cargo nextest run --workspace
> ```
> By default, this runs unit and quick integration tests. To run the full validation suite over external open-source corpora (fetched via `scripts/fetch-corpus.sh`), run:
> ```sh
> cargo nextest run --workspace --release -P corpus
> ```
> Or run all tests with `-P all`.
>
> Git pre-commit hooks can be installed with [`prek`](https://github.com/j178/prek):
> ```sh
> prek install
> ```

<details>
<summary><strong>Inspecting intermediate compiler stages</strong></summary>

The CLI exposes hidden subcommands for developers to inspect the output of individual compilation stages:

```sh
# Inspect lexer token stream
cargo run -- lex top.sv

# Inspect preprocessor output
cargo run -- preprocess top.sv -I include --emit text

# Inspect parser syntax tree
cargo run -- parse top.sv --quiet
```
</details>

<details>
<summary><strong>Workspace Crate Structure</strong></summary>

| Path | Description |
| :--- | :--- |
| `crates/astli-text` | Source file storage, line indexing, and source span abstractions |
| `crates/astli-diag` | Diagnostic formatting with macro expansion and include traceback |
| `crates/astli-syntax` | Lexer definitions, `SyntaxKind`, Rowan concrete syntax trees, and the typed AST views |
| `crates/astli-preproc` | Preprocessor directives, macro expansions, and include resolution |
| `crates/astli-parse` | Parser implementation |
| `crates/astli-fmt` | Code formatter conforming to the lowRISC style guide |
| `crates/astli-index` | Fast indexing of symbols declared and referenced across files |
| `crates/astli-sema` | High-level Intermediate Representation (HIR), typing, and elaboration |
| `crates/astli-ir` | The hardware each module of an elaborated design describes, as a graph |
| `crates/astli-sim` | A simulator on that graph, behind `--sim astli`, a preview |
| `crates/astli-lint` | Syntactic and semantic lint rules |
| `crates/astli-package` | Package discovery and `astli.toml` manifest parser |
| `crates/astli-resolve` | Dependency resolution, version solver, and lockfile generation |
| `crates/astli-lsp` | The language server's loop, behind `astli lsp` |
| `crates/astli` | Top-level library re-exporting the library crates |
| `crates/astli-cli` | The main command-line executable (`astli`) |
| `crates/astli-wasm` | The stages as a WebAssembly module, for the explorer page (never published) |
| `crates/astli-fuzz` | Random input for the parser, the formatter, `check` and `lint` (never published) |
| `crates/astli-testing` | Test helpers the crates share: the corpus walker and the snapshot loop (never published) |
| `editors/vscode` | The VS Code extension, bundling the binary |
| `editors/zed` | The Zed extension, which starts `astli lsp` |
| `plugin/` | The Claude Code plugin and its Agent Skill |
| `docs/` | Internal architecture and planning documents |
| `site/` | Documentation website, generated via `scripts/site.sh` |
| `site/explorer` | The explorer page, which runs `astli-wasm` in the browser, built by `scripts/explorer.sh` |
</details>

Before designing a change, read [`docs/principles.md`](https://github.com/fischeti/astli/blob/main/docs/principles.md). For more in-depth architectural notes, see [`docs/plan.md`](https://github.com/fischeti/astli/blob/main/docs/plan.md).

---

## Acknowledgements

- [slang](https://github.com/MikePopoloski/slang) by Mike Popoloski: The gold standard for SystemVerilog language compliance. `astli`'s preprocessor and parser behavior is validated directly against slang test suites.
- [rust-analyzer](https://github.com/rust-lang/rust-analyzer): Pioneered modern IDE-grade compiler design with Rowan lossless trees, event-based parsing, and ungrammar.
- [rowan](https://github.com/rust-analyzer/rowan), [logos](https://github.com/maciejhirsz/logos), and [ungrammar](https://github.com/rust-analyzer/ungrammar): The foundational libraries powering `astli`'s parsing engine.
- [Cargo](https://github.com/rust-lang/cargo) and [uv](https://github.com/astral-sh/uv): The models for `astli`'s package manager, from the manifest and lockfile to the shared cache and version resolution.
- [lowRISC Style Guides](https://github.com/lowRISC/style-guides): The basis for `astli`'s automated code formatter and style rules.
- The open-source silicon community, whose diverse real-world designs form our integration test suite.

---

## License

Licensed under either the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE) at your option. Unless explicitly stated otherwise, any contribution intentionally submitted for inclusion shall be dual-licensed as above without additional terms or conditions.

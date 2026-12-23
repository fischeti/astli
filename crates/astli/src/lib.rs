//! SystemVerilog language tooling, built on one lossless syntax tree.
//!
//! Each module is one of the `astli-*` crates, re-exported whole, so that one
//! dependency brings the lot at versions that go together. Each has a guide
//! of its own in its crate docs.
//!
//! # A tour
//!
//! Parse a file, walk the tree, report what is wrong with it, and format it:
//!
//! ```
//! use astli::diag::{Sources, Style, resolve_all, write};
//! use astli::parse::SyntaxTree;
//! use astli::syntax::ast::{AstNode, ModuleDecl};
//!
//! let source = "module top(input logic clk);\nendmodule\nmodule sub;\n";
//! let tree = SyntaxTree::parse("top.sv", source.to_string());
//! // Or `SyntaxTree::read("top.sv")?`.
//!
//! // The typed views name each construct's parts.
//! let names: Vec<_> = tree
//!     .root()
//!     .descendants()
//!     .filter_map(ModuleDecl::cast)
//!     .filter_map(|module| module.name())
//!     .map(|name| name.text().to_string())
//!     .collect();
//! assert_eq!(names, ["top"]);
//!
//! // `sub` is never closed: the parser says so, and keeps its text.
//! assert_eq!(tree.diagnostics().len(), 1);
//! let mut sources = Sources::new(tree.origins());
//! for diagnostic in resolve_all(tree.origins(), tree.diagnostics()) {
//!     write(&mut std::io::stderr(), &mut sources, &diagnostic, Style::plain()).unwrap();
//! }
//! assert_eq!(tree.root().text(), source);
//!
//! let formatted = astli::fmt::format(&tree, &Default::default()).unwrap();
//! assert!(formatted.starts_with("module top (\n  input logic clk\n);\n"));
//! ```
//!
//! # Which module
//!
//! Bottom up, each built on the ones before it:
//!
//! | Module | For |
//! | --- | --- |
//! | [`text`] | Spans, the file store, and where a span came from through macros and includes. |
//! | [`diag`] | Rendering a diagnostic, with the macro calls and includes that explain it. |
//! | [`syntax`] | [`SyntaxKind`](syntax::SyntaxKind), the lexer, the tree types, and the typed views in [`syntax::ast`]. |
//! | [`preproc`] | Directives, macros, includes: expanding a file as a compiler would, or finding them in it as written. |
//! | [`parse`] | The grammar, and [`parse::SyntaxTree`] for one file. |
//! | [`fmt`] | The formatter. |
//! | [`index`] | The modules, packages and classes files declare and use, and which files a design needs. |
//! | [`sema`] | What a tree means: its declarations, statements and expressions lowered to a HIR, names resolved across files, and a design elaborated from its tops. |
//! | [`ir`] | The hardware each module of an elaborated design describes, as a graph of words: its ports, signals, instances and what drives each. |
//! | [`lint`] | Lint rules over one file's tree, a file of an elaborated design, and what its tops build. |
//!
//! Most tools start at [`parse::SyntaxTree`]. One that needs a file expanded,
//! a build's include directories and `+define+`s, or several files in one
//! store starts at [`preproc::Session`] instead, and parses against it with
//! [`parse::parse()`].
//!
//! # Scope
//!
//! `astli` lexes, preprocesses, parses, resolves names, and elaborates a
//! design from its tops ([`sema`]); it does not simulate or synthesise. A
//! tree is of the file as written, with macro calls, directives and every
//! branch of an `` `ifdef `` in it, or of what a compiler reads, with macros
//! expanded, includes followed and one branch taken
//! ([`parse::parse_expanded`]). In a tree of the file as written, a
//! construct the grammar cannot read is kept as its tokens, so nothing is
//! ever lost.

#[doc(inline)]
pub use astli_diag as diag;
#[doc(inline)]
pub use astli_fmt as fmt;
#[doc(inline)]
pub use astli_index as index;
#[doc(inline)]
pub use astli_ir as ir;
#[doc(inline)]
pub use astli_lint as lint;
#[doc(inline)]
pub use astli_parse as parse;
#[doc(inline)]
pub use astli_preproc as preproc;
#[doc(inline)]
pub use astli_sema as sema;
#[doc(inline)]
pub use astli_syntax as syntax;
#[doc(inline)]
pub use astli_text as text;

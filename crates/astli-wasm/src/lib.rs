//! The libraries' stages for the explorer page, behind `wasm-bindgen`.
//!
//! Each function takes the page's files, as JSON, a list of `{"path",
//! "text"}`, and returns JSON: what the stage made of them, and its
//! `diagnostics`. A file's stage, [`tokens`] to [`lint`](lint_file), takes
//! the path of the file to start from too; a design's, [`check`] and
//! [`elab`], the top to elaborate from, or none. Every offset counts UTF-16
//! code units, as JavaScript indexes a string, into the file a place
//! names, or for a stage's output, into that output. An `` `include ``
//! finds the file whose path ends in the name it gives, as the command
//! finds a header no include directory holds.
//!
//! A function fails, throwing an `Error`, only for input that is not files:
//! JSON of another shape, or a path none of them has. A file that does not
//! parse is data, as the command reports it.
//!
//! A panic, which is a bug, traps: the call throws a `RuntimeError`, and
//! [`panic_message`] says what panicked. The module's state is not to be
//! trusted after it, so the page instantiates it again.

mod design;
mod position;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use astli_fmt::{Options, format};
use astli_lint::{Config, Waivers, lint};
use astli_parse::SyntaxTree;
use astli_preproc::{Build, Session, spaced};
use astli_syntax::{SyntaxElement, SyntaxNode};
use rowan::NodeOrToken;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use position::{Found, Place, Places, Utf16, diagnostics};

/// The tokens the lexer reads, trivia included. The lexer reports nothing:
/// a token it could not read is a `LEX_ERROR`.
#[wasm_bindgen]
pub fn tokens(files: &str, file: &str) -> Result<String, JsError> {
    exported(Stage::Tokens, files, file, "")
}

/// The text a compiler reads: macros substituted, `` `include `` followed,
/// conditionals decided.
#[wasm_bindgen]
pub fn preprocess(files: &str, file: &str) -> Result<String, JsError> {
    exported(Stage::Preprocess, files, file, "")
}

/// The syntax tree of the file as written, as the formatter and the lint
/// rules read it.
#[wasm_bindgen]
pub fn tree(files: &str, file: &str) -> Result<String, JsError> {
    exported(Stage::Tree, files, file, "")
}

/// The file as `astli fmt` writes it with no `astli.toml`, or why it was
/// not formatted.
#[wasm_bindgen(js_name = format)]
pub fn format_file(files: &str, file: &str) -> Result<String, JsError> {
    exported(Stage::Format, files, file, "")
}

/// What `astli lint` finds in the file with no `astli.toml`, at the rules'
/// default levels: those that read its tree, and for a unit those that
/// read the design the files make, from `top` if it names one, as `--top`
/// does.
#[wasm_bindgen(js_name = lint)]
pub fn lint_file(files: &str, file: &str, top: &str) -> Result<String, JsError> {
    exported(Stage::Lint, files, file, top)
}

/// What `astli check` finds in the design the files make, the top the
/// design is elaborated from if `top` names one, as `--top` does.
#[wasm_bindgen]
pub fn check(files: &str, top: &str) -> Result<String, JsError> {
    exported(Stage::Check, files, "", top)
}

/// The instance tree `astli elab` prints from `top`, or from the first of
/// the design's candidate tops if `top` is empty.
#[wasm_bindgen]
pub fn elab(files: &str, top: &str) -> Result<String, JsError> {
    exported(Stage::Elab, files, "", top)
}

/// What the last panic said, once: a call that panicked throws a
/// `RuntimeError` that cannot carry it.
#[wasm_bindgen]
pub fn panic_message() -> Option<String> {
    PANIC.lock().ok()?.take()
}

static PANIC: Mutex<Option<String>> = Mutex::new(None);

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        if let Ok(mut held) = PANIC.lock() {
            *held = Some(info.to_string());
        }
    }));
}

/// Each function the module exports.
#[derive(Clone, Copy, Debug)]
pub enum Stage {
    Tokens,
    Preprocess,
    Tree,
    Format,
    Lint,
    Check,
    Elab,
}

/// What `stage` makes of `files`, as the function exporting it returns it,
/// or why the input is not files: from `file` for a stage that reads one,
/// and from `top` for one that elaborates the design, empty for none. The
/// exported functions are this, and it is here so that a native test can
/// call it: a `JsError` exists only in a JavaScript host.
pub fn call(stage: Stage, files: &str, file: &str, top: &str) -> Result<String, String> {
    let files = Files::read(files)?;
    let json = match stage {
        Stage::Check => serde_json::to_string(&design::checked(&files, top)),
        Stage::Elab => serde_json::to_string(&design::elaborated(&files, top)),
        _ => {
            let input = Input::open(files, file)?;
            match stage {
                Stage::Tokens => serde_json::to_string(&lexed(&input)),
                Stage::Preprocess => serde_json::to_string(&expanded(&input)),
                Stage::Tree => serde_json::to_string(&parsed(&input)),
                Stage::Format => serde_json::to_string(&formatted(&input)),
                Stage::Lint => serde_json::to_string(&linted(&input, top)),
                Stage::Check | Stage::Elab => unreachable!("a design's stage takes no file"),
            }
        }
    };
    Ok(json.expect("what a stage returns is JSON"))
}

fn exported(stage: Stage, files: &str, file: &str, top: &str) -> Result<String, JsError> {
    call(stage, files, file, top).map_err(|err| JsError::new(&err))
}

/// The page's files.
pub(crate) struct Files {
    pub(crate) texts: HashMap<PathBuf, String>,
    /// The paths in the order the page gave them, which is the order a
    /// design lists its units in, and an ambiguous `` `include `` its
    /// candidates.
    pub(crate) paths: Vec<PathBuf>,
}

#[derive(Deserialize)]
struct File {
    path: String,
    text: String,
}

impl Files {
    fn read(files: &str) -> Result<Files, String> {
        let list: Vec<File> =
            serde_json::from_str(files).map_err(|err| format!("the files: {err}"))?;
        let paths = list.iter().map(|it| PathBuf::from(&it.path)).collect();
        let texts = (list.into_iter())
            .map(|it| (PathBuf::from(it.path), it.text))
            .collect();
        Ok(Files { texts, paths })
    }

    /// The build every file is expanded with: an `` `include `` finds the
    /// file whose path ends in the name it gives.
    pub(crate) fn build(&self) -> Build {
        Build::new().include_files(self.paths.iter().cloned())
    }
}

/// The page's files, and the one a stage starts from.
struct Input {
    files: Files,
    path: PathBuf,
}

impl Input {
    fn open(files: Files, file: &str) -> Result<Input, String> {
        let path = PathBuf::from(file);
        if !files.texts.contains_key(&path) {
            return Err(format!("{file}: no such file among the files"));
        }
        Ok(Input { files, path })
    }

    fn text(&self) -> &str {
        &self.files.texts[&self.path]
    }

    fn tree(&self) -> SyntaxTree {
        SyntaxTree::parse(&self.path, self.text().to_string())
    }
}

#[derive(Serialize)]
struct Lexed {
    tokens: Vec<Token>,
    diagnostics: Vec<Found>,
}

#[derive(Serialize)]
struct Token {
    kind: String,
    start: u32,
    end: u32,
    /// Whitespace or a comment.
    trivia: bool,
}

fn lexed(input: &Input) -> Lexed {
    let text = input.text();
    let units = Utf16::new(text);
    let tokens = (astli_syntax::tokenize(text).into_iter())
        .map(|token| Token {
            kind: format!("{:?}", token.kind),
            start: units.of(token.start),
            end: units.of(token.end),
            trivia: token.kind.is_trivia(),
        })
        .collect();
    Lexed {
        tokens,
        diagnostics: Vec::new(),
    }
}

#[derive(Serialize)]
struct Expanded {
    /// The expansion as text, with a space or newline wherever two tokens a
    /// macro placed side by side would otherwise read as one.
    text: String,
    tokens: Vec<Placed>,
    /// The bodies of the conditional branches not taken, as written.
    skipped: Vec<Place>,
    diagnostics: Vec<Found>,
}

/// A token of the expansion, at `start..end` in its text.
#[derive(Serialize)]
struct Placed {
    kind: String,
    start: u32,
    end: u32,
    /// Where the user wrote it: the token itself, or the outermost macro
    /// call that placed it.
    from: Place,
    /// The text it is, in a macro's body or argument, when that is not
    /// `from`.
    spelled: Option<Place>,
}

fn expanded(input: &Input) -> Expanded {
    let mut session = Session::reading(&input.files.texts).building(input.files.build());
    let file = session.add(&input.path, input.text().to_string());
    let expansion = session.expand(file);
    let origins = session.origins();

    let mut text = String::new();
    let mut at = Vec::new();
    for (gap, token) in spaced(origins, &expansion.tokens) {
        text.push_str(gap);
        let start = text.len() as u32;
        text.push_str(origins.slice(token.span));
        at.push((token, start, text.len() as u32));
    }
    let units = Utf16::new(&text);
    let mut places = Places::new(origins);
    let tokens = (at.into_iter())
        .map(|(token, start, end)| {
            let from = origins.reported_at(token.span);
            let spelled = Some(origins.spelled(token.span)).filter(|&it| it != from);
            Placed {
                kind: format!("{:?}", token.kind),
                start: units.of(start),
                end: units.of(end),
                from: places.of(from),
                spelled: spelled.map(|it| places.of(it)),
            }
        })
        .collect();
    let skipped = (expansion.skipped.iter())
        .map(|&span| places.of(span))
        .collect();
    Expanded {
        text,
        tokens,
        skipped,
        diagnostics: diagnostics(origins, &expansion.diagnostics),
    }
}

#[derive(Serialize)]
struct Parsed {
    root: Node,
    diagnostics: Vec<Found>,
}

/// A node of the tree, or a token, which has no `children`.
#[derive(Serialize)]
struct Node {
    kind: String,
    start: u32,
    end: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<Vec<Node>>,
}

fn parsed(input: &Input) -> Parsed {
    let tree = input.tree();
    let units = Utf16::new(tree.source());
    let mut found = tree.diagnostics().to_vec();
    found.extend(tree.unparsed());
    Parsed {
        root: node(&units, tree.root()),
        diagnostics: diagnostics(tree.origins(), &found),
    }
}

fn node(units: &Utf16, node: &SyntaxNode) -> Node {
    let children = (node.children_with_tokens())
        .map(|child: SyntaxElement| match child {
            NodeOrToken::Node(child) => self::node(units, &child),
            NodeOrToken::Token(token) => {
                let range = token.text_range();
                Node {
                    kind: format!("{:?}", token.kind()),
                    start: units.of(range.start().into()),
                    end: units.of(range.end().into()),
                    children: None,
                }
            }
        })
        .collect();
    let range = node.text_range();
    Node {
        kind: format!("{:?}", node.kind()),
        start: units.of(range.start().into()),
        end: units.of(range.end().into()),
        children: Some(children),
    }
}

#[derive(Serialize)]
struct Formatted {
    /// The formatted file, or null when the formatter refused it.
    text: Option<String>,
    refusal: Option<Refused>,
    /// What the parser found malformed, which the file was formatted around.
    diagnostics: Vec<Found>,
}

/// Why the formatter left a file as it is, which is a formatter bug: its
/// output would have read differently from the input from `start` on.
#[derive(Serialize)]
struct Refused {
    message: String,
    start: u32,
}

fn formatted(input: &Input) -> Formatted {
    let tree = input.tree();
    let (text, refusal) = match format(&tree, &Options::default()) {
        Ok(text) => (Some(text), None),
        Err(refusal) => {
            let units = Utf16::new(tree.source());
            let refused = Refused {
                message: refusal.to_string(),
                start: units.of(refusal.offset),
            };
            (None, Some(refused))
        }
    };
    Formatted {
        text,
        refusal,
        diagnostics: diagnostics(tree.origins(), tree.diagnostics()),
    }
}

#[derive(Serialize)]
struct Linted {
    #[serde(flatten)]
    from: design::FromTop,
    /// The rules' findings, each `code` a rule's name, among what the
    /// parser and the file's waivers say, the design rules' among the tree
    /// rules'.
    diagnostics: Vec<Found>,
}

fn linted(input: &Input, top: &str) -> Linted {
    let tree = input.tree();
    let mut found = tree.diagnostics().to_vec();
    found.extend(tree.unparsed());
    let (waivers, invalid) = Waivers::read(&tree);
    found.extend(invalid);
    found.extend(lint(&tree, &waivers, &Config::default()));
    let mut diagnostics = diagnostics(tree.origins(), &found);
    let (from, found) = design::linted(&input.files, &input.path, &waivers, top);
    diagnostics.extend(found);
    // In the order of the file, as the command reports what both found.
    diagnostics.sort_by_key(Found::start);
    Linted { from, diagnostics }
}

use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Once};

use astli::lint::{Config, Linter, Waivers};
use astli::parse::{SyntaxTree, parse_expanded};
use astli::preproc::Session;
use astli::sema::{Built, Design, Elaboration, lower};
use astli::syntax::ast::{AstNode, ModuleDecl};
use astli::syntax::{SyntaxKind, SyntaxKind::*, SyntaxNode, tokenize};
use rowan::NodeOrToken;

/// What is wrong with how an input is taken.
pub struct Failure {
    /// What failures of one cause share: the place of a panic, or which
    /// promise was broken.
    pub what: String,
    /// What a panic said, or where the input breaks the promise.
    pub detail: String,
}

fn failure(what: impl Into<String>, detail: impl Into<String>) -> Result<(), Failure> {
    Err(Failure {
        what: what.into(),
        detail: detail.into(),
    })
}

/// Holds the parser, the formatter, `check` and `lint` to what must hold for
/// any `text` at all:
///
/// - None of them panics.
/// - The tree is the text byte for byte, and a node that claims to be closed
///   is.
/// - A file that the parser read whole is formatted, and formatting it again
///   changes nothing. The formatter refuses a file where it catches itself
///   changing what it means, which for any other file is what it should do.
pub fn check(text: &str) -> Result<(), Failure> {
    quietly(|| {
        let tree = SyntaxTree::parse("fuzz.sv", text.to_string());
        parsed(&tree, text)?;
        formatted(&tree)?;
        analysed(&tree, text);
        Ok(())
    })
}

/// Holds the parser alone to what [`check()`] does.
pub fn check_parser(text: &str) -> Result<(), Failure> {
    quietly(|| parsed(&SyntaxTree::parse("fuzz.sv", text.to_string()), text))
}

fn parsed(tree: &SyntaxTree, text: &str) -> Result<(), Failure> {
    if tree.root().text() != text {
        return failure("the tree is not the input", "");
    }
    // The bytes would still round-trip had a rule closed a node over text it
    // never read.
    match tree.root().descendants().find_map(|node| malformed(&node)) {
        // What is encrypted may hold the closer.
        Some(_) if tokenize(text).iter().any(|it| it.kind == ENVELOPE) => Ok(()),
        Some(bad) => failure("a node is not closed", bad),
        None => Ok(()),
    }
}

fn formatted(tree: &SyntaxTree) -> Result<(), Failure> {
    let format = |tree: &SyntaxTree| astli::fmt::format(tree, &Default::default());
    let once = match format(tree) {
        _ if unreadable(tree) => return Ok(()),
        Ok(once) => once,
        Err(refusal) => {
            // Without the node, as code this broken is refused at any of them,
            // and what was refused is safe.
            let at = node_at(tree, refusal.offset);
            return failure(format!("refused: {refusal}"), format!("at {at}"));
        }
    };
    let again = SyntaxTree::parse("fuzz.sv", once.clone());
    let twice = match format(&again) {
        Ok(twice) => twice,
        Err(refusal) => return failure(format!("refused its own output: {refusal}"), once),
    };
    if once == twice {
        return Ok(());
    }
    let same = (once.bytes().zip(twice.bytes()))
        .take_while(|(once, twice)| once == twice)
        .count();
    let moved = node_at(&again, same as u32);
    failure(
        format!("formatting again changed it at {moved}"),
        format!("first:\n{once}\nthen:\n{twice}"),
    )
}

/// The kind of node that `offset` is in, which tells one cause from another,
/// roughly.
fn node_at(tree: &SyntaxTree, offset: u32) -> String {
    let token = tree.root().token_at_offset(offset.into()).left_biased();
    let node = token.and_then(|token| token.parent());
    node.map_or_else(String::new, |node| format!("{:?}", node.kind()))
}

/// Whether the parser left some of the tree as written, or reported an error.
fn unreadable(tree: &SyntaxTree) -> bool {
    tree.root()
        .descendants()
        .any(|node| node.kind() == VERBATIM)
        || tree.diagnostics().iter().any(|it| it.is_error())
}

/// Runs `check --top --synthesis` and `lint` over the file, elaborated from
/// its last module: most often the one that instantiates the others.
fn analysed(tree: &SyntaxTree, text: &str) {
    let config = Config::default();
    let (waivers, _) = Waivers::read(tree);
    astli::lint::lint(tree, &waivers, &config);

    let mut session = Session::new();
    let file = session.add("fuzz.sv", text.to_string());
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    let top = (parsed.root.descendants())
        .filter_map(ModuleDecl::cast)
        .filter_map(|module| Some(module.name()?.text().to_string()))
        .last();
    let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
    let (file, _) = elaboration.design().files().next().expect("one file");
    astli::sema::check(&elaboration, file, None);
    let Some(top) = top.and_then(|top| elaboration.top(&top)) else {
        return;
    };
    let built = Built::new(&elaboration, &[top]);
    astli::sema::check(&elaboration, file, Some(&built));
    astli::sema::check_built(&elaboration, &built);
    astli::ir::check(&elaboration, &built, built.tops());
    Linter::new(&elaboration, Some(&built), built.tops(), &[], [&config]).lint(
        file,
        session.origins(),
        &waivers,
        &config,
    );
}

/// What is wrong with `node`, if its own tokens are not the keyword it claims
/// and the `end…` that matches.
fn malformed(node: &SyntaxNode) -> Option<String> {
    let (open, close): (&[SyntaxKind], _) = match node.kind() {
        MODULE_DECL => (&[MODULE_KW, MACROMODULE_KW], ENDMODULE_KW),
        INTERFACE_DECL => (&[INTERFACE_KW], ENDINTERFACE_KW),
        PROGRAM_DECL => (&[PROGRAM_KW], ENDPROGRAM_KW),
        PACKAGE_DECL => (&[PACKAGE_KW], ENDPACKAGE_KW),
        CLASS_DECL => (&[CLASS_KW, VIRTUAL_KW, INTERFACE_KW], ENDCLASS_KW),
        GENERATE_REGION => (&[GENERATE_KW], ENDGENERATE_KW),
        CASE_STMT => (
            &[
                CASE_KW,
                CASEX_KW,
                CASEZ_KW,
                RANDCASE_KW,
                UNIQUE_KW,
                UNIQUE0_KW,
                PRIORITY_KW,
            ],
            ENDCASE_KW,
        ),
        _ => return None,
    };
    let mut own: Vec<SyntaxKind> = node
        .children_with_tokens()
        .filter_map(NodeOrToken::into_token)
        .map(|token| token.kind())
        .filter(|kind| !kind.is_trivia())
        .collect();
    // `endmodule : m` -- the label is the node's too.
    if own.len() >= 3 && own[own.len() - 2] == COLON {
        own.truncate(own.len() - 2);
    }
    let well_formed =
        own.first().is_some_and(|kind| open.contains(kind)) && own.last() == Some(&close);
    (!well_formed).then(|| format!("{:?} is {own:?}", node.kind()))
}

thread_local! {
    /// Where this thread last panicked and what it said, while [`quietly`]
    /// runs on it.
    static PANIC: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// Runs `check`, a panic in it a failure at its place rather than a message.
fn quietly(check: impl FnOnce() -> Result<(), Failure>) -> Result<(), Failure> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let quiet = PANIC.with_borrow_mut(|it| {
                if let Some(it) = it {
                    let place = info.location().expect("a panic has a place");
                    let said = info.payload_as_str().unwrap_or_default().to_string();
                    *it = (format!("{}:{}", place.file(), place.line()), said);
                }
                it.is_some()
            });
            if !quiet {
                before(info);
            }
        }));
    });
    PANIC.set(Some(Default::default()));
    let result = panic::catch_unwind(AssertUnwindSafe(check));
    let (place, said) = PANIC.take().unwrap_or_default();
    result.unwrap_or_else(|_| failure(format!("panic at {place}"), said))
}

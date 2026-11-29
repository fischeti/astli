//! Parsing rules for preprocessor constructs: directives, macro references, and conditional blocks.
//!
//! Preprocessor tokens are classified and shaped by `astli-preproc` during lexing,
//! and are transformed into concrete syntax nodes here.
//!
//! Macro calls and compiler directives can appear at any syntactic boundary
//! (items, statements, expressions, types). Balanced conditional regions are parsed
//! according to their enclosing syntactic context, whereas ragged regions (where delimiters
//! cross branch boundaries) are handled with bounded fallback rules.

use super::decl::declaration;
use super::delimiters;
use super::expr::is_binary;
use super::source::{DirectiveShape, Position, RegionShape, Tokens};
use super::stmt::is_assignment;
use super::verbatim::{Context, verbatim};
use super::{Parser, Scope, entries};
use astli_preproc::DirectiveType;
use astli_syntax::SyntaxKind::*;

/// Parses a preprocessor construct at the cursor if one is present.
///
/// Returns `true` if a macro reference, directive, or conditional region was consumed.
/// Returns `false` without consuming tokens if the cursor is not on a preprocessor construct.
pub fn any<T: Tokens>(parser: &mut Parser<T>) -> bool {
    if let Some(len) = parser.macro_call() {
        macro_call(parser, len);
        return true;
    }

    let Some(shape) = parser.directive() else {
        return false;
    };

    if matches!(shape.ty, DirectiveType::Ifdef | DirectiveType::Ifndef)
        && let Some(shape) = parser.region()
    {
        region(parser, shape);
        return true;
    }

    directive(parser, shape);
    true
}

/// Whether the macro call at the cursor starts an expression that goes on
/// after it, as in `` `CB.valid <= 1; ``, rather than standing for a whole
/// statement. No statement starts with what is tested for here.
pub fn continued<T: Tokens>(parser: &Parser<T>) -> bool {
    let Some(len) = parser.macro_call() else {
        return false;
    };
    let next = parser.kind(len as usize);
    matches!(next, DOT | L_BRACK | COLON_COLON)
        || is_assignment(next)
        || (is_binary(next) && !matches!(next, MINUS_GT | MINUS_GT_GT))
}

/// Parses a macro reference and its optional argument list.
fn macro_call<T: Tokens>(parser: &mut Parser<T>, len: u32) {
    let marker = parser.start();
    let end = parser.ahead(len);

    parser.bump();
    if parser.position() < end && parser.at(L_PAREN) {
        arguments(parser, end);
    }

    parser.complete(marker, MACRO_CALL);
}

/// Parses macro call arguments up to position `end`.
fn arguments<T: Tokens>(parser: &mut Parser<T>, end: Position) {
    let list = parser.start();
    parser.bump();

    let mut depth = 0u32;
    let mut argument = parser.start();

    while parser.position() < end {
        match parser.kind(0) {
            R_PAREN if depth == 0 => break,
            COMMA if depth == 0 => {
                parser.complete(argument, MACRO_ARG);
                parser.bump();
                argument = parser.start();
                continue;
            }
            kind => depth = depth.saturating_add_signed(delimiters::bracket_depth(kind)),
        }
        parser.bump();
    }

    parser.complete(argument, MACRO_ARG);

    if parser.position() < end {
        parser.bump();
    }
    parser.complete(list, MACRO_ARG_LIST);
}

/// Parses a compiler directive and its operand tokens.
fn directive<T: Tokens>(parser: &mut Parser<T>, shape: DirectiveShape) {
    let marker = parser.start();
    let body = shape.body.unwrap_or(shape.len..shape.len);

    take(parser, body.start);
    if body.start < body.end {
        let text = parser.start();
        take(parser, body.end - body.start);
        parser.complete(text, MACRO_BODY);
    }
    take(parser, shape.len.saturating_sub(body.end));

    parser.complete(marker, DIRECTIVE);
}

/// Parses a conditional compilation region and each of its constituent branches.
fn region<T: Tokens>(parser: &mut Parser<T>, shape: RegionShape) {
    let marker = parser.start();
    let mut taken = 0;

    for branch in &shape.branches {
        let open = parser.start();
        take(parser, branch.directive);
        body(parser, branch.body, shape.live);
        parser.complete(open, CONDITIONAL_BRANCH);
        taken += branch.directive + branch.body;
    }

    take(parser, shape.len.saturating_sub(taken));

    parser.complete(marker, CONDITIONAL_REGION);
}

/// Parses the body of a conditional branch up to `len` tokens: what the
/// scope around it holds if the branch is live, and otherwise what a
/// declaration or a run up to a `;` makes of it.
///
/// Either way the branch is read alone, inside a fence at its end, so that
/// nothing after it, its `` `else `` and the other branches included, can
/// change how it is read.
fn body<T: Tokens>(parser: &mut Parser<T>, len: u32, live: bool) {
    let end = parser.ahead(len);
    parser.fenced(end, |parser| {
        if live {
            // A branch among arguments may open with the comma that ends the
            // argument before it, which is no empty argument of its own.
            if matches!(parser.scope, Scope::Arguments { .. }) && parser.at(COMMA) {
                parser.bump();
            }
            entries(parser, parser.scope, &[]);
            return;
        }
        // Not through `entries`: what a ragged branch holds is no entry of
        // the scope, and it has no scope of its own, since a region nested
        // in it holds what the scope around both does.
        while !parser.at_end() {
            let at = parser.position();
            ragged(parser);
            if parser.position() == at {
                break;
            }
        }
    });
}

/// Fallback parser for ragged conditional branches whose delimiters do not balance locally.
fn ragged<T: Tokens>(parser: &mut Parser<T>) {
    if super::verbatim::too_deep(parser) {
        return;
    }
    if parser.at(TICK_IDENT) && any(parser) {
        return;
    }
    if declaration(parser).is_some() {
        return;
    }
    verbatim(parser, Context::Terminated);
}

/// Consumes `len` tokens verbatim.
fn take<T: Tokens>(parser: &mut Parser<T>, len: u32) {
    for _ in 0..len {
        parser.bump();
    }
}

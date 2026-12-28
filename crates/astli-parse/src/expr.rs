//! SystemVerilog expression parsing using operator precedence climbing.
//!
//! Binary operator precedence levels correspond to IEEE 1800-2023 Table 11-2.
//! Prefix and postfix expressions (including casts, member selections, index slices,
//! and function calls) bind tighter than binary operators and are handled directly
//! around primary expressions.

use super::event::Completed;
use super::source::{Position, Tokens};
use super::stmt::is_assignment;
use super::{Parser, preprocessor};
use astli_syntax::{SyntaxKind, SyntaxKind::*};
use astli_text::Span;

/// Returns the left and right binding powers for a binary operator, if recognised.
///
/// Precedence levels follow IEEE 1800-2023 Table 11-2:
/// Left-associative levels use `(2n, 2n + 1)` and right-associative use `(2n + 1, 2n)`.
fn binding(kind: SyntaxKind) -> Option<(u8, u8)> {
    // Neither is in the table. `matches` binds tighter than `&&` and `||`,
    // and looser than `|`, so the pattern after it stops at `&&`; `&&&` joins
    // the conditions of an `if`, a `?:` or a pattern's arm, looser than `||`.
    match kind {
        MATCHES_KW => return Some((9, 10)),
        AMP_AMP_AMP => return Some((5, 6)),
        _ => {}
    }
    let (level, right) = match kind {
        MINUS_GT | LT_MINUS_GT => (1, true),
        QUESTION => (2, true),
        PIPE_PIPE => (3, false),
        AMP_AMP => (4, false),
        PIPE => (5, false),
        CARET | TILDE_CARET | CARET_TILDE => (6, false),
        AMP => (7, false),
        EQ_EQ | BANG_EQ | EQ_EQ_EQ | BANG_EQ_EQ | EQ_EQ_QUESTION | BANG_EQ_QUESTION => (8, false),
        LT | LT_EQ | GT | GT_EQ | INSIDE_KW | DIST_KW => (9, false),
        LT_LT | GT_GT | LT_LT_LT | GT_GT_GT => (10, false),
        PLUS | MINUS => (11, false),
        STAR | SLASH | PERCENT => (12, false),
        STAR_STAR => (13, true),
        _ => return None,
    };
    Some(match right {
        true => (2 * level + 1, 2 * level),
        false => (2 * level, 2 * level + 1),
    })
}

/// Returns `true` if `kind` is a binary operator.
pub(super) fn is_binary(kind: SyntaxKind) -> bool {
    binding(kind).is_some()
}

/// Returns `true` if `kind` is a unary prefix operator (Sections 11.4.1, 11.4.9).
fn is_unary(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        PLUS | MINUS
            | BANG
            | TILDE
            | AMP
            | TILDE_AMP
            | PIPE
            | TILDE_PIPE
            | CARET
            | TILDE_CARET
            | CARET_TILDE
            | PLUS_PLUS
            | MINUS_MINUS
    )
}

/// Parses an expression at the cursor, returning the completed syntax node.
pub fn expr<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    binary(parser, 0, true)
}

/// Parses a cross bin's selection, up to a `matches` outside any brackets,
/// which counts the bins it needs.
pub(super) fn selection<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    binary(parser, 0, false)
}

/// Parses an expression up to a `->` or `<->` outside any brackets, which in a
/// constraint may be followed by what is not an expression.
pub(super) fn antecedent<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    // Above the level of `->` and `<->`, the loosest binary operators.
    binary(parser, 4, true)
}

/// Parses an lvalue (a primary and its postfixes, excluding binary operators).
pub(super) fn lvalue<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    unary(parser)
}

/// Parses binary expressions using operator precedence climbing with minimum
/// binding power `min`, and `matches` among them unless it ends the
/// expression.
///
/// Not a floor: `matches` binds tighter than the `&&` and `||` a selection
/// joins its conditions with.
fn binary<T: Tokens>(parser: &mut Parser<T>, min: u8, matches: bool) -> Option<Completed> {
    let mut lhs = unary(parser)?;

    loop {
        let kind = parser.kind(0);
        // Avoid treating an attribute terminator `*)` as a multiplication operator.
        if kind == STAR && parser.kind(1) == R_PAREN {
            break;
        }
        if kind == MATCHES_KW && !matches {
            break;
        }
        let Some((left, right)) = binding(kind) else {
            break;
        };
        if left < min {
            break;
        }

        let before = parser.snapshot();
        let marker = parser.precede(lhs);

        lhs = match kind {
            QUESTION => ternary(parser, marker, right, matches),
            INSIDE_KW | DIST_KW => {
                parser.bump();
                range_list(parser, kind == DIST_KW);
                parser.complete(
                    marker,
                    match kind {
                        DIST_KW => DIST_EXPR,
                        _ => INSIDE_EXPR,
                    },
                )
            }
            MATCHES_KW => {
                parser.bump();
                let outer = std::mem::replace(&mut parser.pattern, true);
                let pattern = binary(parser, right, matches);
                parser.pattern = outer;
                if pattern.is_none() {
                    parser.abandon(marker);
                    parser.rollback(before);
                    break;
                }
                parser.complete(marker, BIN_EXPR)
            }
            _ => {
                parser.bump();
                attributes(parser);
                if binary(parser, right, matches).is_none() {
                    parser.abandon(marker);
                    parser.rollback(before);
                    break;
                }
                parser.complete(marker, BIN_EXPR)
            }
        };
    }

    Some(lhs)
}

/// Parses a ternary conditional expression (`condition ? then_expr : else_expr`).
fn ternary<T: Tokens>(
    parser: &mut Parser<T>,
    marker: super::Marker,
    right: u8,
    matches: bool,
) -> Completed {
    parser.bump();
    attributes(parser);
    binary(parser, 0, matches);
    if parser.at(COLON) {
        parser.bump();
        binary(parser, right, matches);
    }
    parser.complete(marker, TERNARY_EXPR)
}

/// Parses an operand: optional prefix operators followed by a primary expression and postfixes.
fn unary<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    if parser.too_deep() {
        return super::verbatim::too_deep_operand(parser);
    }
    if is_unary(parser.kind(0)) {
        let before = parser.snapshot();
        let marker = parser.start();
        parser.bump();
        attributes(parser);
        if unary(parser).is_none() {
            parser.abandon(marker);
            parser.rollback(before);
            return None;
        }
        return Some(parser.complete(marker, UNARY_EXPR));
    }

    if parser.at(TAGGED_KW) {
        return Some(tagged(parser));
    }

    let lhs = primary(parser)?;
    Some(postfixes(parser, lhs, None))
}

/// Parses `tagged`, the member, and its value if one follows: an operand
/// without prefix operators, since what the member holds is one primary.
fn tagged<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    parser.bump();
    if matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
        parser.bump();
        if let Some(value) = primary(parser) {
            postfixes(parser, value, None);
        }
    }
    parser.complete(marker, TAGGED_EXPR)
}

/// Parses the array a `foreach` walks: an operand whose postfixes stop at
/// `loop_variables`, where the brackets naming the loop's variables start.
pub(super) fn foreach_array<T: Tokens>(
    parser: &mut Parser<T>,
    loop_variables: Position,
) -> Option<Completed> {
    let lhs = primary(parser)?;
    Some(postfixes(parser, lhs, Some(loop_variables)))
}

/// Parses the member selections, indices, calls and casts after `lhs`, up to
/// `stop` if there is one.
fn postfixes<T: Tokens>(
    parser: &mut Parser<T>,
    mut lhs: Completed,
    stop: Option<Position>,
) -> Completed {
    loop {
        if stop == Some(parser.position()) {
            break;
        }
        lhs = match parser.kind(0) {
            DOT if parser.kind(1) != STAR => {
                let marker = parser.precede(lhs);
                parser.bump();
                // A macro may stand for part of a hierarchical path.
                if !(parser.at(TICK_IDENT) && preprocessor::any(parser)) {
                    member(parser);
                }
                parser.complete(marker, FIELD_EXPR)
            }
            COLON_COLON => {
                let marker = parser.precede(lhs);
                parser.bump();
                member(parser);
                parser.complete(marker, SCOPE_EXPR)
            }
            L_BRACK if !is_repetition(parser, 0) => {
                let marker = parser.precede(lhs);
                index(parser);
                parser.complete(marker, INDEX_EXPR)
            }
            // A call's attributes go between its name and its arguments.
            L_PAREN if parser.kind(1) == STAR => {
                let marker = parser.precede(lhs);
                attributes(parser);
                if parser.at(L_PAREN) {
                    arguments(parser);
                }
                parser.complete(marker, CALL_EXPR)
            }
            L_PAREN => {
                let marker = parser.precede(lhs);
                arguments(parser);
                parser.complete(marker, CALL_EXPR)
            }
            APOSTROPHE if parser.kind(1) == L_PAREN => {
                let marker = parser.precede(lhs);
                parser.bump();
                paren(parser);
                parser.complete(marker, CAST_EXPR)
            }
            APOSTROPHE_L_BRACE => {
                let marker = parser.precede(lhs);
                pattern_body(parser);
                parser.complete(marker, ASSIGNMENT_PATTERN)
            }
            PLUS_PLUS | MINUS_MINUS => {
                let marker = parser.precede(lhs);
                parser.bump();
                parser.complete(marker, POSTFIX_EXPR)
            }
            HASH if parser.kind(1) == L_PAREN => {
                let marker = parser.precede(lhs);
                parser.bump();
                arguments(parser);
                parser.complete(marker, CALL_EXPR)
            }
            WITH_KW if matches!(parser.kind(1), L_PAREN | L_BRACE | L_BRACK) => {
                let marker = parser.precede(lhs);
                with_clause(parser);
                parser.complete(marker, CALL_EXPR)
            }
            _ => break,
        };
    }
    lhs
}

/// Parses a delay's value outside parentheses: a number, a time, `1step`, or
/// a name, which may be in a package or hierarchical. Never an operator: in
/// `#1 -> ev` the delay is `#1` and `-> ev` the statement it holds.
pub(super) fn delay_value<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    let name = match parser.kind(0) {
        IDENT | ESCAPED_IDENT | TICK_IDENT => true,
        SYSTEM_IDENT => parser.kind(1) == DOT,
        INT_LITERAL | BASED_LITERAL | INT_BASE | REAL_LITERAL | TIME_LITERAL | ONE_STEP_KW => false,
        _ => return None,
    };
    // In `#3 'd7`, a value follows the delay `3`: a size written apart from
    // its base is a sized literal everywhere else, but no delay takes a base.
    if parser.at(INT_LITERAL)
        && matches!(parser.kind(1), BASED_LITERAL | INT_BASE)
        && !parser.adjacent(1)
    {
        let marker = parser.start();
        parser.bump();
        return Some(parser.complete(marker, LITERAL_EXPR));
    }
    let mut value = primary(parser)?;
    if !name {
        return Some(value);
    }
    loop {
        value = match parser.kind(0) {
            DOT if matches!(parser.kind(1), IDENT | ESCAPED_IDENT) => {
                let marker = parser.precede(value);
                parser.bump();
                parser.bump();
                parser.complete(marker, FIELD_EXPR)
            }
            COLON_COLON if matches!(parser.kind(1), IDENT | ESCAPED_IDENT) => {
                let marker = parser.precede(value);
                parser.bump();
                parser.bump();
                parser.complete(marker, SCOPE_EXPR)
            }
            // A path may select an instance of an array on its way, but the
            // name it ends at is not selected from.
            L_BRACK if parser.kind(parser.past_group(0)) == DOT => {
                let marker = parser.precede(value);
                index(parser);
                parser.complete(marker, INDEX_EXPR)
            }
            _ => break,
        };
    }
    Some(value)
}

/// Whether the `[` `ahead` of the cursor opens a repetition of a sequence,
/// `[*2]`, `[=2]`, `[->2]` or `[+]`, rather than an index; no index starts
/// that way.
pub(super) fn is_repetition<T: Tokens>(parser: &Parser<T>, ahead: usize) -> bool {
    parser.kind(ahead) == L_BRACK
        && match parser.kind(ahead + 1) {
            STAR | EQ | MINUS_GT => true,
            PLUS => parser.kind(ahead + 2) == R_BRACK,
            _ => false,
        }
}

/// Parses a primary expression atom.
pub(super) fn primary<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    let kind = parser.kind(0);

    if kind == TICK_IDENT {
        let marker = parser.start();
        if preprocessor::any(parser) {
            return Some(parser.complete(marker, NAME_REF));
        }
        // A directive in the arguments of a call opened before it is text.
        parser.abandon(marker);
        return None;
    }

    match kind {
        // `new obj`: a shallow copy of the object `obj` holds.
        NEW_KW if matches!(parser.kind(1), IDENT | ESCAPED_IDENT | THIS_KW | SUPER_KW) => {
            let marker = parser.start();
            parser.bump();
            unary(parser);
            Some(parser.complete(marker, COPY_EXPR))
        }
        IDENT | ESCAPED_IDENT | SYSTEM_IDENT | THIS_KW | SUPER_KW | NULL_KW | DOLLAR
        | DEFAULT_KW | LOCAL_KW | NEW_KW => {
            let marker = parser.start();
            parser.bump();
            Some(parser.complete(marker, NAME_REF))
        }
        _ if kind.is_keyword() && parser.kind(1) == APOSTROPHE => {
            let marker = parser.start();
            parser.bump();
            Some(parser.complete(marker, NAME_REF))
        }
        DOT if parser.pattern && matches!(parser.kind(1), IDENT | ESCAPED_IDENT | STAR) => {
            let marker = parser.start();
            parser.bump();
            parser.bump();
            Some(parser.complete(marker, BIND_PATTERN))
        }
        // A type as an operand, compared or matched against another.
        TYPE_KW if parser.kind(1) == L_PAREN => super::decl::data_type(parser),
        L_PAREN => Some(paren(parser)),
        L_BRACE => Some(braced(parser)),
        BINSOF_KW => Some(binsof(parser)),
        APOSTROPHE_L_BRACE => Some(assignment_pattern(parser)),
        STRING_LITERAL | REAL_LITERAL | TIME_LITERAL | ONE_STEP_KW | UNBASED_UNSIZED_LITERAL => {
            let marker = parser.start();
            parser.bump();
            Some(parser.complete(marker, LITERAL_EXPR))
        }
        INT_LITERAL | BASED_LITERAL | INT_BASE => Some(number(parser)),
        _ => None,
    }
}

/// Parses `binsof`, the cover point or bins in parentheses, and the values
/// it is narrowed to after `intersect`.
fn binsof<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    parser.bump();
    if parser.at(L_PAREN) {
        parser.bump();
        expr(parser);
        if parser.at(R_PAREN) {
            parser.bump();
        }
    }
    if parser.at(INTERSECT_KW) {
        parser.bump();
        range_list(parser, false);
    }
    parser.complete(marker, BINSOF_EXPR)
}

/// Parses numeric literals, including multi-token sized and based numbers.
fn number<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();

    if parser.at(INT_LITERAL) {
        parser.bump();
    }
    if parser.at(BASED_LITERAL) {
        parser.bump();
    } else if parser.at(INT_BASE) {
        let base = parser.span();
        parser.bump();
        if parser.at(TICK_IDENT) {
            preprocessor::any(parser);
        } else if is_digits(parser.kind(0)) {
            parser.bump();
            while is_digits(parser.kind(0)) && parser.adjacent(0) {
                parser.bump();
            }
        } else if let Some(base) = base {
            // `8'd-6`: a sign goes before the size, never after the base.
            parser
                .events
                .report(super::diagnostics::base_without_digits(base));
        }
    }

    parser.complete(marker, LITERAL_EXPR)
}

/// Returns `true` if `kind` can form part of a based numeric literal's digits:
/// `?` is a `z` digit, which only a base written apart from its digits leaves
/// a token of its own, as in `2'b ?1`.
fn is_digits(kind: SyntaxKind) -> bool {
    matches!(kind, INT_LITERAL | IDENT | REAL_LITERAL | QUESTION)
}

/// Consumes the name of a member after `.`, or of what a scope holds after
/// `::`, which may be a keyword, as `.and` or `::new` are.
fn member<T: Tokens>(parser: &mut Parser<T>) {
    if matches!(
        parser.kind(0),
        IDENT | ESCAPED_IDENT | SYSTEM_IDENT | NEW_KW | THIS_KW | SUPER_KW
    ) || parser.kind(0).is_keyword()
    {
        parser.bump();
    }
}

/// Parses parenthesized expressions `(expr)` or min:typ:max expressions `(min : typ : max)`.
fn paren<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    parser.bump();
    let first = expr(parser);
    // An assignment may be a value in parentheses, and only there. `<=` is
    // not one: in parentheses it compares.
    if let Some(lhs) = first
        && is_assignment(parser.kind(0))
        && !parser.at(LT_EQ)
    {
        let assignment = parser.precede(lhs);
        parser.bump();
        expr(parser);
        parser.complete(assignment, ASSIGNMENT);
    } else if let Some(min) = first {
        min_typ_max(parser, min);
    }
    if parser.at(R_PAREN) {
        parser.bump();
    }
    parser.complete(marker, PAREN_EXPR)
}

/// Parses braced expressions: concatenations, replications, or streaming expressions.
fn braced<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    parser.bump();

    if matches!(parser.kind(0), LT_LT | GT_GT) {
        parser.bump();
        if !parser.at(L_BRACE) && expr(parser).is_none() {
            super::decl::data_type(parser);
        }
        if parser.at(L_BRACE) {
            braced(parser);
        }
        if parser.at(R_BRACE) {
            parser.bump();
        }
        return parser.complete(marker, STREAM_EXPR);
    }

    let first = expr(parser);

    if first.is_some() && parser.at(L_BRACE) {
        braced(parser);
        if parser.at(R_BRACE) {
            parser.bump();
        }
        return parser.complete(marker, REPLICATION_EXPR);
    }

    while parser.at(COMMA) {
        parser.bump();
        if expr(parser).is_none() {
            break;
        }
    }
    if parser.at(R_BRACE) {
        parser.bump();
    }
    parser.complete(marker, CONCAT_EXPR)
}

/// Parses an untyped assignment pattern `'{ ... }`.
fn assignment_pattern<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    pattern_body(parser);
    parser.complete(marker, ASSIGNMENT_PATTERN)
}

/// Parses the body elements within an assignment pattern `'{ ... }`.
fn pattern_body<T: Tokens>(parser: &mut Parser<T>) {
    parser.bump();

    while !parser.at_end() && !parser.at(R_BRACE) {
        let item = parser.start();
        // A key may be an integer or real type, which sets every member of
        // that type. It is one keyword, never signed or given dimensions; a
        // type's name reads as an expression.
        let keyed_by_type = matches!(
            parser.kind(0),
            BIT_KW
                | LOGIC_KW
                | REG_KW
                | BYTE_KW
                | SHORTINT_KW
                | INT_KW
                | LONGINT_KW
                | INTEGER_KW
                | TIME_KW
                | SHORTREAL_KW
                | REAL_KW
                | REALTIME_KW
        ) && parser.kind(1) == COLON;
        let first = match keyed_by_type {
            true => {
                let key = parser.start();
                parser.bump();
                Some(parser.complete(key, NAME_REF))
            }
            false => expr(parser),
        };

        if parser.at(COLON) {
            parser.bump();
            expr(parser);
        } else if let Some(count) = first
            && parser.at(L_BRACE)
        {
            let marker = parser.precede(count);
            braced(parser);
            parser.complete(marker, REPLICATION_EXPR);
        }

        parser.complete(item, PATTERN_ITEM);

        if parser.at(COMMA) {
            parser.bump();
        } else {
            break;
        }
    }

    if parser.at(R_BRACE) {
        parser.bump();
    }
}

/// Parses a range of values, `[lo:hi]`, as an `inside` list holds, or a
/// value and the tolerance around it, `[v +/- d]` or `[v +%- pct]`.
pub(super) fn value_range<T: Tokens>(parser: &mut Parser<T>) {
    parser.bump();
    expr(parser);
    if matches!(
        parser.kind(0),
        COLON | PLUS_SLASH_MINUS | PLUS_PERCENT_MINUS
    ) {
        parser.bump();
        expr(parser);
    }
    if parser.at(R_BRACK) {
        parser.bump();
    }
}

/// Parses bracketed index or part-select expressions `[i]`, `[hi:lo]`, `[base +: width]`.
fn index<T: Tokens>(parser: &mut Parser<T>) {
    parser.bump();
    expr(parser);
    if matches!(parser.kind(0), COLON | PLUS_COLON | MINUS_COLON) {
        parser.bump();
        expr(parser);
    }
    if parser.at(R_BRACK) {
        parser.bump();
    }
}

/// Parses parenthesized subroutine or port arguments `(arg1, .port(expr), ...)`.
pub(super) fn arguments<T: Tokens>(parser: &mut Parser<T>) {
    argument_list(parser, false);
}

/// Parses the values a `#(...)` gives a module's or a class's parameters.
pub(super) fn parameter_values<T: Tokens>(parser: &mut Parser<T>) {
    argument_list(parser, true);
}

fn argument_list<T: Tokens>(parser: &mut Parser<T>, values: bool) {
    let list = parser.start();
    parser.bump();
    // `()` holds one empty argument, as `(a, )` holds two.
    if parser.at(R_PAREN) {
        argument(parser, values);
    }
    super::elements(parser, super::Scope::Arguments { values });
    parser.complete(list, ARG_LIST);
}

/// Parses one argument: positional, named, `.*`, or empty. A connection may
/// carry attributes; `values` for a parameter's value.
pub(super) fn argument<T: Tokens>(parser: &mut Parser<T>, values: bool) -> Completed {
    let argument = parser.start();
    attributes(parser);
    if parser.at(DOT) {
        parser.bump();
        if parser.at(STAR) {
            parser.bump();
        } else {
            member(parser);
            if parser.at(L_PAREN) {
                named_value(parser, values);
            }
        }
    } else if parser.at(AT) {
        // The clocking event of a sampled value function.
        super::stmt::timing_control(parser);
    } else if matches!(parser.kind(0), POSEDGE_KW | NEGEDGE_KW | EDGE_KW) {
        // An event, passed to a sequence, a property or a checker, which
        // stands flat as an event control's does. A `,` ends the argument.
        super::stmt::event_expr(parser, false);
    } else {
        value(parser, values);
    }
    parser.complete(argument, ARG)
}

/// Parses an argument's expression, or else a type, which overrides a type
/// parameter. A parameter's value, with `values`, may be `min:typ:max`; an
/// argument passed to a sequence, a property or a checker may be a sequence
/// or a property.
fn value<T: Tokens>(parser: &mut Parser<T>, values: bool) {
    let found = match values {
        true => expr(parser),
        false => super::property::actual(parser),
    };
    match found {
        Some(min) if values => min_typ_max(parser, min),
        Some(_) => {}
        None => {
            super::decl::data_type(parser);
        }
    }
}

/// Extends `min` to `min:typ:max` if a `:` follows it.
pub(super) fn min_typ_max<T: Tokens>(parser: &mut Parser<T>, min: Completed) {
    if !parser.at(COLON) {
        return;
    }
    let marker = parser.precede(min);
    parser.bump();
    expr(parser);
    if parser.at(COLON) {
        parser.bump();
        expr(parser);
    }
    parser.complete(marker, MIN_TYP_MAX_EXPR);
}

/// Parses the value in parentheses after `.name`, which is a type when it
/// overrides a type parameter.
fn named_value<T: Tokens>(parser: &mut Parser<T>, values: bool) -> Completed {
    let marker = parser.start();
    parser.bump();
    value(parser, values);
    if parser.at(R_PAREN) {
        parser.bump();
    }
    parser.complete(marker, PAREN_EXPR)
}

/// Parses the braced list of an `inside` or `dist` expression, or a macro
/// call that writes it.
pub(super) fn range_list<T: Tokens>(parser: &mut Parser<T>, weighted: bool) {
    if parser.macro_call().is_some() {
        let list = parser.start();
        preprocessor::any(parser);
        parser.complete(list, RANGE_LIST);
        return;
    }
    if !parser.at(L_BRACE) {
        return;
    }
    let list = parser.start();
    parser.bump();

    while !parser.at_end() && !parser.at(R_BRACE) {
        let item = weighted.then(|| parser.start());

        if parser.at(L_BRACK) {
            value_range(parser);
        } else if expr(parser).is_none() {
            if let Some(item) = item {
                parser.abandon(item);
            }
            break;
        }

        if let Some(item) = item {
            // `:/` is a `:` and a `/` that touch, since `://` is a colon and
            // a comment.
            let weight = match (parser.kind(0), parser.kind(1)) {
                (COLON_EQ, _) => 1,
                (COLON, SLASH) if parser.adjacent(1) => 2,
                _ => 0,
            };
            if weight > 0 {
                for _ in 0..weight {
                    parser.bump();
                }
                expr(parser);
            }
            parser.complete(item, DIST_ITEM);
        }

        if parser.at(COMMA) {
            parser.bump();
        } else {
            break;
        }
    }

    if parser.at(R_BRACE) {
        parser.bump();
    }
    parser.complete(list, RANGE_LIST);
}

/// Parses an array method's `with (expr)`, or `randomize() with` and its
/// constraints.
pub(super) fn with_clause<T: Tokens>(parser: &mut Parser<T>) {
    let marker = parser.start();
    parser.bump();
    if at_identifier_list(parser) {
        identifier_list(parser);
    } else if parser.at(L_PAREN) {
        paren(parser);
    }
    if parser.at(L_BRACE) {
        super::constraint::block(parser);
    }
    // In a stream, the part of an array to stream: `data with [0 +: len]`.
    if parser.at(L_BRACK) {
        index(parser);
    }
    parser.complete(marker, WITH_CLAUSE);
}

/// Whether the `(` at the cursor holds the names of a `randomize`'s object
/// its constraints may restrict, `with (x, y) {…}`: names between commas,
/// or none, before a constraint block.
fn at_identifier_list<T: Tokens>(parser: &Parser<T>) -> bool {
    if !parser.at(L_PAREN) {
        return false;
    }
    let end = parser.past_group(0);
    parser.kind(end) == L_BRACE
        && (1..end - 1).all(|ahead| match ahead % 2 {
            1 => matches!(parser.kind(ahead), IDENT | ESCAPED_IDENT),
            _ => parser.kind(ahead) == COMMA,
        })
        && (end == 2 || parser.kind(end - 2) != COMMA)
}

/// Parses `(`, the names between commas, and `)`.
fn identifier_list<T: Tokens>(parser: &mut Parser<T>) {
    parser.bump();
    while !parser.at(R_PAREN) {
        let name = parser.start();
        parser.bump();
        parser.complete(name, NAME_REF);
        if parser.at(COMMA) {
            parser.bump();
        }
    }
    parser.bump();
}

/// Parses every attribute instance at the cursor, `(* name *)` or
/// `(* name = value *)`, each its own node.
pub fn attributes<T: Tokens>(parser: &mut Parser<T>) {
    while parser.at(L_PAREN) && parser.kind(1) == STAR {
        attribute(parser);
    }
}

/// Parses one attribute instance, and returns the span it covers from its
/// `(*` to its `*)`, or to its `(*` alone if it is not closed.
pub fn attribute<T: Tokens>(parser: &mut Parser<T>) -> Option<Span> {
    let marker = parser.start();
    let first = parser.span();
    let mut last = first;
    parser.bump();
    parser.bump();

    while !parser.at_end() {
        if parser.at(STAR) && parser.kind(1) == R_PAREN {
            parser.bump();
            last = parser.span();
            parser.bump();
            break;
        }

        let spec = parser.start();
        member(parser);
        if parser.at(EQ) {
            parser.bump();
            expr(parser);
        }
        parser.complete(spec, ATTRIBUTE_SPEC);

        if parser.at(COMMA) {
            parser.bump();
        } else if !(parser.at(STAR) && parser.kind(1) == R_PAREN) {
            break;
        }
    }

    parser.complete(marker, ATTRIBUTES);
    let first = first?;
    Some(last.and_then(|last| first.cover(last)).unwrap_or(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::one;

    fn parse(text: &str) -> (Option<String>, String) {
        one(text, |parser| expr(parser).is_some())
    }

    #[test]
    fn nothing_that_starts_an_expression_means_nothing_taken() {
        assert_eq!(parse("; a"), (None, "; a".to_string()));
    }

    #[test]
    fn a_prefix_operator_with_no_operand_is_given_back_whole() {
        // `None` has to mean nothing was consumed, or a caller cannot fall
        // back: the tokens it would hand to the fallback would be gone.
        assert_eq!(parse("- ;"), (None, "- ;".to_string()));
    }

    #[test]
    fn an_expression_stops_at_the_first_token_it_cannot_use() {
        assert_eq!(parse("a + b; c").1, "; c");
    }

    #[test]
    fn a_trailing_operator_leaves_the_operator_behind() {
        // There is no error node to put a missing operand in, so the rule
        // takes what it can and hands the rest back.
        assert_eq!(parse("a +"), (Some("a".to_string()), " +".to_string()));
    }
}

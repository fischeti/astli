//! Parsing rules for data types, type definitions, and variable/parameter declarations.
//!
//! Without global name resolution, distinguishing a user-defined type declaration
//! (`foo bar;`) from an instantiation or expression statement requires syntactic lookahead:
//! an identifier followed by another identifier (accounting for scopes, parameters,
//! and packed dimensions) forms a declaration.

use super::event::Marker;
use super::expr::{attributes, expr, parameter_values};
use super::source::Tokens;
use super::{Completed, Parser, preprocessor};
use astli_syntax::{SyntaxKind, SyntaxKind::*};

/// Returns `true` if `kind` is a built-in SystemVerilog data type keyword.
pub(super) fn is_builtin_type(kind: SyntaxKind) -> bool {
    matches!(
        kind,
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
            | STRING_KW
            | CHANDLE_KW
            | EVENT_KW
            | VOID_KW
            // The type of a `let`'s, a `sequence`'s or a `property`'s formal that
            // takes whatever it is given.
            | UNTYPED_KW
    )
}

/// Returns `true` if `kind` introduces a composite or enumerated type definition.
fn opens_type(kind: SyntaxKind) -> bool {
    matches!(kind, ENUM_KW | STRUCT_KW | UNION_KW)
}

/// Parses a declaration at the cursor, returning `None` and restoring parser state on failure.
pub fn declaration<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    let before = parser.snapshot();
    let marker = parser.start();
    let node = declaration_at(parser, marker);
    if node.is_none() {
        parser.rollback(before);
    }
    node
}

/// Parses a declaration into `marker`, which has already consumed any leading attributes.
pub(super) fn declaration_at<T: Tokens>(
    parser: &mut Parser<T>,
    marker: Marker,
) -> Option<Completed> {
    let (node, terminated) = match parser.kind(0) {
        TYPEDEF_KW => typedef(parser, marker),
        // A class may keep a type to itself or its subclasses.
        LOCAL_KW | PROTECTED_KW if parser.kind(1) == TYPEDEF_KW => {
            parser.bump();
            typedef(parser, marker)
        }
        NETTYPE_KW => nettype(parser, marker),
        LET_KW => let_decl(parser, marker),
        // A `specparam` is a parameter for timing: `specparam delay = 50;`.
        PARAMETER_KW | LOCALPARAM_KW | SPECPARAM_KW => parameter(parser, marker),
        _ if starts_declaration(parser) => variable(parser, marker),
        _ => {
            parser.abandon(marker);
            return None;
        }
    };

    terminated.then_some(node)
}

/// Returns `true` if the tokens at the cursor initiate a declaration.
fn starts_declaration<T: Tokens>(parser: &Parser<T>) -> bool {
    let kind = parser.kind(0);

    if parser.kind(1) == APOSTROPHE {
        return false;
    }

    if matches!(kind, CONST_KW | VAR_KW | GENVAR_KW | RAND_KW | RANDC_KW)
        || is_builtin_type(kind)
        || kind.is_net_type()
        || opens_type(kind)
    {
        return true;
    }

    if matches!(kind, LOCAL_KW | PROTECTED_KW | STATIC_KW | AUTOMATIC_KW)
        && !matches!(parser.kind(1), COLON_COLON | FUNCTION_KW | TASK_KW)
    {
        return true;
    }

    if kind == VIRTUAL_KW && matches!(parser.kind(1), INTERFACE_KW | IDENT) {
        return true;
    }

    if !matches!(kind, IDENT | ESCAPED_IDENT) && !at_unit_scope(parser, 0) {
        return false;
    }

    declarator_follows_type(parser)
}

/// Whether the token `ahead` is `$unit` as the scope of a name, `$unit::t`,
/// which reaches the compilation unit's own declarations as a package's
/// name reaches its members.
pub(super) fn at_unit_scope<T: Tokens>(parser: &Parser<T>, ahead: usize) -> bool {
    parser.kind(ahead) == SYSTEM_IDENT
        && parser.text(ahead) == "$unit"
        && parser.kind(ahead + 1) == COLON_COLON
}

/// Checks whether a type expression at the cursor is followed by a declarator identifier.
fn declarator_follows_type<T: Tokens>(parser: &Parser<T>) -> bool {
    let mut ahead = 0;

    if at_unit_scope(parser, 0) {
        ahead += 2;
    }
    loop {
        if !matches!(parser.kind(ahead), IDENT | ESCAPED_IDENT) {
            return false;
        }
        ahead += 1;

        if parser.kind(ahead) == HASH {
            if parser.kind(ahead + 1) != L_PAREN {
                // A net of a user-defined nettype may take a delay, `nt #3 b;`;
                // a primitive instance's `(` after the name sets it apart.
                return matches!(
                    parser.kind(ahead + 1),
                    INT_LITERAL | REAL_LITERAL | TIME_LITERAL | IDENT | ESCAPED_IDENT
                ) && matches!(parser.kind(ahead + 2), IDENT | ESCAPED_IDENT)
                    && parser.kind(ahead + 3) != L_PAREN;
            }
            ahead = parser.past_group(ahead + 1);
        }

        if parser.kind(ahead) != COLON_COLON {
            break;
        }
        ahead += 1;
    }

    // An interface port declared in a body may name a modport, `bus.mp y;`.
    if parser.kind(ahead) == DOT && matches!(parser.kind(ahead + 1), IDENT | ESCAPED_IDENT) {
        ahead += 2;
    }

    while parser.kind(ahead) == L_BRACK {
        ahead = parser.past_group(ahead);
    }

    matches!(parser.kind(ahead), IDENT | ESCAPED_IDENT) && parser.kind(ahead + 1) != L_PAREN
}

/// Returns `true` if the identifier at the cursor is a declarator rather than a type name.
pub(super) fn at_declarator_only<T: Tokens>(parser: &Parser<T>) -> bool {
    if parser.at(TICK_IDENT) {
        return true;
    }
    if !matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
        return false;
    }
    match parser.kind(1) {
        EQ | COMMA | SEMICOLON => true,
        L_BRACK => !name_follows_dimensions(parser),
        _ => false,
    }
}

/// Checks whether an identifier follows a sequence of bracketed dimension specifications.
fn name_follows_dimensions<T: Tokens>(parser: &Parser<T>) -> bool {
    let mut ahead = 1;
    while parser.kind(ahead) == L_BRACK {
        ahead = parser.past_group(ahead);
    }
    matches!(parser.kind(ahead), IDENT | ESCAPED_IDENT | TICK_IDENT)
}

/// Parses a `typedef` declaration (both definitions and forward declarations).
fn typedef<T: Tokens>(parser: &mut Parser<T>, marker: Marker) -> (Completed, bool) {
    parser.bump();

    // `typedef C;` promises a type without saying which kind, so the name
    // is the declarator as it is after a keyword.
    let promised = matches!(parser.kind(0), IDENT | ESCAPED_IDENT) && parser.kind(1) == SEMICOLON;
    if forward_declaration(parser) {
        if parser.at(INTERFACE_KW) {
            parser.bump();
        }
        parser.bump();
    } else if at_port_element_type(parser) {
        port_element_type(parser);
    } else if !promised {
        data_type(parser);
    }

    declarator(parser, Init::Value);
    let terminated = semicolon(parser);
    (parser.complete(marker, TYPEDEF), terminated)
}

/// Whether a `typedef` names a type through one element of an interface
/// port array, `port[0].type_t`.
fn at_port_element_type<T: Tokens>(parser: &Parser<T>) -> bool {
    if !matches!(parser.kind(0), IDENT | ESCAPED_IDENT) || parser.kind(1) != L_BRACK {
        return false;
    }
    let mut ahead = 1;
    while parser.kind(ahead) == L_BRACK {
        ahead = parser.past_group(ahead);
    }
    parser.kind(ahead) == DOT && matches!(parser.kind(ahead + 1), IDENT | ESCAPED_IDENT)
}

/// Parses `port[0].type_t` as a type whose selects come before the `.`.
/// Every element of the array has the port's interface, so they do not
/// change the type it names.
fn port_element_type<T: Tokens>(parser: &mut Parser<T>) {
    let marker = parser.start();
    parser.bump();
    while parser.at(L_BRACK) {
        dimension(parser);
    }
    parser.bump();
    parser.bump();
    parser.complete(marker, TYPE_REF);
}

/// Parses a `nettype`: the type of the nets it names, and the function that
/// resolves several drivers of one, after `with`.
fn nettype<T: Tokens>(parser: &mut Parser<T>, marker: Marker) -> (Completed, bool) {
    parser.bump();
    data_type(parser);
    declarator(parser, Init::Value);
    if parser.at(WITH_KW) {
        parser.bump();
        expr(parser);
    }
    let terminated = semicolon(parser);
    (parser.complete(marker, NETTYPE_DECL), terminated)
}

/// Parses a `let`: a name, its formals if it takes any, and the expression it
/// stands for wherever it is called.
fn let_decl<T: Tokens>(parser: &mut Parser<T>, marker: Marker) -> (Completed, bool) {
    parser.bump();
    if matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
        parser.bump();
    }
    if parser.at(L_PAREN) {
        super::item::formal_list(parser);
    }
    if parser.at(EQ) {
        parser.bump();
        expr(parser);
    }
    let terminated = semicolon(parser);
    (parser.complete(marker, LET_DECL), terminated)
}

/// Returns `true` if the `typedef` at the cursor is a forward declaration.
fn forward_declaration<T: Tokens>(parser: &Parser<T>) -> bool {
    let after = match (parser.kind(0), parser.kind(1)) {
        (INTERFACE_KW, CLASS_KW) => 2,
        (CLASS_KW | ENUM_KW | STRUCT_KW | UNION_KW, _) => 1,
        _ => return false,
    };
    matches!(parser.kind(after), IDENT | ESCAPED_IDENT) && parser.kind(after + 1) == SEMICOLON
}

/// Parses a `parameter` or `localparam` declaration.
fn parameter<T: Tokens>(parser: &mut Parser<T>, marker: Marker) -> (Completed, bool) {
    let init = match parser.at(SPECPARAM_KW) {
        true => Init::Specparam,
        false => Init::Parameter,
    };
    parser.bump();

    let types = parser.at(TYPE_KW);
    if types {
        type_keyword(parser);
    } else if !at_declarator_only(parser) {
        data_type(parser);
    }

    declarators(parser, if types { Init::Type } else { init });
    let terminated = semicolon(parser);
    (parser.complete(marker, PARAM_DECL), terminated)
}

/// Parses the `type` of a type parameter, and the kind of type it restricts
/// the parameter to if it names one: `type enum`, `type interface class`.
pub(super) fn type_keyword<T: Tokens>(parser: &mut Parser<T>) {
    parser.bump();
    match parser.kind(0) {
        ENUM_KW | STRUCT_KW | UNION_KW | CLASS_KW => parser.bump(),
        INTERFACE_KW if parser.kind(1) == CLASS_KW => {
            parser.bump();
            parser.bump();
        }
        _ => {}
    }
}

/// Parses a net or variable declaration.
fn variable<T: Tokens>(parser: &mut Parser<T>, marker: Marker) -> (Completed, bool) {
    while matches!(
        parser.kind(0),
        CONST_KW
            | VAR_KW
            | STATIC_KW
            | AUTOMATIC_KW
            | RAND_KW
            | RANDC_KW
            | GENVAR_KW
            | LOCAL_KW
            | PROTECTED_KW
    ) {
        parser.bump();
    }

    let net = parser.kind(0).is_net_type();
    if net {
        parser.bump();
        strength(parser);
        if matches!(parser.kind(0), VECTORED_KW | SCALARED_KW) {
            parser.bump();
        }
    }

    if !at_declarator_only(parser) {
        data_type(parser);
    }

    // A net's delay, whether its type is built in or a nettype's name.
    if parser.at(HASH) {
        super::stmt::delay_control(parser);
    }

    declarators(parser, Init::Value);
    let terminated = semicolon(parser);
    (parser.complete(marker, VAR_DECL), terminated)
}

/// Returns `true` if `kind` is a strength: a drive's, `weak0`, or a
/// charge's, `small`.
pub(super) fn is_strength(kind: SyntaxKind) -> bool {
    is_drive(kind) || matches!(kind, SMALL_KW | MEDIUM_KW | LARGE_KW)
}

fn is_drive(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SUPPLY0_KW
            | SUPPLY1_KW
            | STRONG0_KW
            | STRONG1_KW
            | PULL0_KW
            | PULL1_KW
            | WEAK0_KW
            | WEAK1_KW
            | HIGHZ0_KW
            | HIGHZ1_KW
    )
}

/// Parses a drive strength, `(weak0, pull1)`, a charge strength, `(small)`,
/// or the one strength of a `pullup` or a `pulldown`, `(strong1)`, if one is
/// at the cursor.
pub(super) fn strength<T: Tokens>(parser: &mut Parser<T>) {
    let ahead: [SyntaxKind; 5] = std::array::from_fn(|ahead| parser.kind(ahead));
    let tokens = match ahead {
        [L_PAREN, first, COMMA, second, R_PAREN] if is_drive(first) && is_drive(second) => 5,
        [L_PAREN, kind, R_PAREN, ..] if is_strength(kind) => 3,
        _ => return,
    };
    let marker = parser.start();
    for _ in 0..tokens {
        parser.bump();
    }
    parser.complete(marker, STRENGTH);
}

/// What a declarator's `=` gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Init {
    /// A variable's or a net's value.
    Value,
    /// A parameter's, which may be `min:typ:max`.
    Parameter,
    /// A `specparam`'s, which may also be the limits of a pulse,
    /// `PATHPULSE$ = (1, 2)`.
    Specparam,
    /// A type parameter's type.
    Type,
    /// A formal's default, which may be a sequence or a property.
    Actual,
}

/// Parses a comma-separated list of declarators.
pub(super) fn declarators<T: Tokens>(parser: &mut Parser<T>, init: Init) {
    loop {
        if declarator(parser, init).is_none() {
            break;
        }
        if parser.at(COMMA) {
            parser.bump();
        } else {
            break;
        }
    }
}

/// Parses a single declarator (identifier, unpacked dimensions, and initial value).
pub(super) fn declarator<T: Tokens>(parser: &mut Parser<T>, init: Init) -> Option<Completed> {
    let marker = parser.start();

    if parser.at(TICK_IDENT) {
        preprocessor::any(parser);
    } else if matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
        parser.bump();
    } else {
        parser.abandon(marker);
        return None;
    }

    while parser.at(L_BRACK) {
        dimension(parser);
    }

    if parser.at(EQ) {
        parser.bump();
        match init {
            Init::Type => {
                data_type(parser);
            }
            Init::Specparam
                if parser.at(L_PAREN)
                    && matches!(parser.kind(parser.past_group(0)), COMMA | SEMICOLON) =>
            {
                super::stmt::delay_values(parser);
            }
            Init::Parameter | Init::Specparam => {
                if let Some(min) = expr(parser) {
                    super::expr::min_typ_max(parser, min);
                }
            }
            Init::Value => {
                expr(parser);
            }
            Init::Actual => {
                super::property::actual(parser);
            }
        }
    }

    Some(parser.complete(marker, DECLARATOR))
}

/// Consumes a terminating semicolon if present, returning `true`.
pub(super) fn semicolon<T: Tokens>(parser: &mut Parser<T>) -> bool {
    let found = parser.at(SEMICOLON);
    if found {
        parser.bump();
    }
    found
}

/// Parses a data type specification.
pub fn data_type<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    if parser.too_deep() {
        return super::verbatim::too_deep_operand(parser);
    }
    match parser.kind(0) {
        ENUM_KW => Some(enum_type(parser)),
        STRUCT_KW | UNION_KW => Some(struct_type(parser)),
        TYPE_KW if parser.kind(1) == L_PAREN => {
            let marker = parser.start();
            parser.bump();
            parser.bump();
            // A type, or an expression whose type it names; a bare name reads
            // as either.
            let kind = parser.kind(0);
            if is_builtin_type(kind) || opens_type(kind) || kind.is_net_type() {
                data_type(parser);
            } else {
                expr(parser);
            }
            if parser.at(R_PAREN) {
                parser.bump();
            }
            Some(parser.complete(marker, TYPE_REFERENCE))
        }
        _ => named_type(parser),
    }
}

/// Parses a named type reference, built-in type, or implicit type with packed dimensions.
fn named_type<T: Tokens>(parser: &mut Parser<T>) -> Option<Completed> {
    let kind = parser.kind(0);
    let named = matches!(kind, IDENT | ESCAPED_IDENT)
        || is_builtin_type(kind)
        || kind.is_net_type()
        || kind == VIRTUAL_KW
        || kind == TICK_IDENT
        || at_unit_scope(parser, 0);

    if !named {
        if !matches!(kind, L_BRACK | SIGNED_KW | UNSIGNED_KW) {
            return None;
        }
        let marker = parser.start();
        if matches!(parser.kind(0), SIGNED_KW | UNSIGNED_KW) {
            parser.bump();
        }
        while parser.at(L_BRACK) {
            dimension(parser);
        }
        return Some(parser.complete(marker, TYPE_REF));
    }

    let marker = parser.start();

    if parser.at(VIRTUAL_KW) {
        parser.bump();
        if parser.at(INTERFACE_KW) {
            parser.bump();
        }
    }

    if parser.at(TICK_IDENT) {
        preprocessor::any(parser);
    } else {
        parser.bump();
    }

    loop {
        // A class on the way to the name may take parameters, as in
        // `types#(W)::word_t`; only a `::` after them says it is a scope
        // rather than the type's own parameters.
        if parser.at(HASH)
            && parser.kind(1) == L_PAREN
            && parser.kind(parser.past_group(1)) == COLON_COLON
        {
            parser.bump();
            parameter_values(parser);
        }
        if !parser.at(COLON_COLON) {
            break;
        }
        parser.bump();
        if matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
            parser.bump();
        }
    }

    if matches!(parser.kind(0), SIGNED_KW | UNSIGNED_KW) {
        parser.bump();
    }

    if parser.at(HASH) && parser.kind(1) == L_PAREN {
        parser.bump();
        parameter_values(parser);
    }

    if parser.at(DOT) && matches!(parser.kind(1), IDENT | ESCAPED_IDENT) {
        parser.bump();
        parser.bump();
    }

    while parser.at(L_BRACK) {
        dimension(parser);
    }

    Some(parser.complete(marker, TYPE_REF))
}

/// Parses an `enum [base_type] { ... }` enumeration type.
fn enum_type<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    parser.bump();

    if !parser.at(L_BRACE) {
        named_type(parser);
    }

    if parser.at(L_BRACE) {
        parser.bump();
        while !parser.at_end() && !parser.at(R_BRACE) {
            let variant = parser.start();
            let took_macro = parser.at(TICK_IDENT);
            if took_macro {
                preprocessor::any(parser);
            } else if matches!(parser.kind(0), IDENT | ESCAPED_IDENT) {
                parser.bump();
            }
            while parser.at(L_BRACK) {
                dimension(parser);
            }
            if parser.at(EQ) {
                parser.bump();
                expr(parser);
            }
            let macro_named = parser.kind(0) != COMMA && !parser.at(R_BRACE);
            parser.complete(variant, ENUM_VARIANT);

            if parser.at(COMMA) {
                parser.bump();
            } else if !(macro_named && took_macro) {
                break;
            }
        }
        if parser.at(R_BRACE) {
            parser.bump();
        }
    }

    while parser.at(L_BRACK) {
        dimension(parser);
    }

    parser.complete(marker, ENUM_TYPE)
}

/// Parses a `struct` or `union` composite type definition.
fn struct_type<T: Tokens>(parser: &mut Parser<T>) -> Completed {
    let marker = parser.start();
    let kind = match parser.kind(0) {
        UNION_KW => UNION_TYPE,
        _ => STRUCT_TYPE,
    };
    parser.bump();

    while matches!(
        parser.kind(0),
        PACKED_KW | TAGGED_KW | SOFT_KW | SIGNED_KW | UNSIGNED_KW
    ) {
        parser.bump();
    }

    if parser.at(L_BRACE) {
        parser.bump();
        while !parser.at_end() && !parser.at(R_BRACE) {
            // A directive or a conditional region stands among the members;
            // a macro call may stand for a member's type.
            if parser.macro_call().is_none() && parser.directive().is_some() {
                preprocessor::any(parser);
                continue;
            }
            let member = parser.start();
            attributes(parser);
            while matches!(parser.kind(0), RAND_KW | RANDC_KW | CONST_KW) {
                parser.bump();
            }
            if data_type(parser).is_none() {
                parser.abandon(member);
                break;
            }
            declarators(parser, Init::Value);
            semicolon(parser);
            parser.complete(member, STRUCT_MEMBER);
        }
        if parser.at(R_BRACE) {
            parser.bump();
        }
    }

    while parser.at(L_BRACK) {
        dimension(parser);
    }

    parser.complete(marker, kind)
}

/// Parses a dimension specification `[ ... ]` (ranges, sizes, or array indices).
pub(super) fn dimension<T: Tokens>(parser: &mut Parser<T>) {
    let marker = parser.start();
    parser.bump();

    if parser.at(STAR) {
        parser.bump();
    } else if !parser.at(R_BRACK) {
        // `int'(n)` is a cast, not the index type of an associative array.
        let cast = parser.kind(1) == APOSTROPHE;
        if (is_builtin_type(parser.kind(0)) && !cast) || opens_type(parser.kind(0)) {
            data_type(parser);
        } else {
            expr(parser);
            if parser.at(COLON) {
                parser.bump();
                expr(parser);
            }
        }
    }

    super::verbatim::rest_as_verbatim(parser, marker, R_BRACK, DIMENSION);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::one;

    #[test]
    fn a_declaration_that_never_reaches_its_semicolon_is_given_back_whole() {
        // A node over some prefix would start the fallback in the middle of
        // what was misread.
        let taken = one("logic a b c", |parser| declaration(parser).is_some());
        assert_eq!(taken, (None, "logic a b c".to_string()));
    }
}

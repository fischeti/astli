//! Parsing of SystemVerilog compiler directives.
//!
//! Identifiers beginning with a backtick (`` ` ``) are distinguished as either
//! compiler directives (matching one of the standard [`DirectiveType`] variants)
//! or user macro references. This module handles parsing directives and extracting
//! their operands.

use std::ops::Range;

use astli_text::{Diagnostic, Span};

use super::diagnostics;
use super::tokens::{Input, TokenId, TokenSpan};
use astli_syntax::{SyntaxKind, SyntaxKind::*, Token};

/// Standard compiler directives defined in IEEE 1800-2023 §22.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DirectiveType {
    Define,
    Undef,
    UndefineAll,
    Ifdef,
    Ifndef,
    Elsif,
    Else,
    Endif,
    Include,
    Timescale,
    DefaultNettype,
    UnconnectedDrive,
    NoUnconnectedDrive,
    CellDefine,
    EndCellDefine,
    Resetall,
    Line,
    BeginKeywords,
    EndKeywords,
    Pragma,
    /// `` `__FILE__ ``: expands to the current file path.
    FileName,
    /// `` `__LINE__ ``: expands to the current line number.
    LineNumber,
}

impl DirectiveType {
    /// Matches directive text (including the leading backtick) to a known [`DirectiveType`].
    ///
    /// Returns `None` if the text does not match any recognized compiler directive,
    /// indicating it is a macro reference.
    pub fn lookup(text: &str) -> Option<DirectiveType> {
        use DirectiveType::*;

        Some(match text {
            "`define" => Define,
            "`undef" => Undef,
            "`undefineall" => UndefineAll,
            "`ifdef" => Ifdef,
            "`ifndef" => Ifndef,
            "`elsif" => Elsif,
            "`else" => Else,
            "`endif" => Endif,
            "`include" => Include,
            "`timescale" => Timescale,
            "`default_nettype" => DefaultNettype,
            "`unconnected_drive" => UnconnectedDrive,
            "`nounconnected_drive" => NoUnconnectedDrive,
            "`celldefine" => CellDefine,
            "`endcelldefine" => EndCellDefine,
            "`resetall" => Resetall,
            "`line" => Line,
            "`begin_keywords" => BeginKeywords,
            "`end_keywords" => EndKeywords,
            "`pragma" => Pragma,
            "`__FILE__" => FileName,
            "`__LINE__" => LineNumber,
            _ => return None,
        })
    }

    /// Whether the directive still means something once preprocessing is
    /// done, so that an expansion keeps it: a compiler reading the expansion
    /// needs its `` `timescale `` as much as its modules.
    pub(crate) fn survives_expansion(self) -> bool {
        use DirectiveType::*;
        matches!(
            self,
            Timescale
                | DefaultNettype
                | UnconnectedDrive
                | NoUnconnectedDrive
                | CellDefine
                | EndCellDefine
                | Resetall
                | Line
                | BeginKeywords
                | EndKeywords
                | Pragma
        )
    }

    /// Whether the directive runs to the end of its line, whatever is on it,
    /// comments included, when it has the operands it takes.
    pub fn takes_line(self) -> bool {
        use DirectiveType::*;
        matches!(
            self,
            Define
                | Timescale
                | DefaultNettype
                | UnconnectedDrive
                | NoUnconnectedDrive
                | Line
                | BeginKeywords
                | Pragma
        )
    }
}

/// A parsed compiler directive instance in a token stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// The type of compiler directive.
    pub ty: DirectiveType,
    /// Token span covering the directive introducer and its operands (excluding trailing newline).
    pub tokens: TokenSpan,
    /// Parsed operands of the directive.
    pub operands: Operands,
}

/// Operands associated with a compiler directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operands {
    /// Operand for `` `define ``: macro definition with name, optional formals, and body.
    Define(MacroDef),
    /// Macro name operand for `` `undef ``, `` `ifdef ``, `` `ifndef ``, or `` `elsif ``.
    Name(TokenId),
    /// A parenthesised expression of names for `` `ifdef ``, `` `ifndef ``
    /// or `` `elsif ``, as in `` `ifdef (A && !B) ``: the parentheses and
    /// what is between them, or the rest of the line if they never close.
    Expression(TokenSpan),
    /// File path operand for `` `include ``.
    Include(IncludePath),
    /// Directives that take no operands (e.g. `` `else ``, `` `endif ``, `` `resetall ``).
    Bare,
    /// Directives whose operands are retained as unparsed token spans (e.g. `` `timescale ``).
    Unparsed(TokenSpan),
    /// Malformed directive missing required operands or with invalid syntax.
    Malformed,
}

/// Definition structure for a macro introduced by `` `define ``.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDef {
    /// Token span covering the entire `` `define `` directive.
    pub tokens: TokenSpan,
    /// Token identifier of the macro name.
    pub name: TokenId,
    /// Optional formal parameter list. `None` indicates an object-like macro with no parameter list.
    pub formals: Option<Vec<Formal>>,
    /// Token span of the macro substitution body.
    pub body: TokenSpan,
}

/// A formal parameter in a macro definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formal {
    /// Parameter name token.
    pub name: TokenId,
    /// Optional default value token span.
    pub default: Option<TokenSpan>,
}

/// Path representation for an `` `include `` directive target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncludePath {
    /// Quoted file path: `` `include "filename" ``.
    Quoted(TokenId),
    /// Angle-bracket file path: `` `include <filename> ``.
    Angle(TokenSpan),
    /// Dynamic file path produced via macro expansion: `` `include `HEADER ``.
    Expanded(TokenSpan),
}

impl IncludePath {
    /// The name written in `input`, and whether it is in angle brackets.
    /// `None` for a name a macro writes, which only its expansion knows.
    pub fn written<'a>(&self, input: &Input<'a>) -> Option<(&'a str, bool)> {
        match self {
            IncludePath::Quoted(at) => Some((super::expand::unquote(input.text(at.index)), false)),
            IncludePath::Angle(span) if span.is_empty() => Some(("", true)),
            IncludePath::Angle(span) => {
                let bytes = span.bytes(input.tokens);
                Some((
                    input.source[bytes.start as usize..bytes.end as usize].trim(),
                    true,
                ))
            }
            IncludePath::Expanded(_) => None,
        }
    }
}

/// Returns the index of the first non-trivia token in `range`.
pub(crate) fn significant(tokens: &[Token], range: Range<u32>) -> Option<u32> {
    range.into_iter().find(|&at| {
        let kind = tokens[at as usize].kind;
        !kind.is_trivia() && kind != LINE_CONTINUATION && kind != EOF
    })
}

/// Checks whether the token at `at` ends a directive's line: a newline, the
/// end of the file, or whitespace with nothing after it, which is no more the
/// directive's than the whitespace before a newline is.
fn ends_line(input: &Input, at: u32) -> bool {
    let token = input.token(at);
    match token.kind {
        WHITESPACE => {
            token.text(input.source).contains('\n')
                || (at + 1..input.len()).all(|after| input.kind(after) == EOF)
        }
        EOF => true,
        _ => false,
    }
}

/// Trims leading and trailing trivia tokens from `range`.
pub(crate) fn trim(tokens: &[Token], range: Range<u32>) -> Range<u32> {
    let Some(start) = significant(tokens, range.clone()) else {
        return range.start..range.start;
    };
    let last = range
        .rev()
        .find(|&at| significant(tokens, at..at + 1).is_some())
        .unwrap_or(start);
    start..last + 1
}

/// Finds the token index ending the line starting from `from`.
pub(crate) fn end_of_line(input: &Input, from: u32) -> u32 {
    (from..input.len())
        .find(|&at| ends_line(input, at))
        .unwrap_or(input.len())
}

/// What is wrong with a `` `timescale ``'s operands, if anything: each of
/// its unit and its precision is 1, 10 or 100 of a time unit, and the
/// precision is no coarser than the unit. One a macro writes is not looked
/// into.
pub(crate) fn timescale_problem(input: &Input, operands: TokenSpan) -> Option<&'static str> {
    let mut written = String::new();
    for at in operands.range().filter(|&at| !input.kind(at).is_trivia()) {
        if input.text(at).starts_with('`') {
            return None;
        }
        written.push_str(input.text(at));
    }
    let mut exponents = Vec::new();
    for part in written.split('/') {
        let digits = part
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(part.len());
        let (magnitude, unit) = part.split_at(digits);
        let magnitude = match magnitude {
            "1" => 0,
            "10" => 1,
            "100" => 2,
            "" => return Some("a time has no magnitude"),
            _ => return Some("a magnitude is not 1, 10 or 100"),
        };
        let unit = match unit {
            "s" => 0,
            "ms" => -3,
            "us" => -6,
            "ns" => -9,
            "ps" => -12,
            "fs" => -15,
            _ => return Some("not a time unit"),
        };
        exponents.push(unit + magnitude);
    }
    match exponents.as_slice() {
        [_] => None,
        [unit, precision] if precision > unit => Some("the precision is coarser than the unit"),
        [_, _] => None,
        _ => Some("more than a unit and a precision"),
    }
}

/// What is wrong with an `` `unconnected_drive ``'s operands, or a
/// `` `nounconnected_drive ``'s, if anything: the one takes `pull0` or
/// `pull1`, the other nothing.
pub(crate) fn drive_problem(
    input: &Input,
    ty: DirectiveType,
    operands: TokenSpan,
) -> Option<&'static str> {
    let words: Vec<&str> = (operands.range())
        .filter(|&at| !input.kind(at).is_trivia())
        .map(|at| input.text(at))
        .collect();
    match (ty, words.as_slice()) {
        (DirectiveType::UnconnectedDrive, ["pull0" | "pull1"]) => None,
        (DirectiveType::UnconnectedDrive, []) => Some("no strength"),
        (DirectiveType::UnconnectedDrive, _) => Some("not `pull0` or `pull1`"),
        (_, []) => None,
        (_, _) => Some("an operand it does not take"),
    }
}

/// What is wrong with a `` `line ``'s operands, if anything: it takes a
/// positive line number, a file name in quotes and a level of 0, 1 or 2.
pub(crate) fn line_problem(input: &Input, operands: TokenSpan) -> Option<&'static str> {
    let mut words = operands.range().filter(|&at| !input.kind(at).is_trivia());
    let positive = |at: u32| input.text(at).parse::<u64>().is_ok_and(|line| line > 0);
    match words.next() {
        Some(at) if input.kind(at) == INT_LITERAL && positive(at) => {}
        None => return Some("no line number"),
        Some(_) => return Some("not a positive line number"),
    }
    match words.next() {
        Some(at) if input.kind(at) == STRING_LITERAL => {}
        None => return Some("no file name"),
        Some(_) => return Some("the file name is not in quotes"),
    }
    match words.next() {
        Some(at) if input.kind(at) == INT_LITERAL && matches!(input.text(at), "0" | "1" | "2") => {}
        None => return Some("no level"),
        Some(_) => return Some("the level is not 0, 1 or 2"),
    }
    words.next().map(|_| "more than three operands")
}

/// What is wrong with a directive. Each is applied, or kept, as if it
/// were right.
pub(crate) enum Problem {
    Line(&'static str),
    Timescale(&'static str),
    Drive(DirectiveType, &'static str),
    Pragma,
    /// A `` `define `` of a directive's name.
    Directive(String),
    /// Text in a `` `define ``'s body the lexer cannot read.
    NotAToken(String),
    /// A `` `define ``'s formals with no `)`.
    UnclosedFormals,
}

impl Problem {
    /// The diagnostic reporting the problem, at `at`.
    pub(crate) fn diagnostic(&self, at: Span) -> Diagnostic {
        match self {
            Problem::Line(problem) => diagnostics::malformed_line(problem, at),
            Problem::Timescale(problem) => diagnostics::malformed_timescale(problem, at),
            Problem::Drive(ty, problem) => diagnostics::malformed_drive(*ty, problem, at),
            Problem::Pragma => diagnostics::pragma_without_name(at),
            Problem::Directive(name) => diagnostics::redefined_directive(name, at),
            Problem::NotAToken(text) => diagnostics::not_a_token(text, at),
            Problem::UnclosedFormals => diagnostics::unclosed_formals(at),
        }
    }
}

/// What is wrong with `directive`, each with the tokens it is reported at.
/// It depends on the directive's text alone, not on where it is expanded.
pub(crate) fn problems(input: &Input, directive: &Directive) -> Vec<(TokenSpan, Problem)> {
    use DirectiveType::*;

    let mut found = Vec::new();
    match (directive.ty, &directive.operands) {
        (Line, Operands::Unparsed(operands)) => {
            if let Some(problem) = line_problem(input, *operands) {
                found.push((directive.tokens, Problem::Line(problem)));
            }
        }
        (Timescale, Operands::Unparsed(operands)) => {
            if let Some(problem) = timescale_problem(input, *operands) {
                found.push((directive.tokens, Problem::Timescale(problem)));
            }
        }
        (UnconnectedDrive | NoUnconnectedDrive, Operands::Unparsed(operands)) => {
            let ty = directive.ty;
            if let Some(problem) = drive_problem(input, ty, *operands) {
                found.push((directive.tokens, Problem::Drive(ty, problem)));
            }
        }
        (Pragma, Operands::Unparsed(operands)) if operands.is_empty() => {
            found.push((directive.tokens, Problem::Pragma));
        }
        (Define, Operands::Define(def)) => {
            let name = input.text(def.name.index);
            if DirectiveType::lookup(&format!("`{name}")).is_some() {
                found.push((def.name.span(), Problem::Directive(name.to_string())));
            }
            let open = def.name.index + 1;
            let end = directive.tokens.end;
            if def.formals.is_some() && closing_paren(input, open, end).is_none() {
                found.push((input.span(open..open + 1), Problem::UnclosedFormals));
            }
            // A default is written here as much as the body is, and a call
            // substituting it reports nothing, so it is checked with the body.
            let defaults = (def.formals.iter().flatten()).filter_map(|formal| formal.default);
            for text in defaults.chain([def.body]) {
                for at in text.range() {
                    if input.kind(at) == LEX_ERROR {
                        let written = input.text(at).to_string();
                        found.push((text.with(at..at + 1), Problem::NotAToken(written)));
                    }
                }
            }
        }
        _ => {}
    }
    found
}

/// Parses the directive at token index `at`.
pub(crate) fn parse(name: DirectiveType, input: &Input, at: u32) -> Directive {
    use DirectiveType::*;

    let (operands, end) = match name {
        Define => parse_define(input, at),
        Undef | Ifdef | Ifndef | Elsif => {
            let line = end_of_line(input, at + 1);
            match significant(input.tokens, at + 1..line) {
                Some(open) if name != Undef && input.kind(open) == L_PAREN => {
                    let end = closing_paren(input, open, line).map_or(line, |close| close + 1);
                    (Operands::Expression(input.span(open..end)), end)
                }
                Some(name) => (Operands::Name(input.id(name)), name + 1),
                None => (Operands::Malformed, line),
            }
        }
        Include => parse_include(input, at),
        UndefineAll | Else | Endif | CellDefine | EndCellDefine | Resetall | EndKeywords
        | FileName | LineNumber => (Operands::Bare, at + 1),
        Timescale | DefaultNettype | UnconnectedDrive | NoUnconnectedDrive | Line
        | BeginKeywords | Pragma => {
            let end = end_of_line(input, at + 1);
            (
                Operands::Unparsed(input.span(trim(input.tokens, at + 1..end))),
                end,
            )
        }
    };

    Directive {
        ty: name,
        tokens: input.span(at..end),
        operands,
    }
}

/// The `)` that closes the `(` at `open`, before `line`.
fn closing_paren(input: &Input, open: u32, line: u32) -> Option<u32> {
    let mut depth = 0u32;
    for at in open..line {
        match input.kind(at) {
            L_PAREN => depth += 1,
            R_PAREN if depth == 1 => return Some(at),
            R_PAREN => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Parses a `` `define `` directive at `at`.
fn parse_define(input: &Input, at: u32) -> (Operands, u32) {
    let line = end_of_line(input, at + 1);

    let Some(name) = significant(input.tokens, at + 1..line) else {
        return (Operands::Malformed, line);
    };

    // An opening parenthesis must immediately follow the macro name without intervening
    // whitespace to be treated as a formal parameter list (IEEE 1800-2023 §22.5.1). The
    // formals may continue on the lines after it: a newline ends the macro text, which
    // starts after them. A list never closed takes the rest of the file.
    let after_name = name + 1;
    let (formals, body) = match input.tokens.get(after_name as usize) {
        Some(token) if token.kind == L_PAREN && token.start == input.token(name).end => {
            let (formals, after) = parse_formals(input, after_name);
            (Some(formals), after)
        }
        _ => (None, after_name),
    };
    let end = end_of_line(input, body);

    let define = MacroDef {
        tokens: input.span(at..end),
        name: input.id(name),
        formals,
        body: input.span(trim(input.tokens, body.min(end)..end)),
    };
    (Operands::Define(define), end)
}

/// Parses the formal parameter list of a macro definition starting at `at` (the opening
/// `(`), and returns where the list ends: after its `)`, or at the end of the file if it
/// has none.
fn parse_formals(input: &Input, at: u32) -> (Vec<Formal>, u32) {
    let mut formals = Vec::new();
    let mut cursor = at + 1;
    let mut depth = 1u32;
    let mut current: Option<Formal> = None;
    let mut default_from = None;

    while cursor < input.len() && input.kind(cursor) != EOF {
        let kind = input.kind(cursor);
        let outermost = depth == 1;

        match kind {
            L_PAREN => depth += 1,
            R_PAREN if outermost => break,
            R_PAREN => depth -= 1,
            COMMA if outermost => {
                if let Some(mut formal) = current.take() {
                    if let Some(from) = default_from.take() {
                        formal.default = Some(input.span(trim(input.tokens, from..cursor)));
                    }
                    formals.push(formal);
                }
            }
            EQ if outermost && current.is_some() && default_from.is_none() => {
                default_from = Some(cursor + 1);
            }
            _ if kind.is_trivia() || kind == LINE_CONTINUATION => {}
            _ if outermost && current.is_none() => {
                current = Some(Formal {
                    name: input.id(cursor),
                    default: None,
                });
            }
            _ => {}
        }
        cursor += 1;
    }

    if let Some(mut formal) = current.take() {
        if let Some(from) = default_from {
            formal.default = Some(input.span(trim(input.tokens, from..cursor)));
        }
        formals.push(formal);
    }

    let closed = cursor < input.len() && input.kind(cursor) == R_PAREN;
    (formals, cursor + u32::from(closed))
}

/// Parses an `` `include `` directive operand at `at`.
fn parse_include(input: &Input, at: u32) -> (Operands, u32) {
    let line = end_of_line(input, at + 1);
    let Some(first) = significant(input.tokens, at + 1..line) else {
        return (Operands::Malformed, line);
    };
    match input.kind(first) {
        STRING_LITERAL => (
            Operands::Include(IncludePath::Quoted(input.id(first))),
            first + 1,
        ),
        LT => {
            let close = (first + 1..line).find(|&at| input.kind(at) == GT);
            match close {
                Some(close) => (
                    Operands::Include(IncludePath::Angle(
                        input.span(trim(input.tokens, first + 1..close)),
                    )),
                    close + 1,
                ),
                None => (Operands::Malformed, line),
            }
        }
        kind => match expanded_name(input, first, kind, line) {
            Some(end) => (
                Operands::Include(IncludePath::Expanded(input.span(first..end))),
                end,
            ),
            None => (Operands::Malformed, line),
        },
    }
}

/// Resolves the token span for an included filename generated via macro expansion.
fn expanded_name(input: &Input, first: u32, kind: SyntaxKind, line: u32) -> Option<u32> {
    match kind {
        MACRO_QUOTE => Some(
            (first + 1..line)
                .find(|&at| input.kind(at) == MACRO_QUOTE)
                .map_or(line, |close| close + 1),
        ),
        TICK_IDENT => Some(after_arguments(input, first, line)),
        IDENT | ESCAPED_IDENT => Some(first + 1),
        kind if kind.is_keyword() => Some(first + 1),
        _ => None,
    }
}

/// Where a macro call at `name` ends: after the argument list that follows it
/// on the line, if one does. Nothing else may follow an `` `include ``'s
/// name, so a list there is the call's, whatever the macro takes.
fn after_arguments(input: &Input, name: u32, line: u32) -> u32 {
    let open = significant(input.tokens, name + 1..line).filter(|&at| input.kind(at) == L_PAREN);
    let Some(open) = open else {
        return name + 1;
    };
    let mut depth = 0usize;
    for at in open..line {
        match input.kind(at) {
            L_PAREN => depth += 1,
            R_PAREN => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    line
}

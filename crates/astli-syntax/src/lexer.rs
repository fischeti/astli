//! Source text tokenization into a contiguous token stream.
//!
//! The lexer produces a stream of tokens covering the input text without gaps:
//! - Identifiers are checked against the keyword table and reclassified, by the
//!   version of the standard the innermost `` `begin_keywords `` names.
//! - Unrecognized bytes are emitted as [`LEX_ERROR`] tokens (adjacent error bytes are merged).
//! - Macro definitions track line continuations: inside a `` `define ``, a trailing `\` on a
//!   line comment is emitted as a [`LINE_CONTINUATION`]. A newline in its list of formals does
//!   not end it, since the rule that one does is the macro text's.
//! - In a `` `define ``'s stringified text, a `\` and the character after it are a
//!   [`MACRO_STRING_ESCAPE`], as in a string.
//! - Between `table` and `endtable`, each symbol of a UDP's table is a token of its own.
//! - An encrypted envelope, from the directive opening it through the one closing it, is one
//!   [`ENVELOPE`] token.
//! - The stream terminates with an empty [`EOF`] token.

use logos::Logos;

use crate::keyword;
use crate::keyword::KeywordVersion;
use crate::{SyntaxKind, SyntaxKind::*};

/// A source token consisting of a syntax kind and half-open byte range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: SyntaxKind,
    pub start: u32,
    pub end: u32,
}

impl Token {
    /// Returns the source text slice corresponding to this token.
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start as usize..self.end as usize]
    }

    /// Returns the length in bytes of this token.
    pub fn len(&self) -> u32 {
        self.end - self.start
    }

    /// Returns `true` if this token covers zero bytes (e.g. `EOF`).
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// Lexer for tokenizing SystemVerilog source text.
struct Lexer<'a> {
    source: &'a str,
}

impl<'a> Lexer<'a> {
    /// Creates a new lexer for `source`.
    fn new(source: &'a str) -> Self {
        Lexer { source }
    }

    /// Returns the byte length of the newline sequence starting at byte offset `at`, if any.
    fn newline_at(&self, at: u32) -> Option<u32> {
        let rest = &self.source[at as usize..];
        if rest.starts_with("\r\n") {
            Some(2)
        } else if rest.starts_with('\n') {
            Some(1)
        } else {
            None
        }
    }

    /// Tokenizes the source text and returns all tokens including the terminating `EOF`.
    fn tokenize(&self) -> Vec<Token> {
        let mut tokens: Vec<Token> = Vec::new();
        let mut inner = SyntaxKind::lexer(self.source);
        let mut line = Line::Code;
        // `` `begin_keywords "…" `` pushes the version it names, which
        // `` `end_keywords `` pops; one it does not define is read as the
        // version in force.
        let mut versions = vec![KeywordVersion::default()];
        let mut naming = false;
        // In a UDP's table, which a directive's line suspends.
        let mut table = false;
        // Between a `` `define `` body's `` `" `` and the one closing it.
        let mut stringified = false;
        let mut header = Header::Done;

        loop {
            if table && line == Line::Code {
                let at = inner.span().end;
                if let Some(kind) = (self.source.as_bytes().get(at)).and_then(|&byte| symbol(byte))
                {
                    tokens.push(Token {
                        kind,
                        start: at as u32,
                        end: at as u32 + 1,
                    });
                    inner.bump(1);
                    continue;
                }
            }
            let Some(result) = inner.next() else {
                break;
            };
            let span = inner.span();
            let (start, end) = (span.start as u32, span.end as u32);

            let kind = match result {
                Ok(IDENT) => {
                    let version = *versions.last().expect("the outermost version");
                    keyword::lookup(inner.slice(), version).unwrap_or(IDENT)
                }
                Ok(kind) => kind,
                Err(()) => {
                    // Merge adjacent unlexable bytes into a single error token.
                    if let Some(last) = tokens.last_mut()
                        && last.kind == LEX_ERROR
                        && last.end == start
                    {
                        last.end = end;
                        continue;
                    }
                    LEX_ERROR
                }
            };

            // In a `define` body, a trailing backslash on a line comment is treated
            // as a line continuation rather than comment text.
            if line == Line::Define
                && kind == LINE_COMMENT
                && self.source.as_bytes()[end as usize - 1] == b'\\'
                && let Some(newline) = self.newline_at(end)
            {
                tokens.push(Token {
                    kind: LINE_COMMENT,
                    start,
                    end: end - 1,
                });
                tokens.push(Token {
                    kind: LINE_CONTINUATION,
                    start: end - 1,
                    end: end + newline,
                });
                inner.bump(newline as usize);
                continue;
            }

            // In stringified text a `\` escapes the character after it, as in
            // a string, where elsewhere it would start an escaped name and
            // swallow the closing `` `" `` and the newline ending the line.
            if stringified && kind == ESCAPED_IDENT {
                let escaped = self.source[start as usize + 1..].chars().next();
                let end = end.min(start + 1 + escaped.map_or(0, |ch| ch.len_utf8() as u32));
                tokens.push(Token {
                    kind: MACRO_STRING_ESCAPE,
                    start,
                    end,
                });
                inner = SyntaxKind::lexer(self.source);
                inner.bump(end as usize);
                continue;
            }

            // An encrypted envelope is taken whole: its ciphertext is no
            // code, and may hold what reads as a directive or a quote.
            if kind == TICK_IDENT
                && line == Line::Code
                && let Some(end) = envelope(self.source, start as usize)
            {
                tokens.push(Token {
                    kind: ENVELOPE,
                    start,
                    end: end as u32,
                });
                inner = SyntaxKind::lexer(self.source);
                inner.bump(end);
                continue;
            }

            let token = Token { kind, start, end };
            let text = token.text(self.source);
            if naming && !kind.is_trivia() {
                naming = false;
                let named = (kind == STRING_LITERAL)
                    .then(|| KeywordVersion::from_specifier(text.trim_matches('"')))
                    .flatten();
                let current = *versions.last().expect("the outermost version");
                versions.push(named.unwrap_or(current));
            }
            match (kind, text) {
                (TICK_IDENT, "`begin_keywords") => naming = true,
                (TICK_IDENT, "`end_keywords") if versions.len() > 1 => {
                    versions.pop();
                }
                _ => {}
            }
            // A table a macro writes is lexed as ordinary code, since its
            // `endtable` may be in another macro or nowhere at all.
            match kind {
                TABLE_KW if line != Line::Define => table = true,
                ENDTABLE_KW => table = false,
                _ => {}
            }
            stringified = match kind {
                MACRO_QUOTE if line == Line::Define => !stringified,
                WHITESPACE if text.contains('\n') => false,
                _ => stringified,
            };
            header = match (header, kind) {
                _ if kind == TICK_IDENT && text == "`define" => Header::Name,
                (Header::Name, WHITESPACE) if text.contains('\n') => Header::Done,
                (Header::Name, _) if kind.is_trivia() => Header::Name,
                (Header::Name, _) => Header::Named(end),
                (Header::Named(name), L_PAREN) if start == name => Header::Formals(1),
                (Header::Formals(depth), L_PAREN) => Header::Formals(depth + 1),
                (Header::Formals(1), R_PAREN) => Header::Done,
                (Header::Formals(depth), R_PAREN) => Header::Formals(depth - 1),
                (Header::Formals(depth), _) => Header::Formals(depth),
                _ => Header::Done,
            };
            line = match kind {
                // A line ends at a newline no `\` continues, but for one in
                // a `` `define ``'s formals, which may be on several lines.
                WHITESPACE if text.contains('\n') && !matches!(header, Header::Formals(_)) => {
                    Line::Code
                }
                TICK_IDENT if text == "`define" => Line::Define,
                TICK_IDENT if line == Line::Code => Line::Directive,
                _ => line,
            };
            tokens.push(token);
        }

        let len = self.source.len() as u32;
        tokens.push(Token {
            kind: EOF,
            start: len,
            end: len,
        });
        tokens
    }
}

/// What the line being lexed is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Code,
    /// After a `` ` ``-name: a directive's operands, or a macro call's.
    Directive,
    /// A `` `define ``'s, which a `\` continues, as does a newline in its
    /// formals.
    Define,
}

/// How far a `` `define ``'s header has been read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Header {
    /// Not in one, or past it.
    Done,
    /// After `` `define ``, before the macro's name.
    Name,
    /// After the name, which ends at the offset held.
    Named(u32),
    /// In the formals, as many `(`s deep as held.
    Formals(u32),
}

/// Where the encrypted envelope the directive at `start` opens ends, if it
/// opens one: past the directive that closes it, which for
/// `` `pragma protect end_protected `` is the rest of its line, or at the
/// end of `source` if none does.
fn envelope(source: &str, start: usize) -> Option<usize> {
    let rest = &source[start..];
    let (closer, opened) = match () {
        _ if starts_word(rest, "`protected") => ("`endprotected", start + "`protected".len()),
        _ if starts_word(rest, "`pragma")
            && protect(&rest["`pragma".len()..line_end(rest)]) == Some("begin_protected") =>
        {
            ("`pragma", start + "`pragma".len())
        }
        _ => return None,
    };
    let mut from = opened;
    while let Some(at) = source[from..].find(closer) {
        let after = from + at + closer.len();
        match closer {
            "`endprotected" if starts_word(&source[from + at..], closer) => return Some(after),
            "`pragma"
                if protect(&source[after..after + line_end(&source[after..])])
                    == Some("end_protected") =>
            {
                return Some(after + line_end(&source[after..]));
            }
            _ => from = after,
        }
    }
    Some(source.len())
}

/// Whether `text` starts with the directive `name`, and not a longer one.
fn starts_word(text: &str, name: &str) -> bool {
    text.strip_prefix(name).is_some_and(|rest| {
        !rest.starts_with(|char: char| char.is_alphanumeric() || char == '_' || char == '$')
    })
}

/// The keyword after `protect` in the operands of a `` `pragma ``.
fn protect(operands: &str) -> Option<&str> {
    let mut words = operands.split_whitespace();
    (words.next() == Some("protect"))
        .then(|| words.next())
        .flatten()
}

/// Where the line `text` starts on ends, before its line break.
fn line_end(text: &str) -> usize {
    text.find(['\r', '\n']).unwrap_or(text.len())
}

/// The kind of the table symbol `byte` spells, if it spells one.
fn symbol(byte: u8) -> Option<SyntaxKind> {
    match byte {
        b'0' | b'1' | b'x' | b'X' | b'b' | b'B' | b'r' | b'R' | b'f' | b'F' | b'p' | b'P'
        | b'n' | b'N' => Some(UDP_SYMBOL),
        b'?' => Some(QUESTION),
        b'*' => Some(STAR),
        b'-' => Some(MINUS),
        _ => None,
    }
}

/// `text`, the spelling of an identifier token, as the language compares
/// names: `\cpu3 ` and `cpu3` are one name.
///
/// An escaped identifier's backslash is not part of its name, and the
/// whitespace that ends it is part of its token.
pub fn name_text(text: &str) -> &str {
    text.strip_prefix('\\').unwrap_or(text).trim_end()
}

/// `name`, as [`name_text`] gives it, spelled as an identifier: as it is
/// where it lexes as one plain identifier, and escaped otherwise, as a name
/// holding a `.` or a keyword's spelling must be. Names joined by `.` then
/// make a path no other names make: `\a.b ` is not `a` then `b`.
pub fn spelled_name(name: &str) -> std::borrow::Cow<'_, str> {
    match tokenize(name).as_slice() {
        [ident, eof] if ident.kind == IDENT && eof.start as usize == name.len() => name.into(),
        _ => format!("\\{name} ").into(),
    }
}

/// Tokenizes `source` with the default reserved keyword set.
pub fn tokenize(source: &str) -> Vec<Token> {
    Lexer::new(source).tokenize()
}

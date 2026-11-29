//! Diagnostic codes and constructor helpers for preprocessor errors.
//!
//! This module centralizes diagnostic definitions emitted during preprocessing,
//! such as unresolved macros, invalid argument lists, and recursion cycles.

use std::io;
use std::path::{Path, PathBuf};

use astli_text::{Code, Diagnostic, Span};

use crate::DirectiveType;

pub const UNDEFINED_MACRO: Code = Code("undefined-macro");
pub const MISSING_ARGUMENT_LIST: Code = Code("missing-argument-list");
pub const TOO_MANY_ARGUMENTS: Code = Code("too-many-arguments");
pub const MISSING_ARGUMENT: Code = Code("missing-argument");
pub const RECURSIVE_MACRO: Code = Code("recursive-macro");
pub const UNCLOSED_STRINGIFICATION: Code = Code("unclosed-stringification");
pub const PASTE_WITHOUT_OPERAND: Code = Code("paste-without-operand");
pub const UNCLOSED_COMMENT: Code = Code("unclosed-comment");
pub const INCLUDE_WITHOUT_NAME: Code = Code("include-without-name");
pub const INCLUDE_NOT_FOUND: Code = Code("include-not-found");
pub const INCLUDE_AMBIGUOUS: Code = Code("include-ambiguous");
pub const INCLUDE_CYCLE: Code = Code("include-cycle");
pub const INCLUDE_TOO_DEEP: Code = Code("include-too-deep");
pub const CONDITIONAL_WITHOUT_NAME: Code = Code("conditional-without-name");
pub const CONDITIONAL_NOT_A_NAME: Code = Code("conditional-not-a-name");
pub const MALFORMED_CONDITION: Code = Code("malformed-condition");
pub const UNCLOSED_CONDITIONAL: Code = Code("unclosed-conditional");
pub const STRAY_CONDITIONAL: Code = Code("stray-conditional");
pub const BRANCH_AFTER_ELSE: Code = Code("branch-after-else");
pub const UNCLOSED_ENVELOPE: Code = Code("unclosed-envelope");
pub const UNCLOSED_FORMALS: Code = Code("unclosed-formals");
pub const NOT_A_TOKEN: Code = Code("not-a-token");
pub const MALFORMED_LINE: Code = Code("malformed-line");
pub const MALFORMED_TIMESCALE: Code = Code("malformed-timescale");
pub const MALFORMED_DRIVE: Code = Code("malformed-unconnected-drive");
pub const PRAGMA_WITHOUT_NAME: Code = Code("pragma-without-name");
pub const REDEFINED_DIRECTIVE: Code = Code("redefined-directive");

/// Emitted when an undefined macro reference is encountered during expansion.
pub(crate) fn undefined_macro(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(UNDEFINED_MACRO, at, format!("{name} is not defined"))
        .pointing("not defined here")
        .note("the reference stands as written")
}

/// Emitted when a macro defined with formals is invoked without an argument list.
pub(crate) fn missing_argument_list(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MISSING_ARGUMENT_LIST,
        at,
        format!("{name} takes an argument list"),
    )
    .pointing("no argument list")
    .note("a default cannot stand in: the list is what makes it a call")
}

/// Emitted when a macro call provides more actual arguments than formal parameters.
pub(crate) fn too_many_arguments(name: &str, formals: usize, given: usize, at: Span) -> Diagnostic {
    Diagnostic::error(
        TOO_MANY_ARGUMENTS,
        at,
        format!("{name} takes {formals} argument(s), and is given {given}"),
    )
    .pointing(format!("{given} given, {formals} taken"))
    .note("the extra arguments are dropped")
}

/// Emitted when a required formal parameter is omitted and has no default value.
pub(crate) fn missing_argument(name: &str, formal: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MISSING_ARGUMENT,
        at,
        format!("{name} is not given an argument for `{formal}`"),
    )
    .pointing(format!("`{formal}` has no argument and no default"))
    .note("it expands to nothing")
}

/// Emitted when macro expansion encounters a recursive self-reference.
pub(crate) fn recursive_macro(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        RECURSIVE_MACRO,
        at,
        format!("{name} is already being expanded"),
    )
    .pointing("reaches itself")
    .note("the reference stands as written, because substituting again cannot terminate")
}

/// Emitted when a stringification quote (`` `\" ``) is not closed before the end of the body.
pub(crate) fn unclosed_stringification(at: Span) -> Diagnostic {
    Diagnostic::error(
        UNCLOSED_STRINGIFICATION,
        at,
        "this `\" is never closed".to_string(),
    )
    .pointing("never closed")
    .note("the text to the end of the body is quoted")
}

/// Emitted when the token-pasting operator (``` `` ```) lacks an operand on one side.
///
/// A warning: the standard defines ``` `` ``` only as joining the tokens on
/// either side, and says nothing of one without them, which other tools
/// accept.
pub(crate) fn paste_without_operand(at: Span) -> Diagnostic {
    Diagnostic::warning(
        PASTE_WITHOUT_OPERAND,
        at,
        "this `` has nothing on one side of it".to_string(),
    )
    .pointing("nothing to fuse")
    .note("the operator is dropped, and what is on the other side stands")
}

/// Emitted when a block comment a paste opens, `` /``* ``, is not closed by
/// a `` *``/ `` before the end of the body.
pub(crate) fn unclosed_comment(at: Span) -> Diagnostic {
    Diagnostic::error(
        UNCLOSED_COMMENT,
        at,
        "this pasted /* is never closed".to_string(),
    )
    .pointing("never closed")
    .note("the text to the end of the body is the comment")
}

/// Emitted when an `` `include `` directive contains an empty target filename.
pub(crate) fn include_without_name(at: Span) -> Diagnostic {
    Diagnostic::error(
        INCLUDE_WITHOUT_NAME,
        at,
        "this `include names no file".to_string(),
    )
    .pointing("the name is empty")
    .note("it expands to nothing")
}

/// Emitted when an included file cannot be located on the search paths.
pub(crate) fn include_not_found(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(INCLUDE_NOT_FOUND, at, format!("cannot find `{name}`"))
        .pointing("nothing on the include path holds it")
        .note("the directive expands to nothing")
}

/// Emitted when the file an include names is there but cannot be read.
pub(crate) fn include_unreadable(name: &str, path: &Path, err: &io::Error, at: Span) -> Diagnostic {
    Diagnostic::error(INCLUDE_NOT_FOUND, at, format!("cannot read `{name}`"))
        .pointing(format!("found as {}", path.display()))
        .note(err.to_string())
        .note("the directive expands to nothing")
}

/// Emitted when no directory holds an included file, and more than one
/// file's path ends in its name.
pub(crate) fn include_ambiguous(name: &str, found: &[PathBuf], at: Span) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(
        INCLUDE_AMBIGUOUS,
        at,
        format!("`{name}` could be any of {} files", found.len()),
    )
    .pointing("no include directory holds it");
    for path in found {
        diagnostic = diagnostic.note(format!("could be {}", path.display()));
    }
    diagnostic.note(
        "the directive expands to nothing; name more of the path, or add an include directory",
    )
}

/// Emitted when an `` `include `` directive attempts to include an already active file.
pub(crate) fn include_cycle(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        INCLUDE_CYCLE,
        at,
        format!("`{name}` is already open above this point"),
    )
    .pointing("includes itself")
    .note("following it cannot terminate, so the directive expands to nothing")
}

/// Emitted when `` `include `` nesting exceeds the maximum allowed depth.
pub(crate) fn include_too_deep(name: &str, limit: usize, at: Span) -> Diagnostic {
    Diagnostic::error(
        INCLUDE_TOO_DEEP,
        at,
        format!("`{name}` is more than {limit} includes deep"),
    )
    .pointing(format!("more than {limit} deep"))
    .note("the directive expands to nothing")
}

/// Emitted when an `` `ifdef `` or `` `elsif `` directive has no identifier argument.
pub(crate) fn conditional_without_name(at: Span) -> Diagnostic {
    Diagnostic::error(
        CONDITIONAL_WITHOUT_NAME,
        at,
        "this conditional tests no name".to_string(),
    )
    .pointing("no name to test")
    .note("the name is the whole of the condition, so the branch is never taken")
}

/// Emitted when the name a conditional in a macro body tests, substituted
/// or pasted from an argument, is not one identifier.
pub(crate) fn conditional_not_a_name(made: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        CONDITIONAL_NOT_A_NAME,
        at,
        format!("this conditional tests `{made}`, which is not a name"),
    )
    .pointing("not a name")
    .note("the name is the whole of the condition, so the branch is never taken")
}

/// Emitted when the parenthesised expression a conditional tests does not
/// read as names joined by `!`, `&&`, `||`, `->` and `<->`.
pub(crate) fn malformed_condition(problem: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MALFORMED_CONDITION,
        at,
        "this conditional's expression is malformed".to_string(),
    )
    .pointing(problem)
    .note("the branch is never taken")
}

/// Emitted when a conditional region lacks a closing `` `endif ``.
pub(crate) fn unclosed_conditional(at: Span) -> Diagnostic {
    Diagnostic::error(
        UNCLOSED_CONDITIONAL,
        at,
        "this conditional is never closed".to_string(),
    )
    .pointing("opened here, never closed")
    .note("the region runs to the end of the text it is in")
}

/// Emitted when an `` `endif ``, `` `else ``, or `` `elsif `` appears without a matching opening directive.
pub(crate) fn stray_conditional(directive: &str, at: Span) -> Diagnostic {
    Diagnostic::error(STRAY_CONDITIONAL, at, format!("{directive} closes nothing"))
        .pointing("no region above it")
        .note("it is consumed, like any other directive")
}

/// Emitted when an `` `elsif `` or `` `else `` follows a region's `` `else ``.
pub(crate) fn branch_after_else(directive: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        BRANCH_AFTER_ELSE,
        at,
        format!("{directive} follows this region's `else"),
    )
    .pointing("after the `else`")
    .note("the branch is never taken: the `else` is, whenever those before it are not")
}

/// Emitted when an encrypted envelope has no `` `pragma protect end_protected ``.
pub(crate) fn unclosed_envelope(at: Span) -> Diagnostic {
    Diagnostic::error(
        UNCLOSED_ENVELOPE,
        at,
        "this encrypted envelope is never closed".to_string(),
    )
    .pointing("opened here, never closed")
    .note("the rest of the file is taken as ciphertext")
}

/// Emitted when a `` `define ``'s list of formal arguments has no `)`.
pub(crate) fn unclosed_formals(at: Span) -> Diagnostic {
    Diagnostic::error(
        UNCLOSED_FORMALS,
        at,
        "this `define's formal arguments are never closed".to_string(),
    )
    .pointing("opened here, never closed")
    .note("the rest of the file is taken as the formals")
}

/// Emitted for text the lexer could not read as a token, in the file or in a
/// macro's body.
pub(crate) fn not_a_token(text: &str, at: Span) -> Diagnostic {
    let (message, note) = match text.starts_with('"') {
        true => (
            "this string is not closed on its line".to_string(),
            "a string ends on the line it starts, even in a macro's body",
        ),
        false => (
            format!("`{text}` is not a SystemVerilog token"),
            "it is kept as written",
        ),
    };
    Diagnostic::error(NOT_A_TOKEN, at, message)
        .pointing("not a token")
        .note(note)
}

/// Emitted when a `` `timescale `` is not a unit and a precision, each 1, 10
/// or 100 of a time unit, the precision no coarser.
pub(crate) fn malformed_timescale(problem: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MALFORMED_TIMESCALE,
        at,
        "`timescale takes a unit and a precision, each 1, 10 or 100 of s, ms, us, ns, ps or fs, the precision no coarser".to_string(),
    )
    .pointing(problem)
    .note("it is kept as written")
}

/// Emitted when an `` `unconnected_drive `` is given anything but `pull0`
/// or `pull1`, or a `` `nounconnected_drive `` anything at all.
pub(crate) fn malformed_drive(ty: DirectiveType, problem: &str, at: Span) -> Diagnostic {
    let message = match ty {
        DirectiveType::UnconnectedDrive => "`unconnected_drive takes `pull0` or `pull1`",
        _ => "`nounconnected_drive takes no operand",
    };
    Diagnostic::error(MALFORMED_DRIVE, at, message.to_string())
        .pointing(problem)
        .note("it is kept as written")
}

/// Emitted when a `` `line `` does not have its three operands.
pub(crate) fn malformed_line(problem: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        MALFORMED_LINE,
        at,
        "`line takes a line number, a file name in quotes and a level of 0, 1 or 2".to_string(),
    )
    .pointing(problem)
    .note("it is kept as written")
}

/// Emitted when a `` `pragma `` has no name after it.
pub(crate) fn pragma_without_name(at: Span) -> Diagnostic {
    Diagnostic::error(
        PRAGMA_WITHOUT_NAME,
        at,
        "`pragma takes the name of a pragma".to_string(),
    )
    .pointing("no name")
    .note("it is kept as written")
}

/// Emitted when a `` `define `` names a macro after a compiler directive.
pub(crate) fn redefined_directive(name: &str, at: Span) -> Diagnostic {
    Diagnostic::error(
        REDEFINED_DIRECTIVE,
        at,
        format!("`{name} is a compiler directive, and cannot be defined as a macro"),
    )
    .pointing("a directive's name")
    .note(format!("`{name} still means the directive"))
}

#[cfg(test)]
mod tests {
    const ALL: &[super::Code] = &[
        super::UNDEFINED_MACRO,
        super::MISSING_ARGUMENT_LIST,
        super::TOO_MANY_ARGUMENTS,
        super::MISSING_ARGUMENT,
        super::RECURSIVE_MACRO,
        super::UNCLOSED_STRINGIFICATION,
        super::PASTE_WITHOUT_OPERAND,
        super::UNCLOSED_COMMENT,
        super::INCLUDE_WITHOUT_NAME,
        super::INCLUDE_NOT_FOUND,
        super::INCLUDE_AMBIGUOUS,
        super::INCLUDE_CYCLE,
        super::INCLUDE_TOO_DEEP,
        super::CONDITIONAL_WITHOUT_NAME,
        super::UNCLOSED_CONDITIONAL,
        super::STRAY_CONDITIONAL,
        super::BRANCH_AFTER_ELSE,
        super::UNCLOSED_ENVELOPE,
        super::UNCLOSED_FORMALS,
        super::NOT_A_TOKEN,
        super::MALFORMED_LINE,
        super::PRAGMA_WITHOUT_NAME,
        super::REDEFINED_DIRECTIVE,
    ];

    #[test]
    fn every_code_is_distinct() {
        let mut seen: Vec<&str> = ALL.iter().map(|code| code.as_str()).collect();
        seen.sort_unstable();
        let count = seen.len();
        seen.dedup();
        assert_eq!(seen.len(), count, "two diagnostics share a code");
    }

    #[test]
    fn a_code_is_a_lowercase_dashed_word() {
        for code in ALL {
            let text = code.as_str();
            assert!(
                !text.is_empty()
                    && text
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'-'),
                "{text:?} is not written the way the others are"
            );
        }
    }
}

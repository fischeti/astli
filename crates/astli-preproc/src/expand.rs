//! Full macro expansion and substitution engine.
//!
//! This module performs full preprocessor expansion:
//! - Follows `` `include `` directives recursively.
//! - Evaluates conditional regions against the active [`MacroTable`].
//! - Substitutes macro calls, expanding actual arguments and default values.
//! - Handles macro operators: stringification (`` `\" ``) and token pasting (``` `` ```).
//! - Places each token's [`Span`] through the expansion that produced it.

use std::rc::Rc;

use rustc_hash::FxHashMap;

use astli_text::{Diagnostic, Expansion, ExpansionId, Origins, Reader, SourceId, Span};

use super::build::{Build, Resolved};
use super::conditional::{self, Branch, Taken};
use super::diagnostics;
use super::directive::{Directive, DirectiveType, IncludePath, MacroDef, Operands};
use super::include::MAX_DEPTH;
use super::macros::{self, Entry, MacroRef, MacroTable, key};
use super::session::Lexed;
use super::tokens::{Input, TokenId, TokenSpan};
use astli_syntax::{SyntaxKind, SyntaxKind::*, Token};

/// An expanded token: its kind, and its span as placed by the expansion
/// that produced it, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpandedToken {
    pub kind: SyntaxKind,
    pub span: Span,
}

/// Result of full preprocessor expansion.
#[derive(Debug, Clone)]
pub struct Expanded {
    /// Resulting stream of expanded tokens.
    pub tokens: Vec<ExpandedToken>,
    /// Macro table in effect at the conclusion of expansion.
    pub macros: MacroTable,
    /// Diagnostics emitted during expansion.
    pub diagnostics: Vec<Diagnostic>,
    /// Each macro call a file writes, the unit's or a header's, in the order
    /// they were expanded: the outermost calls, since one a body or an
    /// argument writes is placed by the call around it. A built-in is one;
    /// a call that records no [`Expansion`] is not.
    pub calls: Vec<ExpansionId>,
    /// The bodies of the branches expansion did not take, as written, in the
    /// order it passed them. A branch in a macro body is decided per call and
    /// is not here. A header included twice is a file each time, so each
    /// inclusion has its own.
    pub skipped: Vec<Span>,
}

impl Expanded {
    /// The call written in `file` whose span holds the byte at `offset`, one
    /// that writes nothing too. Where a call's arguments follow a macro that
    /// takes none, the call around them is found, as the first expanded.
    pub fn call_at(&self, origins: &Origins, file: SourceId, offset: u32) -> Option<ExpansionId> {
        self.calls.iter().copied().find(|&id| {
            let call = origins.expansion(id).call;
            call.src_id == file && call.start <= offset && offset < call.end
        })
    }

    /// The tokens `call` wrote, the expansions of the calls inside it
    /// included, which [`render`] writes out. A call that builds an
    /// `` `include ``'s name wrote nothing, since its tokens became the name.
    pub fn written_by(&self, origins: &Origins, call: ExpansionId) -> Vec<ExpandedToken> {
        (self.tokens.iter().copied())
            .filter(|token| {
                origins
                    .placed_through(token.span.src_id)
                    .any(|id| id == call)
            })
            .collect()
    }
}

/// Binding of a formal parameter for a macro invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// Parameter bound to an actual argument provided at the call site.
    Actual(TokenSpan),
    /// Parameter using its default value from the macro definition.
    Default(TokenSpan),
    /// Unsupplied parameter with no default value (expands to nothing).
    Nothing,
}

/// The formals a walk resolves a name to: those of the macro whose body it
/// reads, with the scope its call is written in behind them.
#[derive(Debug, Clone, Copy)]
struct Scope<'f> {
    /// The current body's formals, each with what it is bound to.
    args: &'f [(TokenId, Bound)],
    /// The scope the call is written in, where an argument resolves.
    caller: Option<&'f Scope<'f>>,
    /// How many macros were being expanded where the call is written. Its
    /// arguments are expanded with only those active, so an argument may
    /// call the macro it is passed to, as in `` `MIN(`MIN(a, b), c) ``.
    depth: usize,
}

impl Scope<'static> {
    /// No formal: a file's text, or text whose formals are substituted.
    const NONE: Scope<'static> = Scope {
        args: &[],
        caller: None,
        depth: 0,
    };
}

/// How a walk reads the text in its range: which formals its names
/// resolve to, and which expansion places what it emits. The two differ
/// for an argument, which resolves where the call is written but is placed
/// by the body it is substituted into.
#[derive(Debug, Clone, Copy)]
struct Frame<'f> {
    scope: Scope<'f>,
    /// The expansion that places the text, if a macro's.
    from: Option<ExpansionId>,
    /// Whether the text is a definition a macro body writes, whose macros
    /// are not expanded until it is used.
    defining: bool,
}

impl Frame<'static> {
    /// Text a file holds, outside any macro.
    const FILE: Frame<'static> = Frame {
        scope: Scope::NONE,
        from: None,
        defining: false,
    };
}

impl<'f> Frame<'f> {
    /// The body of a macro called in this frame, its formals bound to
    /// `args`, placed by the expansion `id`.
    fn body(&'f self, args: &'f [(TokenId, Bound)], id: ExpansionId, depth: usize) -> Frame<'f> {
        Frame {
            scope: Scope {
                args,
                caller: Some(&self.scope),
                depth,
            },
            from: Some(id),
            defining: false,
        }
    }

    /// An argument this frame's body substitutes: its names resolve where
    /// the call is written, and it is placed by this expansion.
    fn argument(&self) -> Frame<'f> {
        Frame {
            scope: self.scope.caller.copied().unwrap_or(Scope::NONE),
            from: self.from,
            defining: self.defining,
        }
    }

    /// Text this frame's expansion places that names no formal: a default,
    /// written beside its formal rather than in the body, or a call a paste
    /// built from text already substituted.
    fn without_formals(&self) -> Frame<'f> {
        Frame {
            scope: Scope::NONE,
            from: self.from,
            defining: self.defining,
        }
    }

    /// The definition this frame's body writes, substituted but with no
    /// macro in it expanded.
    fn defining(&self) -> Frame<'f> {
        Frame {
            defining: true,
            ..*self
        }
    }

    /// Whether the text is substitution text: a macro's body, or an
    /// argument or default the body places. All of it is read as a body
    /// is, wherever it was written: its comments are dropped, ` `` ` and
    /// `` `" `` act, and a directive in it ends at a continuation and is
    /// not kept as trivia.
    fn in_body(&self) -> bool {
        self.from.is_some()
    }

    /// The expansion placing substitution text, which only text
    /// [`in_body`](Self::in_body) has.
    fn expansion(&self) -> ExpansionId {
        self.from.expect("only asked of substitution text")
    }

    /// Whether a token the lexer cannot read is reported where its text
    /// is written rather than here: a body's or a default's where the
    /// macro is defined, and an argument's at the call, since its formal
    /// may be substituted any number of times, or none.
    fn reported_where_written(&self) -> bool {
        self.in_body()
    }
}

/// Expands a complete file starting from `table`.
pub(super) fn file(
    origins: &mut Origins,
    lexed: &mut Lexed,
    build: &Build,
    reader: &dyn Reader,
    file: SourceId,
    table: MacroTable,
) -> Expanded {
    let mut expander = Expander::new(origins, lexed, build, reader, table);
    let tokens = expander.lex(file);
    expander.out.reserve(tokens.len());
    expander.expand_range(TokenSpan::new(file, 0, tokens.len() as u32), &Frame::FILE);
    expander.finish()
}

struct Expander<'a> {
    origins: &'a mut Origins,
    build: &'a Build,
    reader: &'a dyn Reader,
    lexed: &'a mut Lexed,
    table: MacroTable,
    out: Vec<ExpandedToken>,
    diags: Vec<Diagnostic>,
    active: Vec<TokenId>,
    calls: Vec<ExpansionId>,
    skipped: Vec<Span>,
    /// Each file's valid `` `line `` directives, in order.
    renumbered: FxHashMap<SourceId, Vec<Renumbered>>,
    /// Whether the last token emitted is a `` `name `` left unexpanded for
    /// the paste right after it, in case the paste builds a longer name.
    unexpanded_name: bool,
}

/// What a `` `line `` says about the lines after it, for `` `__LINE__ `` and
/// `` `__FILE__ ``. Diagnostics still report where the text physically is.
struct Renumbered {
    /// The physical line after the directive.
    from: u32,
    /// The number that line is given.
    number: u32,
    /// The file name, as its string literal.
    file: String,
}

impl<'a> Expander<'a> {
    fn new(
        origins: &'a mut Origins,
        lexed: &'a mut Lexed,
        build: &'a Build,
        reader: &'a dyn Reader,
        table: MacroTable,
    ) -> Expander<'a> {
        Expander {
            origins,
            build,
            reader,
            lexed,
            table,
            out: Vec::new(),
            diags: Vec::new(),
            active: Vec::new(),
            calls: Vec::new(),
            skipped: Vec::new(),
            renumbered: FxHashMap::default(),
            unexpanded_name: false,
        }
    }

    fn finish(self) -> Expanded {
        Expanded {
            tokens: self.out,
            macros: self.table,
            diagnostics: self.diags,
            calls: self.calls,
            skipped: self.skipped,
        }
    }

    /// The bytes of `span`, as placed by `frame`'s expansion.
    fn placed(&mut self, span: TokenSpan, tokens: &[Token], frame: &Frame) -> Span {
        self.origins.through(span.bytes(tokens), frame.from)
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.diags.push(diagnostic);
    }

    fn lex(&mut self, file: SourceId) -> Rc<[Token]> {
        if let Some(tokens) = self.lexed.get(&file) {
            return Rc::clone(tokens);
        }
        let tokens: Rc<[Token]> = astli_syntax::tokenize(self.origins.text(file)).into();
        self.lexed.insert(file, Rc::clone(&tokens));
        tokens
    }

    fn tokens(&self, file: SourceId) -> Rc<[Token]> {
        Rc::clone(
            self.lexed
                .get(&file)
                .expect("file must be lexed before token access"),
        )
    }

    fn text_at(&self, at: TokenId) -> &str {
        let token = self.lexed[&at.src_id][at.index as usize];
        token.text(self.origins.text(at.src_id))
    }

    fn expand_range(&mut self, span: TokenSpan, frame: &Frame) {
        let tokens = self.tokens(span.src_id);
        let mut at = span.start;
        while at < span.end {
            at = self.step(&tokens, span.with(at..span.end), frame);
        }
    }

    fn step(&mut self, tokens: &[Token], rest: TokenSpan, frame: &Frame) -> u32 {
        let at = rest.start;
        let kind = tokens[at as usize].kind;

        // Skip comments inside macro bodies during substitution (IEEE 1800-2023 §22.5.1).
        if kind.is_trivia() && kind != WHITESPACE && frame.in_body() {
            return at + 1;
        }

        match kind {
            LINE_CONTINUATION if frame.in_body() => {
                let token = tokens[at as usize];
                self.push(
                    WHITESPACE,
                    Span::new(rest.src_id, token.start + 1, token.end),
                    frame.from,
                );
                at + 1
            }
            MACRO_QUOTE if frame.in_body() => self.stringify(tokens, rest, frame),
            MACRO_PASTE if frame.in_body() => self.paste(tokens, rest, frame),
            TICK_IDENT if frame.defining => {
                self.emit(tokens, rest.at(at), frame);
                at + 1
            }
            TICK_IDENT if self.continues_name(tokens, rest) => {
                let (end, right) =
                    self.aside(|expander| expander.directive_or_reference(tokens, rest, frame));
                self.join_name(right);
                end
            }
            TICK_IDENT => self.directive_or_reference(tokens, rest, frame),
            // The lexer takes an envelope to the end of the file if nothing
            // closes it, which is worth saying.
            ENVELOPE => {
                let token = tokens[at as usize];
                if !closed(token.text(self.origins.text(rest.src_id))) {
                    let opener = TokenSpan::new(rest.src_id, at, at + 1);
                    let at = self.placed(opener, tokens, frame);
                    self.report(diagnostics::unclosed_envelope(at));
                }
                self.emit(tokens, rest.at(at), frame);
                at + 1
            }
            _ => match self.bound(rest.at(at), frame) {
                Some(bound) => {
                    self.substitute(bound, frame);
                    at + 1
                }
                None => {
                    self.emit(tokens, rest.at(at), frame);
                    at + 1
                }
            },
        }
    }

    fn directive_or_reference(&mut self, tokens: &[Token], rest: TokenSpan, frame: &Frame) -> u32 {
        let at = rest.start;
        let input = Input::new(rest.src_id, self.origins.text(rest.src_id), tokens);
        match DirectiveType::lookup(input.text(at)) {
            Some(DirectiveType::Ifdef | DirectiveType::Ifndef) => {
                self.conditional(tokens, rest, frame)
            }
            Some(name) => {
                // A body's lines are what its continuations separate, so a
                // directive there ends at the next one.
                let line = match frame.in_body() {
                    true => (at..rest.end)
                        .find(|&next| tokens[next as usize].kind == LINE_CONTINUATION)
                        .unwrap_or(rest.end),
                    false => input.len(),
                };
                let line = Input {
                    tokens: &tokens[..line as usize],
                    ..input
                };
                let directive = super::directive::parse(name, &line, at);
                let end = directive.tokens.end.min(rest.end).max(at + 1);
                match name {
                    DirectiveType::Define | DirectiveType::Undef
                        if self.substitutes(tokens, directive.tokens, frame) =>
                    {
                        self.substituted_definition(tokens, &directive, frame)
                    }
                    _ => self.directive(&directive, frame),
                }
                end
            }
            // The first piece of a name a paste builds, looked up once whole.
            None if frame.in_body() && pasted_onto(tokens, at + 1, rest.end) => {
                self.emit(tokens, rest.at(at), frame);
                self.unexpanded_name = true;
                at + 1
            }
            None => {
                let reference = macros::parse(&input, at, rest.end, &self.table);
                let end = reference.tokens.end;
                self.reference(&reference, frame);
                end
            }
        }
    }

    /// Whether the `` `name `` that starts `rest` is written right after a
    /// name, as in `` u_`__LINE__ ``, so that what it expands to may continue
    /// that name. The standard joins tokens only with ` `` `, but the tools
    /// such code is written for read the two as one, and macros rely on it
    /// to give each instance they write a name of its own.
    fn continues_name(&self, tokens: &[Token], rest: TokenSpan) -> bool {
        let token = tokens[rest.start as usize];
        let written = self
            .origins
            .spelled(Span::new(rest.src_id, token.start, token.end));
        !pasted_onto(tokens, rest.start + 1, rest.end)
            && self.out.last().is_some_and(|left| {
                let left_written = self.origins.spelled(left.span);
                (left.kind == IDENT || left.kind.is_keyword())
                    && left_written.src_id == written.src_id
                    && left_written.end == written.start
            })
    }

    /// Writes `right`, what a `` `name `` written right after a name expanded
    /// to, joining its first token onto that name if the two read as one.
    fn join_name(&mut self, mut right: Vec<ExpandedToken>) {
        let joins = match (self.out.last(), right.first()) {
            (Some(left), Some(first)) => pastes(
                self.origins.slice(left.span),
                self.origins.slice(first.span),
            ),
            _ => false,
        };
        if joins {
            let left = self.out.pop().expect("a name to join onto");
            let first = right.remove(0);
            let fused = format!(
                "{}{}",
                self.origins.slice(left.span),
                self.origins.slice(first.span)
            );
            let from = self.origins.placed_by(first.span.src_id);
            self.push_lexed(fused, from);
        }
        self.out.append(&mut right);
    }

    /// Writes the tokens `text` lexes to, which no file holds, as placed by
    /// `from`.
    fn push_lexed(&mut self, text: String, from: Option<ExpansionId>) {
        let file = self.origins.add_synthesised(text);
        for token in astli_syntax::tokenize(self.origins.text(file)) {
            if token.kind != EOF {
                self.push(token.kind, Span::new(file, token.start, token.end), from);
            }
        }
    }

    /// Whether a directive in a macro body names one of its formals or
    /// holds an operator, so that its text is only known substituted.
    fn substitutes(&self, tokens: &[Token], directive: TokenSpan, frame: &Frame) -> bool {
        frame.in_body()
            && (directive.start + 1..directive.end).any(|at| {
                matches!(tokens[at as usize].kind, MACRO_PASTE | MACRO_QUOTE)
                    || self.bound(directive.at(at), frame).is_some()
            })
    }

    /// Applies a `` `define `` or `` `undef `` a macro body writes, as its
    /// text reads once substituted: a definition can take the outer macro's
    /// arguments, or a name pasted from them. No macro in it is expanded,
    /// since a definition's body is expanded where it is used. The text is
    /// new, so it is synthesised and read as a directive again.
    fn substituted_definition(&mut self, tokens: &[Token], directive: &Directive, frame: &Frame) {
        let span = directive.tokens;
        let (_, out) = self.aside(|expander| {
            expander.expand_range(span.with(span.start + 1..span.end), &frame.defining())
        });
        // An argument may run over lines, which would end the directive
        // early; its extent is the body's line, already fixed.
        let text = format!(
            "{} {}",
            tokens[span.start as usize].text(self.origins.text(span.src_id)),
            render(self.origins, &out).trim_start().replace('\n', " "),
        );
        let file = self.origins.add_synthesised(text);
        let synthesised = self.lex(file);
        let input = Input::new(file, self.origins.text(file), &synthesised);
        let directive = super::directive::parse(directive.ty, &input, 0);
        self.directive(&directive, frame);
    }

    fn conditional(&mut self, tokens: &[Token], rest: TokenSpan, frame: &Frame) -> u32 {
        let region = conditional::region(
            &Input::new(rest.src_id, self.origins.text(rest.src_id), tokens),
            rest.start,
            rest.end,
        );
        for branch in &region.branches {
            if branch.taken == Taken::Never {
                let at = self.placed(branch.directive, tokens, frame);
                self.report(diagnostics::conditional_without_name(at));
            }
        }
        // A region reads to its `` `endif `` whatever comes after its
        // `` `else ``, so each branch there is one of its own, and dead.
        let after_else = (region.branches.iter())
            .position(|branch| branch.taken == Taken::Otherwise)
            .map_or(region.branches.len(), |at| at + 1);
        for branch in &region.branches[after_else..] {
            let directive = branch.directive;
            let written = self.text_at(directive.at(directive.start)).to_string();
            let at = self.placed(directive, tokens, frame);
            self.report(diagnostics::branch_after_else(&written, at));
        }
        // An envelope holds what it was encrypted from, which may be the
        // `` `endif ``: vendors encrypt a file's body to its end.
        let enveloped = (rest.start..rest.end).any(|at| tokens[at as usize].kind == ENVELOPE);
        if !region.closed && !enveloped {
            let opener = region.branches[0].directive;
            let at = self.placed(opener, tokens, frame);
            self.report(diagnostics::unclosed_conditional(at));
        }

        let mut chosen = None;
        for (at, branch) in region.branches.iter().enumerate() {
            let (taken, body) = match (branch.taken, frame.in_body()) {
                (Taken::Defined(name) | Taken::Undefined(name), true) => {
                    self.substituted(tokens, branch, name, frame)
                }
                (
                    Taken::Expression {
                        tokens: expression,
                        negated,
                    },
                    _,
                ) => {
                    let input = Input::new(rest.src_id, self.origins.text(rest.src_id), tokens);
                    let holds = conditional::evaluate(&input, expression, |name| {
                        self.table.get(name).is_some()
                    });
                    match holds {
                        Ok(holds) => (holds != negated, branch.body),
                        Err(problem) => {
                            let at = self.placed(expression, tokens, frame);
                            self.report(diagnostics::malformed_condition(problem, at));
                            (false, branch.body)
                        }
                    }
                }
                _ => (self.is_taken(branch), branch.body),
            };
            if taken {
                self.expand_range(body, frame);
                chosen = Some(at);
                break;
            }
        }
        if !frame.in_body() {
            for (at, branch) in region.branches.iter().enumerate() {
                if chosen != Some(at) && !branch.body.is_empty() {
                    self.skipped.push(branch.body.bytes(tokens));
                }
            }
        }
        region.tokens.end
    }

    /// Whether a branch in a macro body is taken, and its body. The name it
    /// tests is the one its tokens make once substituted, so a body tests
    /// an argument's name, or one pasted from it, as in `` `ifdef D``arg ``.
    /// One that makes no name is never taken.
    fn substituted(
        &mut self,
        tokens: &[Token],
        branch: &Branch,
        name: TokenId,
        frame: &Frame,
    ) -> (bool, TokenSpan) {
        let body = branch.body;
        let mut end = name.index + 1;
        while pasted_onto(tokens, end, body.end) && after_pastes(tokens, end, body.end) < body.end {
            end = after_pastes(tokens, end, body.end) + 1;
        }
        let (_, out) =
            self.aside(|expander| expander.expand_range(body.with(name.index..end), frame));
        let written: Vec<_> = out.iter().filter(|token| !token.kind.is_trivia()).collect();
        let body = body.with(end..body.end);
        let tested = match written.as_slice() {
            [] => {
                let at = self.placed(body.with(branch.directive.start..end), tokens, frame);
                self.report(diagnostics::conditional_without_name(at));
                return (false, body);
            }
            [token] if matches!(token.kind, IDENT | ESCAPED_IDENT) => {
                self.origins.slice(token.span).to_string()
            }
            _ => {
                let made = render(self.origins, &out);
                let at = self.placed(body.with(branch.directive.start..end), tokens, frame);
                self.report(diagnostics::conditional_not_a_name(made.trim(), at));
                return (false, body);
            }
        };
        let defined = self.table.get(&tested).is_some();
        (defined == matches!(branch.taken, Taken::Defined(_)), body)
    }

    fn is_taken(&self, branch: &Branch) -> bool {
        match branch.taken {
            Taken::Defined(name) => self.table.get(self.text_at(name)).is_some(),
            Taken::Undefined(name) => self.table.get(self.text_at(name)).is_none(),
            Taken::Otherwise => true,
            Taken::Never | Taken::Expression { .. } => false,
        }
    }

    fn directive(&mut self, directive: &Directive, frame: &Frame) {
        use DirectiveType::*;

        let file = directive.tokens.src_id;
        let tokens = self.tokens(file);
        self.table.apply(
            &Input::new(file, self.origins.text(file), &tokens),
            directive,
        );

        if let (Line, Operands::Unparsed(operands)) = (directive.ty, &directive.operands) {
            self.renumber(&tokens, directive, *operands, frame);
        }
        match (directive.ty, &directive.operands) {
            (FileName | LineNumber, _) => self.builtin(&tokens, directive, frame),
            (Include, Operands::Include(path)) => self.include(directive, path, frame),
            (Elsif | Else | Endif, _) => {
                let written = self.text_at(directive.tokens.at(directive.tokens.start));
                let written = written.to_string();
                let at = self.placed(directive.tokens, &tokens, frame);
                self.report(diagnostics::stray_conditional(&written, at));
            }
            (ty, _) if ty.survives_expansion() => self.kept(&tokens, directive, frame),
            _ => {}
        }
        let problems = super::directive::problems(
            &Input::new(file, self.origins.text(file), &tokens),
            directive,
        );
        for (span, problem) in problems {
            let at = self.placed(span, &tokens, frame);
            self.report(problem.diagnostic(at));
        }
        self.trailing(&tokens, directive, frame);
    }

    /// Emits `directive` as trivia, with the macros in its operands expanded
    /// since their definitions are not kept. One a macro writes is dropped:
    /// its text would carry the body's line continuations.
    fn kept(&mut self, tokens: &[Token], directive: &Directive, frame: &Frame) {
        if frame.in_body() {
            return;
        }
        let written = super::directive::trim(tokens, directive.tokens.range());
        let (_, mut out) = self.aside(|this| {
            this.emit(tokens, directive.tokens.at(written.start), frame);
            this.expand_range(directive.tokens.with(written.start + 1..written.end), frame);
        });
        for token in &mut out {
            if !token.kind.is_trivia() {
                token.kind = DIRECTIVE_TRIVIA;
            }
        }
        self.out.append(&mut out);
    }

    fn trailing(&mut self, tokens: &[Token], directive: &Directive, frame: &Frame) {
        if frame.in_body() {
            return;
        }
        let operands = super::directive::trim(tokens, directive.tokens.range());
        for at in operands.end..directive.tokens.end {
            if tokens[at as usize].kind.is_trivia() {
                self.emit(tokens, directive.tokens.at(at), frame);
            }
        }
    }

    fn include(&mut self, directive: &Directive, path: &IncludePath, frame: &Frame) {
        let tokens = self.tokens(directive.tokens.src_id);
        let at = self.placed(directive.tokens, &tokens, frame);
        let site = self.origins.reported_at(at);

        let (name, angle) = match path {
            IncludePath::Quoted(at) => (unquote(self.text_at(*at)).to_string(), false),
            IncludePath::Angle(span) => (
                self.origins.slice(span.bytes(&tokens)).trim().to_string(),
                true,
            ),
            IncludePath::Expanded(span) => {
                let (_, expanded) = self.aside(|expander| expander.expand_range(*span, frame));
                let text = render(self.origins, &expanded);
                let text = text.trim();
                match text
                    .strip_prefix('<')
                    .and_then(|rest| rest.strip_suffix('>'))
                {
                    Some(inner) => (inner.trim().to_string(), true),
                    None => (unquote(text).to_string(), false),
                }
            }
        };
        if name.is_empty() {
            return self.report(diagnostics::include_without_name(at));
        }
        if self.origins.include_depth(site.src_id) >= MAX_DEPTH {
            return self.report(diagnostics::include_too_deep(&name, MAX_DEPTH, at));
        }

        // Kept when nothing is opened, so that what reads the expansion
        // knows text is missing there, and a compiler given the output can
        // look again.
        let path = match self.build.resolve(&name, angle, self.reader) {
            Resolved::Found(path) => path,
            Resolved::Ambiguous(found) => {
                self.kept(&tokens, directive, frame);
                return self.report(diagnostics::include_ambiguous(&name, &found, at));
            }
            Resolved::NotFound => {
                self.kept(&tokens, directive, frame);
                return self.report(diagnostics::include_not_found(&name, at));
            }
        };
        let text = match self.reader.read(&path).and_then(astli_text::within_limit) {
            Ok(text) => text,
            Err(err) => {
                self.kept(&tokens, directive, frame);
                return self.report(diagnostics::include_unreadable(&name, &path, &err, at));
            }
        };
        let named = (!angle).then_some(name.as_str());
        let Some(included) = (self.origins).add_included(path, text, site, named) else {
            return self.report(diagnostics::include_cycle(&name, at));
        };
        let tokens = self.lex(included);
        self.expand_range(
            TokenSpan::new(included, 0, tokens.len() as u32),
            &Frame::FILE,
        );
    }

    /// Records a valid `` `line `` for the built-in macros after it.
    fn renumber(
        &mut self,
        tokens: &[Token],
        directive: &Directive,
        operands: TokenSpan,
        frame: &Frame,
    ) {
        let file = directive.tokens.src_id;
        let input = Input::new(file, self.origins.text(file), tokens);
        if super::directive::line_problem(&input, operands).is_some() {
            return;
        }
        let mut words = operands.range().filter(|&at| !input.kind(at).is_trivia());
        let (Some(number), Some(name)) = (words.next(), words.next()) else {
            return;
        };
        let number = input.text(number).parse().unwrap_or(u32::MAX);
        let name = input.text(name).to_string();

        let span = self.placed(directive.tokens, tokens, frame);
        let reported = self.origins.reported_at(span);
        let line = self.origins.line_col(reported.src_id, reported.end).line;
        self.renumbered
            .entry(reported.src_id)
            .or_default()
            .push(Renumbered {
                from: line + 1,
                number,
                file: name,
            });
    }

    fn builtin(&mut self, tokens: &[Token], directive: &Directive, frame: &Frame) {
        let span = self.placed(directive.tokens, tokens, frame);
        let reported = self.origins.reported_at(span);
        let line = self.origins.line_col(reported.src_id, reported.start).line;
        let renumbered = self.renumbered.get(&reported.src_id).and_then(|records| {
            let before = records.partition_point(|record| record.from <= line);
            before.checked_sub(1).map(|at| &records[at])
        });

        let (kind, text) = match (directive.ty, renumbered) {
            (DirectiveType::FileName, Some(record)) => (STRING_LITERAL, record.file.clone()),
            (DirectiveType::FileName, None) => {
                let path = self.origins.path(reported.src_id);
                let name = path.map(|path| path.display().to_string());
                (STRING_LITERAL, format!("\"{}\"", name.unwrap_or_default()))
            }
            (_, Some(record)) => {
                let line = record.number.saturating_add(line - record.from);
                (INT_LITERAL, line.to_string())
            }
            (_, None) => (INT_LITERAL, line.to_string()),
        };

        let id = self.origins.expand(Expansion {
            name: span,
            call: span,
            def: None,
        });
        if frame.from.is_none() {
            self.calls.push(id);
        }
        let len = text.len() as u32;
        let file = self.origins.add_synthesised(text);
        self.push(kind, Span::new(file, 0, len), Some(id));
    }

    fn reference(&mut self, reference: &MacroRef, frame: &Frame) {
        let tokens = self.tokens(reference.tokens.src_id);
        let Some(Entry { def, .. }) = self.table.get(self.text_at(reference.name)) else {
            let name = self.text_at(reference.name).to_string();
            let at = self.placed(reference.tokens, &tokens, frame);
            self.report(diagnostics::undefined_macro(&name, at));
            return self.emit_verbatim(&tokens, reference, frame);
        };
        let def = def.clone();

        if self.active.contains(&def.name) {
            let name = self.text_at(reference.name).to_string();
            let at = self.placed(reference.tokens, &tokens, frame);
            self.report(diagnostics::recursive_macro(&name, at));
            return self.emit_verbatim(&tokens, reference, frame);
        }

        let Some(bindings) = self.bind(&def, reference, &tokens, frame) else {
            return self.emit_verbatim(&tokens, reference, frame);
        };
        if def.formals.is_some() && !frame.reported_where_written() {
            let args = reference.name.index + 1..reference.tokens.end;
            for at in reference.tokens.with(args).iter() {
                self.check_token(&tokens, at);
            }
        }

        let defined_in = self.tokens(def.tokens.src_id);
        let name = self.placed(reference.name.span(), &tokens, frame);
        let call = self.placed(reference.tokens, &tokens, frame);
        let id = self.origins.expand(Expansion {
            name,
            call,
            def: Some(def.tokens.bytes(&defined_in)),
        });
        if frame.from.is_none() {
            self.calls.push(id);
        }

        let depth = self.active.len();
        self.active.push(def.name);
        self.expand_range(def.body, &frame.body(&bindings, id, depth));
        self.active.pop();

        if def.formals.is_none() && reference.args.is_some() {
            self.expand_range(
                reference
                    .tokens
                    .with(reference.name.index + 1..reference.tokens.end),
                frame,
            );
        }
    }

    fn bind(
        &mut self,
        def: &MacroDef,
        reference: &MacroRef,
        tokens: &[Token],
        frame: &Frame,
    ) -> Option<Vec<(TokenId, Bound)>> {
        let formals = match (&def.formals, &reference.args) {
            (None, _) => return Some(Vec::new()),
            (Some(_), None) => {
                let name = self.text_at(reference.name).to_string();
                let at = self.placed(reference.tokens, tokens, frame);
                self.report(diagnostics::missing_argument_list(&name, at));
                return None;
            }
            (Some(formals), Some(_)) => formals,
        };
        let empty = Vec::new();
        let actuals = reference.args.as_ref().unwrap_or(&empty);

        let given = match actuals.as_slice() {
            [only] if only.is_empty() && formals.is_empty() => &[][..],
            actuals => actuals,
        };

        if given.len() > formals.len() {
            let name = self.text_at(reference.name).to_string();
            let at = self.placed(reference.tokens, tokens, frame);
            self.report(diagnostics::too_many_arguments(
                &name,
                formals.len(),
                given.len(),
                at,
            ));
        }

        let mut bindings = Vec::with_capacity(formals.len());
        for (index, formal) in formals.iter().enumerate() {
            // An empty argument is omitted as much as a missing one is, so
            // either takes the default; only a missing one without a default
            // is an error, an empty one being nothing written on purpose.
            let bound = match given.get(index) {
                Some(actual) if !actual.is_empty() => Bound::Actual(*actual),
                given => match formal.default {
                    Some(default) => Bound::Default(default),
                    None if given.is_some() => Bound::Nothing,
                    None => {
                        let name = self.text_at(reference.name).to_string();
                        let missing = self.text_at(formal.name).to_string();
                        let at = self.placed(reference.tokens, tokens, frame);
                        self.report(diagnostics::missing_argument(&name, &missing, at));
                        Bound::Nothing
                    }
                },
            };
            bindings.push((formal.name, bound));
        }
        Some(bindings)
    }

    fn bound<'f>(&self, at: TokenId, frame: &'f Frame) -> Option<&'f Bound> {
        if frame.scope.args.is_empty() {
            return None;
        }
        let name = key(self.text_at(at));
        (frame.scope.args.iter())
            .find(|(formal, _)| key(self.text_at(*formal)) == name)
            .map(|(_, bound)| bound)
    }

    fn substitute(&mut self, bound: &Bound, frame: &Frame) {
        match *bound {
            Bound::Actual(actual) => {
                let inner = self.active.split_off(frame.scope.depth);
                let argument = frame.argument();
                for piece in self.unpasted(actual) {
                    self.expand_range(piece, &argument);
                }
                self.active.extend(inner);
            }
            // A default is written beside its formal, not in the body, so
            // it names no formal: `hw2reg = hw2reg` means the text `hw2reg`.
            Bound::Default(default) => self.expand_range(default, &frame.without_formals()),
            Bound::Nothing => {}
        }
    }

    /// `actual` without a ` `` ` that opens or closes it. Substituted, it
    /// would paste onto what stands beside the formal in the body: a
    /// delimiter, white space, or a paste of its own, since a formal is a
    /// whole name. Pasting onto any of those changes nothing.
    fn unpasted(&mut self, actual: TokenSpan) -> Vec<TokenSpan> {
        let tokens = self.tokens(actual.src_id);
        let kind = |at: u32| tokens[at as usize].kind;
        let written = |at: &u32| kind(*at) != WHITESPACE;
        let first = (actual.start..actual.end).find(written);
        let last = (actual.start..actual.end).rev().find(written);
        let (Some(first), Some(last)) = (first, last) else {
            return vec![actual];
        };
        let mut pieces = Vec::new();
        let mut start = actual.start;
        if kind(first) == MACRO_PASTE {
            pieces.push(actual.with(start..first));
            start = first + 1;
        }
        match kind(last) == MACRO_PASTE && last >= start {
            true => {
                pieces.push(actual.with(start..last));
                pieces.push(actual.with(last + 1..actual.end));
            }
            false => pieces.push(actual.with(start..actual.end)),
        }
        pieces
    }

    fn stringify(&mut self, tokens: &[Token], rest: TokenSpan, frame: &Frame) -> u32 {
        let id = frame.expansion();
        let at = rest.start;
        let close = (at + 1..rest.end).find(|&at| tokens[at as usize].kind == MACRO_QUOTE);
        if close.is_none() {
            let origin = self.placed(rest.with(at..rest.end), tokens, frame);
            self.report(diagnostics::unclosed_stringification(origin));
        }
        let close = close.unwrap_or(rest.end);

        let (_, inner) =
            self.aside(|expander| expander.expand_range(rest.with(at + 1..close), frame));
        let text = quoted(self.origins, &inner);

        let len = text.len() as u32;
        let file = self.origins.add_synthesised(text);
        self.push(STRING_LITERAL, Span::new(file, 0, len), Some(id));
        (close + 1).min(rest.end)
    }

    fn paste(&mut self, tokens: &[Token], rest: TokenSpan, frame: &Frame) -> u32 {
        let id = frame.expansion();
        let at = rest.start;
        let named = std::mem::take(&mut self.unexpanded_name);
        // The operator writes nothing, so a run of them joins as one.
        let next = after_pastes(tokens, at, rest.end);

        let spaced = |at: u32| matches!(tokens[at as usize].kind, WHITESPACE | LINE_CONTINUATION);
        if next >= rest.end {
            let origin = self.placed(rest.with(at..rest.end), tokens, frame);
            self.report(diagnostics::paste_without_operand(origin));
            self.expand_name_before(named, frame);
            return next;
        }
        if (at > 0 && spaced(at - 1)) || spaced(next) {
            self.expand_name_before(named, frame);
            return next;
        }

        let Some(left) = self.out.pop() else {
            let origin = self.placed(rest.with(at..next), tokens, frame);
            self.report(diagnostics::paste_without_operand(origin));
            return next;
        };
        if left.kind == SLASH && matches!(tokens[next as usize].kind, STAR | SLASH) {
            return self.pasted_comment(left, tokens, rest.with(next..rest.end), frame);
        }

        let (end, mut right) =
            self.aside(|expander| expander.step(tokens, rest.with(next..rest.end), frame));
        let right_named = std::mem::take(&mut self.unexpanded_name);
        let Some(first) = right
            .first()
            .copied()
            .filter(|token| token.kind != WHITESPACE)
        else {
            self.out.push(left);
            self.expand_name_before(named, frame);
            self.out.append(&mut right);
            return end;
        };

        // A name the paste joins nothing to has ended, so it is a reference
        // of its own, as it would be with no paste after it.
        let left_text = self.origins.slice(left.span);
        if named && !pastes(left_text, self.origins.slice(first.span)) {
            self.expand_synthesised(left_text.to_string(), frame);
            self.out.append(&mut right);
            self.unexpanded_name = right_named;
            return end;
        }

        // An escape keeps its kind, which lexing it again outside a
        // `` `define `` would lose: the `\` would start a name.
        if first.kind == MACRO_STRING_ESCAPE {
            let left_text = self.origins.slice(left.span);
            let split = left_text.len() as u32;
            let fused = format!("{left_text}{}", self.origins.slice(first.span));
            let len = fused.len() as u32;
            let file = self.origins.add_synthesised(fused);
            self.push(left.kind, Span::new(file, 0, split), Some(id));
            self.push(MACRO_STRING_ESCAPE, Span::new(file, split, len), Some(id));
            self.out.extend(right.drain(1..));
            return end;
        }
        let fused = format!(
            "{}{}",
            self.origins.slice(left.span),
            self.origins.slice(first.span)
        );
        if right.len() == 1
            && !pasted_onto(tokens, end, rest.end)
            && !frame.defining
            && is_call(&fused)
        {
            return self.pasted_call(fused, tokens, rest.with(end..rest.end), frame);
        }
        self.push_lexed(fused, Some(id));
        self.unexpanded_name = (named || right_named)
            && right.len() == 1
            && pasted_onto(tokens, end, rest.end)
            && self
                .out
                .last()
                .is_some_and(|token| token.kind == TICK_IDENT);
        self.out.extend(right.drain(1..));
        end
    }

    /// Expands the `` `name `` last emitted, if `named` says a paste left it
    /// unexpanded and the paste turned out to build no longer name.
    fn expand_name_before(&mut self, named: bool, frame: &Frame) {
        if named && let Some(name) = self.out.pop() {
            let name = self.origins.slice(name.span).to_string();
            self.expand_synthesised(name, frame);
        }
    }

    /// Writes the comment a `/` pasted onto the `*` or `/` that starts `rest`
    /// opens, as in `` /``* pragma translate_off *``/ ``: the standard
    /// leaves the pasted `/*` two tokens, but the tools such code is written
    /// for read a comment, so a synthesis pragma can quote an argument. A
    /// block comment ends at a `*` pasted onto a `/`, and a line comment at
    /// the end of the body's line. What lies between is substituted.
    fn pasted_comment(
        &mut self,
        slash: ExpandedToken,
        tokens: &[Token],
        rest: TokenSpan,
        frame: &Frame,
    ) -> u32 {
        let id = frame.expansion();
        let line = tokens[rest.start as usize].kind == SLASH;
        let kind = |at: u32| tokens.get(at as usize).map(|token| token.kind);
        let start = rest.start + 1;
        let (close, resume) = if line {
            let close = (start..rest.end)
                .find(|&at| kind(at) == Some(LINE_CONTINUATION))
                .unwrap_or(rest.end);
            (close, close)
        } else {
            let close = (start..rest.end.saturating_sub(2)).find(|&at| {
                kind(at) == Some(STAR)
                    && kind(at + 1) == Some(MACRO_PASTE)
                    && kind(at + 2) == Some(SLASH)
            });
            if close.is_none() {
                let origin = self.placed(rest.with(rest.start..rest.end), tokens, frame);
                self.report(diagnostics::unclosed_comment(origin));
            }
            close.map_or((rest.end, rest.end), |close| (close, close + 3))
        };

        let (_, inner) =
            self.aside(|expander| expander.expand_range(rest.with(start..close), frame));
        // Closed whatever was written, so that it cannot swallow what follows.
        let text = format!(
            "{}{}{}{}",
            self.origins.slice(slash.span),
            if line { "/" } else { "*" },
            render(self.origins, &inner),
            if line { "" } else { "*/" },
        );
        let len = text.len() as u32;
        let file = self.origins.add_synthesised(text);
        let kind = if line { LINE_COMMENT } else { BLOCK_COMMENT };
        self.push(kind, Span::new(file, 0, len), Some(id));
        resume
    }

    /// Expands a call whose name a paste built, as in `` `m_``TYPE``_resize(x) ``:
    /// the name is looked up only once whole, and its arguments are what
    /// follows the last piece in `rest`.
    fn pasted_call(
        &mut self,
        name: String,
        tokens: &[Token],
        rest: TokenSpan,
        frame: &Frame,
    ) -> u32 {
        let input = Input::new(rest.src_id, self.origins.text(rest.src_id), tokens);
        let end = macros::call_end(&input, &name, rest.start, rest.end, &self.table);
        let (_, args) =
            self.aside(|expander| expander.expand_range(rest.with(rest.start..end), frame));
        let call = format!("{name}{}", render(self.origins, &args));
        self.expand_synthesised(call, frame);
        end
    }

    /// Expands `text`, which a paste made and no file holds, so it names no
    /// formal.
    fn expand_synthesised(&mut self, text: String, frame: &Frame) {
        let file = self.origins.add_synthesised(text);
        let len = self.lex(file).len() as u32 - 1;
        self.expand_range(TokenSpan::new(file, 0, len), &frame.without_formals());
    }

    fn aside<T>(&mut self, walk: impl FnOnce(&mut Self) -> T) -> (T, Vec<ExpandedToken>) {
        let saved = std::mem::take(&mut self.out);
        let value = walk(self);
        (value, std::mem::replace(&mut self.out, saved))
    }

    fn emit_verbatim(&mut self, tokens: &[Token], reference: &MacroRef, frame: &Frame) {
        for at in reference.tokens.iter() {
            self.emit(tokens, at, frame);
        }
    }

    fn emit(&mut self, tokens: &[Token], at: TokenId, frame: &Frame) {
        let token = tokens[at.index as usize];
        if !frame.reported_where_written() {
            self.check_token(tokens, at);
        }
        self.push(
            token.kind,
            Span::new(at.src_id, token.start, token.end),
            frame.from,
        );
    }

    /// Reports the token at `at` if the lexer could not read it.
    fn check_token(&mut self, tokens: &[Token], at: TokenId) {
        let token = tokens[at.index as usize];
        if token.kind == LEX_ERROR {
            let text = token.text(self.origins.text(at.src_id)).to_string();
            let span = Span::new(at.src_id, token.start, token.end);
            self.report(diagnostics::not_a_token(&text, span));
        }
    }

    fn push(&mut self, kind: SyntaxKind, spelled: Span, from: Option<ExpansionId>) {
        let span = self.origins.through(spelled, from);
        self.out.push(ExpandedToken { kind, span });
    }
}

/// Whether the envelope `text` ends in the directive that closes it.
fn closed(text: &str) -> bool {
    match text.starts_with("`protected") {
        true => text.ends_with("`endprotected"),
        false => {
            let last = text.lines().last().unwrap_or_default().trim_start();
            let mut words = last.split_whitespace();
            words.next() == Some("`pragma")
                && words.next() == Some("protect")
                && words.next() == Some("end_protected")
        }
    }
}

/// Whether the token at `at`, before `end`, is a `` `` `` pasting onto what
/// precedes it.
fn pasted_onto(tokens: &[Token], at: u32, end: u32) -> bool {
    at < end && tokens[at as usize].kind == MACRO_PASTE
}

/// The token after the run of `` `` `` that starts at `at`, before `end`.
fn after_pastes(tokens: &[Token], at: u32, end: u32) -> u32 {
    (at..end)
        .find(|&next| !pasted_onto(tokens, next, end))
        .unwrap_or(end)
}

/// Whether `text` is one `` `name `` token that calls a macro.
fn is_call(text: &str) -> bool {
    matches!(astli_syntax::tokenize(text).as_slice(), [name, eof]
        if name.kind == TICK_IDENT && eof.kind == EOF && DirectiveType::lookup(text).is_none())
}

pub(crate) fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(text)
}

/// Renders an expanded token stream back to text with minimal necessary whitespace separation.
pub fn render(origins: &Origins, tokens: &[ExpandedToken]) -> String {
    let mut out = String::new();
    for (gap, token) in spaced(origins, tokens) {
        out.push_str(gap);
        out.push_str(origins.slice(token.span));
    }
    out
}

fn quoted(origins: &Origins, tokens: &[ExpandedToken]) -> String {
    let mut out = String::from("\"");
    for (gap, token) in spaced(origins, tokens) {
        out.push_str(if gap.is_empty() { "" } else { " " });
        match token.kind {
            MACRO_ESCAPED_QUOTE => out.push_str("\\\""),
            MACRO_STRING_ESCAPE => out.push_str(origins.slice(token.span)),
            _ => escape(origins.slice(token.span), &mut out),
        }
    }
    out.push('"');
    out
}

fn escape(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
}

/// Each token but `EOF`, with what [`render`] writes before it: nothing, or
/// the space or newline that keeps it from pasting onto the token before.
///
/// Two tokens adjacent in the stream need not have been adjacent where
/// written, since a macro may have placed them, and `a` then `b` would
/// otherwise read back as `ab`.
pub fn spaced<'a>(
    origins: &'a Origins,
    tokens: &'a [ExpandedToken],
) -> impl Iterator<Item = (&'static str, &'a ExpandedToken)> {
    let mut previous: Option<Span> = None;

    tokens
        .iter()
        .filter(|token| token.kind != EOF)
        .map(move |token| {
            // Adjacent where written, whichever expansions placed them.
            let span = origins.spelled(token.span);
            let gap = match previous {
                Some(last) if last.src_id == span.src_id && last.end == span.start => "",
                Some(last) => separator(origins.slice(last), origins.slice(span)),
                None => "",
            };
            previous = Some(span);
            (gap, token)
        })
}

fn separator(left: &str, right: &str) -> &'static str {
    let separated = left.ends_with(char::is_whitespace)
        || right.starts_with(char::is_whitespace)
        || !pastes(left, right);

    if separated {
        ""
    } else if !pastes(left, &format!(" {right}")) {
        " "
    } else {
        "\n"
    }
}

fn pastes(left: &str, right: &str) -> bool {
    let joined = format!("{left}{right}");
    astli_syntax::tokenize(&joined)[0].end as usize != left.len()
}

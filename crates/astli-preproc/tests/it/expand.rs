//! Substitution, and the provenance it records.
//!
//! What comes out is asserted as *text*, through the stream renderer, because
//! that is what the result means. Where the point is where a token came from
//! rather than what it is, the assertion is on its origin instead.

use astli_preproc::{Build, COMMAND_LINE, ExpandedToken, PREDEFINED, Session, render};
use astli_syntax::SyntaxKind::{BLOCK_COMMENT, DIRECTIVE_TRIVIA, EOF, LINE_COMMENT};
use astli_text::Span;

struct Expanded {
    session: Session<'static>,
    tokens: Vec<ExpandedToken>,
}

impl Expanded {
    fn new(source: &str) -> Expanded {
        Expanded::building(Build::new(), source)
    }

    fn building(build: Build, source: &str) -> Expanded {
        let mut session = Session::new().building(build);
        let file = session.add("top.sv", source.to_string());
        let tokens = session.expand(file).tokens;
        Expanded { session, tokens }
    }

    /// The expansion as one line, whitespace collapsed.
    ///
    /// A token stream carries no whitespace of its own once a macro has placed
    /// it, so how much there is between two tokens is not a fact about the
    /// expansion. Where it is the point, [`Expanded::rendered`] keeps it.
    fn text(&self) -> String {
        self.rendered()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn rendered(&self) -> String {
        render(self.session.origins(), &self.tokens)
    }

    /// Every expanded token spelled exactly `text`.
    fn spelled(&self, text: &str) -> Vec<ExpandedToken> {
        self.tokens
            .iter()
            .copied()
            .filter(|token| self.session.origins().slice(token.span) == text)
            .collect()
    }

    fn only(&self, text: &str) -> ExpandedToken {
        let found = self.spelled(text);
        assert_eq!(found.len(), 1, "expected one `{text}`");
        found[0]
    }

    /// The line a token's bytes are written on.
    fn line(&self, span: Span) -> u32 {
        self.session
            .origins()
            .line_col(span.src_id, span.start)
            .line
    }
}

#[test]
fn a_body_is_substituted_and_the_directive_is_gone() {
    let expanded = Expanded::new("`define WIDTH 8 + 1\nlogic [`WIDTH-1:0] q;\n");
    assert_eq!(expanded.text(), "logic [8 + 1-1:0] q;");
}

#[test]
fn a_directive_a_compiler_still_needs_is_kept_as_trivia() {
    let expanded = Expanded::new(
        "`timescale 1ns/1ps // unit\n`default_nettype none\n`define W 8\n`celldefine\nmodule m;\nendmodule\n`resetall\n",
    );
    assert_eq!(
        expanded.rendered(),
        "`timescale 1ns/1ps // unit\n`default_nettype none\n\n`celldefine\nmodule m;\nendmodule\n`resetall\n"
    );
    let kept: Vec<&str> = expanded
        .tokens
        .iter()
        .filter(|token| token.kind == DIRECTIVE_TRIVIA)
        .map(|token| expanded.session.origins().slice(token.span))
        .collect();
    assert_eq!(
        kept,
        [
            "`timescale",
            "1ns",
            "/",
            "1ps",
            "`default_nettype",
            "none",
            "`celldefine",
            "`resetall"
        ]
    );
}

#[test]
fn a_macro_in_a_kept_directive_expands() {
    let expanded = Expanded::new("`define UNIT ns\n`timescale 1 `UNIT / 1 ps\n");
    assert_eq!(expanded.text(), "`timescale 1 ns / 1 ps");
}

#[test]
fn a_directive_a_macro_writes_is_dropped() {
    let expanded = Expanded::new("`define TS `timescale 1ns/1ps\n`TS\nmodule m;\nendmodule\n");
    assert_eq!(expanded.text(), "module m; endmodule");

    // It ends at the body's next line continuation, as one in a file ends
    // at its line, so what follows is the macro's text again.
    let expanded = Expanded::new("`define TS `timescale 1ns/1ps \\\n  wire w;\n`TS\n");
    assert_eq!(expanded.text(), "wire w;");
}

/// An IEEE 1735 envelope, with a `` ` `` in its ciphertext as uuencoding
/// can write, and a `//` as base64 can.
const ENVELOPE: &str = "\
`pragma protect begin_protected
`pragma protect version=1
`pragma protect encoding=(enctype=\"base64\", line_length=76, bytes=48)
`pragma protect data_block
Y2lwaGVydGV4dCBjb3JlIHUgKCk7+//`WIDTH module core (); endmodule
`pragma protect end_protected
";

#[test]
fn an_encrypted_envelope_is_trivia_written_back_as_it_is() {
    let source = format!("module top;\nendmodule\n{ENVELOPE}module after;\nendmodule\n");
    let expanded = Expanded::new(&source);
    assert_eq!(expanded.rendered(), source);

    // Nothing in it is code: no macro is expanded, and no token is left for
    // a rule to read.
    let origins = expanded.session.origins();
    let code: Vec<&str> = expanded
        .tokens
        .iter()
        .filter(|token| !token.kind.is_trivia() && token.kind != EOF)
        .map(|token| origins.slice(token.span))
        .collect();
    assert_eq!(
        code,
        [
            "module",
            "top",
            ";",
            "endmodule",
            "module",
            "after",
            ";",
            "endmodule"
        ]
    );
}

#[test]
fn a_formal_takes_the_text_the_call_passed() {
    let expanded =
        Expanded::new("`define MAX(a, b) ((a) > (b) ? (a) : (b))\nx = `MAX(p, q + 1);\n");
    assert_eq!(expanded.text(), "x = ((p) > (q + 1) ? (p) : (q + 1));");
}

#[test]
fn an_argument_is_spelled_at_the_call_and_placed_by_the_expansion() {
    // The case per-byte provenance has to swap roles for: `f` is written in the
    // body and `p` in the argument, and one call places both.
    let expanded = Expanded::new("`define M(x) f(x)\nassign y = `M(p + q);\n");

    let body = expanded.only("f").span;
    let argument = expanded.only("p").span;
    let origins = expanded.session.origins();

    assert_eq!(expanded.line(body), 1);
    assert_eq!(expanded.line(argument), 2);
    assert_eq!(
        origins.placed_by(body.src_id),
        origins.placed_by(argument.src_id)
    );
    assert!(origins.placed_by(body.src_id).is_some());

    // And a message about either points at the call the reader wrote.
    let call = expanded.session.origins().reported_at(body);
    assert_eq!(expanded.session.origins().slice(call), "`M(p + q)");
    assert_eq!(expanded.session.origins().reported_at(argument), call);
}

#[test]
fn a_macro_that_expands_a_macro_reads_back_as_a_chain() {
    let expanded = Expanded::new(concat!(
        "`define ASSERT(c) if (!(c)) $error(\"failed\")\n",
        "`define CHECK(c) `ASSERT(c)\n",
        "initial `CHECK(x > 0);\n",
    ));
    assert_eq!(expanded.text(), "initial if (!(x > 0)) $error(\"failed\");");

    let token = expanded.only("$error").span;
    let chain: Vec<_> = expanded
        .session
        .origins()
        .trace(token.src_id)
        .map(|expansion| expanded.session.origins().slice(expansion.name).to_string())
        .collect();
    assert_eq!(chain, ["`ASSERT", "`CHECK"]);
}

#[test]
fn an_argument_expands_in_the_scope_it_was_written_in() {
    // `x` is the outer macro's formal, and the argument that mentions it is
    // written where the outer macro was called -- so the inner macro's own
    // formal, also `x`, must not capture it.
    let expanded = Expanded::new(concat!(
        "`define INNER(x) [x]\n",
        "`define OUTER(x) `INNER(x + 1)\n",
        "y = `OUTER(p);\n",
    ));
    assert_eq!(expanded.text(), "y = [p + 1];");
}

#[test]
fn a_nested_call_in_an_argument_expands() {
    let expanded = Expanded::new("`define ID(x) x\n`define ONE 1\ny = `ID(`ONE + `ONE);\n");
    assert_eq!(expanded.text(), "y = 1 + 1;");
}

#[test]
fn an_argument_may_call_the_macro_it_is_passed_to() {
    // The inner call is written at the call site, where `MIN` is not yet
    // being expanded.
    let expanded =
        Expanded::new("`define MIN(a, b) ((a) < (b) ? (a) : (b))\nx = `MIN(`MIN(1, 2), 3);\n");
    assert_eq!(
        expanded.text(),
        "x = ((((1) < (2) ? (1) : (2))) < (3) ? (((1) < (2) ? (1) : (2))) : (3));"
    );

    // Nor is it where a body passes one: only `OUTER` is.
    let expanded = Expanded::new("`define ID(x) x\n`define OUTER `ID(`ID(2))\nx = `OUTER;\n");
    assert_eq!(expanded.text(), "x = 2;");
}

#[test]
fn an_empty_argument_list_is_no_arguments_only_when_there_are_no_formals() {
    // `` `A() `` splits into one empty argument, because the list is split on
    // commas and nothing else.
    let expanded = Expanded::new("`define A() z\ny = `A();\n");
    assert_eq!(expanded.text(), "y = z;");

    // With a formal, that one empty argument is an empty argument.
    let expanded = Expanded::new("`define A(x) [x]\ny = `A();\n");
    assert_eq!(expanded.text(), "y = [];");
}

#[test]
fn a_default_fills_an_omitted_argument() {
    let expanded = Expanded::new("`define A(x = 1, y = 2) x + y\nz = `A(5);\n");
    assert_eq!(expanded.text(), "z = 5 + 2;");

    let expanded = Expanded::new("`define A(x = 1, y = 2) x + y\nz = `A();\n");
    assert_eq!(expanded.text(), "z = 1 + 2;");
}

#[test]
fn a_default_fills_an_empty_argument() {
    let define = "`define M(a = 5, b = \"B\", c) f(a, b, c);\n";
    for (call, text) in [
        ("`M(, 2, 3)", "f(5, 2, 3);"),
        ("`M(1, , 3)", "f(1, \"B\", 3);"),
        ("`M( , 2, )", "f(5, 2, );"),
    ] {
        let expanded = Expanded::new(&format!("{define}{call}\n"));
        assert_eq!(expanded.text(), text, "{call}");
    }

    let define = "`define N(a = 5, b, c = \"C\") f(a, b, c);\n";
    for (call, text) in [
        ("`N(1, , 3)", "f(1, , 3);"),
        ("`N(, 2, )", "f(5, 2, \"C\");"),
        ("`N(, 2)", "f(5, 2, \"C\");"),
    ] {
        let expanded = Expanded::new(&format!("{define}{call}\n"));
        assert_eq!(expanded.text(), text, "{call}");
    }
}

#[test]
fn a_default_that_names_its_own_formal_is_that_text() {
    let expanded = Expanded::new(
        "`define ACK(field, hw2reg = hw2reg) assign hw2reg.field = 1;\n`ACK(done)\n`ACK(done, h)\n",
    );
    assert_eq!(
        expanded.text(),
        "assign hw2reg.done = 1; assign h.done = 1;"
    );
}

#[test]
fn a_formal_with_neither_argument_nor_default_expands_to_nothing() {
    // An error by 22.5.1. Expanding the formal to nothing keeps the rest of the
    // body, which is the cheaper of the two ways to be wrong.
    let expanded = Expanded::new("`define A(x, y) x + y\nz = `A(1);\n");
    assert_eq!(expanded.text(), "z = 1 + ;");
}

#[test]
fn a_line_continuation_in_a_body_expands_to_the_newline_alone() {
    let expanded = Expanded::new("`define TWO a \\\n  b\nx = `TWO;\n");
    assert!(
        expanded.rendered().contains("a \n  b"),
        "the `\\` goes and the newline stays: {:?}",
        expanded.rendered()
    );
    assert!(!expanded.rendered().contains('\\'));
}

#[test]
fn a_comment_in_a_body_is_not_substituted_text() {
    let expanded = Expanded::new("`define A 1 /* note */ + 2\nx = `A;\n");
    assert_eq!(expanded.text(), "x = 1 + 2;");
    assert!(!expanded.rendered().contains("note"));

    // A `//` comment mid-body, which only exists at all because the `\` that
    // continues the definition is kept out of it.
    let expanded = Expanded::new("`define A 1 + // note\\\n 2\nx = `A;\n");
    assert_eq!(expanded.text(), "x = 1 + 2;");
    assert!(!expanded.rendered().contains("note"));
}

#[test]
fn a_macro_that_reaches_itself_stands_as_written() {
    let expanded = Expanded::new("`define A `A\nx = `A;\n");
    assert_eq!(expanded.text(), "x = `A;");

    // Mutual recursion is the same question, and the same answer.
    let expanded = Expanded::new("`define A `B\n`define B `A\nx = `A;\n");
    assert_eq!(expanded.text(), "x = `A;");

    // Reaching the same macro twice without nesting is not recursion.
    let expanded = Expanded::new("`define A 1\n`define B `A + `A\nx = `B;\n");
    assert_eq!(expanded.text(), "x = 1 + 1;");
}

#[test]
fn an_undefined_reference_stands_as_written() {
    // An error on this path, unlike in raw mode where 95% of references have no
    // definition in their own file. The tokens are the stand-in until there is
    // a diagnostics layer to say so.
    let expanded = Expanded::new("`uvm_info(\"TAG\", \"msg\", UVM_LOW)\n");
    assert_eq!(expanded.text(), "`uvm_info(\"TAG\", \"msg\", UVM_LOW)");
}

#[test]
fn a_call_that_gives_arguments_to_a_macro_without_formals_keeps_them_as_text() {
    // The `WITH` case: two branches define one name with different shapes, so
    // the scan reads the parenthesis as a list. The definition that wins takes
    // no arguments, which makes the parentheses the expression's own.
    let expanded = Expanded::new(concat!(
        "`ifdef E\n`define WITH(x) x\n`else\n`define WITH iff\n`endif\n",
        "y = `WITH (!a);\n",
    ));
    assert_eq!(expanded.text(), "y = iff (!a);");
}

#[test]
fn a_macro_needing_an_argument_list_and_given_none_stands_as_written() {
    let expanded = Expanded::new("`define A(x) [x]\ny = `A;\n");
    assert_eq!(expanded.text(), "y = `A;");
}

#[test]
fn the_built_in_macros_answer_for_the_outermost_call_site() {
    let expanded = Expanded::new("x = `__LINE__;\ny = `__FILE__;\n");
    assert_eq!(expanded.text(), "x = 1; y = \"top.sv\";");

    // A `` `__LINE__ `` in a body reports where the macro was used, not where
    // it was written -- which is what the origin map already computes.
    let expanded = Expanded::new("`define WHERE `__LINE__\n\n\nx = `WHERE;\n");
    assert_eq!(expanded.text(), "x = 4;");
}

#[test]
fn line_renumbers_what_the_built_in_macros_report_after_it() {
    let expanded = Expanded::new(
        "a = `__LINE__;\n`line 10 \"gen.sv\" 0\nb = `__LINE__;\n\nc = `__LINE__ `__FILE__;\n",
    );
    let text = expanded.text();
    assert!(text.starts_with("a = 1;"), "{text}");
    assert!(text.ends_with("b = 10; c = 12 \"gen.sv\";"), "{text}");

    // One the standard forbids changes nothing.
    let expanded = Expanded::new("`line 10 gen.sv 0\nb = `__LINE__ `__FILE__;\n");
    assert!(expanded.text().ends_with("b = 2 \"top.sv\";"));
}

#[test]
fn a_redefinition_substitutes_the_later_body() {
    let expanded = Expanded::new("`define A 1\nw = `A;\n`define A 2\nx = `A;\n");
    assert_eq!(expanded.text(), "w = 1; x = 2;");

    // And `` `undef `` leaves the name with nothing to substitute.
    let expanded = Expanded::new("`define A 1\n`undef A\nx = `A;\n");
    assert_eq!(expanded.text(), "x = `A;");
}

#[test]
fn a_define_a_macro_body_holds_takes_effect_where_the_macro_is_used() {
    // The definition ends at the body's next line continuation, so the text
    // after it is the macro's text again.
    let expanded = Expanded::new(
        "`define PARENT(code) \\\n  `define FOOBAR 1 \\\n  code\n`PARENT(logic foobar;)\nx = `FOOBAR;\n",
    );
    assert_eq!(expanded.text(), "logic foobar; x = 1;");

    // A formal of the outer macro is substituted into the inner body, and
    // the inner macro can be used later in the same expansion.
    let expanded = Expanded::new(
        "`define OUTER(n) \\\n  `define INNER(x) (x + n) \\\n  localparam P = `INNER(1);\n`OUTER(4)\n",
    );
    assert_eq!(expanded.text(), "localparam P = (1 + 4);");

    // Inside a conditional, as a header guard written as a macro does it.
    let expanded = Expanded::new(
        "`define DEFINER(name, value) \\\n  `ifndef name \\\n    `define name (value) \\\n  `endif\n`DEFINER(WIDTH, 32 * 4)\nx = `WIDTH;\n",
    );
    assert_eq!(expanded.text(), "x = (32 * 4);");

    // A name the outer macro pastes together.
    let expanded = Expanded::new(
        "`define C(name) \\\n  `define name``_SET(dst, src) dst = src;\n`C(P)\n`P_SET(a, b)\n",
    );
    assert_eq!(expanded.text(), "a = b;");

    // An `` `undef `` undefines the name the outer macro is given.
    let expanded =
        Expanded::new("`define A 1\n`define FORGET(name) `undef name\n`FORGET(A)\nx = `A;\n");
    assert_eq!(expanded.text(), "x = `A;");
}

#[test]
fn tokens_placed_side_by_side_are_rendered_a_space_apart() {
    // Adjacent in the stream, apart where written: `logicq` would lex as one.
    let expanded = Expanded::new("`define TYPE logic\n`define NAME q\n`TYPE`NAME;\n");
    assert_eq!(expanded.rendered().trim(), "logic q;");
}

#[test]
fn pasting_fuses_the_tokens_that_meet() {
    // The `` `` `` idiom every register macro is built on: the argument makes
    // part of a name, which is one identifier and not three.
    let expanded = Expanded::new("`define REG(n) reg_``n``_q\nx = `REG(addr);\n");
    assert_eq!(expanded.text(), "x = reg_addr_q;");

    // The operator is deleted and nothing else is: whitespace around it is
    // the author's, and it keeps the two apart.
    let expanded = Expanded::new("`define J(a, b) a `` b\nx = `J(foo, bar);\n");
    assert_eq!(expanded.text(), "x = foo bar;");

    // So a keyword that precedes an argument's name stays a keyword. The
    // corpus builds signal names this way, and reading the operator as one
    // that eats its own whitespace fuses `force` onto the name.
    let expanded = Expanded::new("`define F(n) force ``n``_if = 0;\n`F(bus)\n");
    assert_eq!(expanded.text(), "force bus_if = 0;");

    // What the bytes make is what comes out. Two tokens that do not fuse into
    // one stay two.
    let expanded = Expanded::new("`define J(a, b) a``b\nx = `J(1, +2);\n");
    assert_eq!(expanded.text(), "x = 1+2;");
}

#[test]
fn a_macro_written_right_after_a_name_continues_it() {
    // Macros name each instance they write so, and the tools they are
    // written for read one name, though the standard joins only with `` ``.
    let expanded = Expanded::new("`define I(m) m u_`__LINE__ ();\n`I(leaf)\n");
    assert_eq!(expanded.text(), "leaf u_2 ();");

    let expanded = Expanded::new("`define N 5\nx = u_`N + u_ `N;\n");
    assert_eq!(expanded.text(), "x = u_5 + u_ 5;");
    let call = expanded
        .session
        .origins()
        .reported_at(expanded.only("u_5").span);
    assert_eq!(expanded.session.origins().slice(call), "`N");

    // What does not read as part of a name stays apart.
    let expanded = Expanded::new("`define W [3:0]\nlogic`W x;\n");
    assert_eq!(expanded.text(), "logic[3:0] x;");
}

#[test]
fn a_pasted_token_is_spelled_in_no_file() {
    let expanded = Expanded::new("`define REG(n) reg_``n``_q\nx = `REG(addr);\n");
    let fused = expanded.only("reg_addr_q").span;

    assert_eq!(expanded.session.origins().path(fused.src_id), None);
    // And a message about it still points at the call that was written.
    let call = expanded.session.origins().reported_at(fused);
    assert_eq!(expanded.session.origins().slice(call), "`REG(addr)");
}

#[test]
fn a_pasted_macro_name_is_looked_up_once_whole() {
    // UVM's field macros pick a helper by pasting its name together.
    let source = "`define m_queue_resize(a) a.delete();\n\
                  `define RESIZE(t, a) `m_``t``_resize(a)\n\
                  `RESIZE(queue, q)\n";
    assert_eq!(Expanded::new(source).text(), "q.delete();");

    let mut session = Session::new();
    let file = session.add("top.sv", source.to_string());
    assert_eq!(session.expand(file).diagnostics, []);

    // Without an argument list, too.
    let expanded = Expanded::new("`define W_8 8\n`define W(n) `W_``n\nx = `W(8);\n");
    assert_eq!(expanded.text(), "x = 8;");

    // Where the paste builds no longer name, the name before it is a
    // reference of its own: UVM's version string is pasted so.
    let expanded = Expanded::new(
        "`define NAME UVM\n`define MAJOR 1\n`define MINOR 2\n\
         `define VERSION `\"`NAME``-```MAJOR``.```MINOR`\"\n\
         `define BARE `NAME``-1 `NAME`` -1 `N``AME``-1\n\
         s = `VERSION; `BARE\n",
    );
    assert_eq!(expanded.text(), "s = \"UVM-1.2\"; UVM-1 UVM -1 UVM-1");
}

#[test]
fn a_paste_at_the_edge_of_an_argument_changes_nothing() {
    // Substituted, the argument stands beside a delimiter, white space or a
    // paste of the body's, since a formal is a whole name: none of which the
    // operator changes, however the call is spaced.
    let source = "`define INNER(n, t) typedef t floo_``n``_flit_t;\n\
                  `define OUTER(n, a) `INNER(``n``_aw,``a``_aw_chan_t)\n\
                  `OUTER(axi, my_axi)\n";
    assert_eq!(
        Expanded::new(source).text(),
        "typedef my_axi_aw_chan_t floo_axi_aw_flit_t;"
    );
    let mut session = Session::new();
    let file = session.add("top.sv", source.to_string());
    assert_eq!(session.expand(file).diagnostics, []);

    // At the end of one, too.
    let expanded = Expanded::new("`define I(n) n``_q\n`define O(n) `I(n``)\nx = `O(a);\n");
    assert_eq!(expanded.text(), "x = a_q;");
}

#[test]
fn pastes_in_a_row_join_as_one() {
    // The operator writes no white space, so two with nothing between them
    // join what stands either side. cva6 names an interface per CSR index so.
    let source = "`define IF(csr, idx) rvfi_csr_``csr````idx``_if\nx = `IF(pmpaddr, 9);\n";
    assert_eq!(Expanded::new(source).text(), "x = rvfi_csr_pmpaddr9_if;");
    let mut session = Session::new();
    let file = session.add("top.sv", source.to_string());
    assert_eq!(session.expand(file).diagnostics, []);

    // An empty argument between two pastes is the same nothing.
    let expanded = Expanded::new("`define J(a, b, c) a``b``c\nx = `J(p, , q);\n");
    assert_eq!(expanded.text(), "x = pq;");

    // And a run at the end of a body has nothing to join on its right.
    let mut session = Session::new();
    let file = session.add("top.sv", "`define P x````\ny = `P;\n".to_string());
    let expansion = session.expand(file);
    let [found] = expansion.diagnostics.try_into().unwrap();
    assert_eq!(found.code.as_str(), "paste-without-operand");
    let text = render(session.origins(), &expansion.tokens);
    assert_eq!(
        text.split_whitespace().collect::<Vec<_>>(),
        ["y", "=", "x;"]
    );
}

#[test]
fn a_paste_with_nothing_on_one_side_is_a_warning() {
    // The standard says what the operator joins, and nothing of an operator
    // with nothing to join, which other tools accept.
    let mut session = Session::new();
    let file = session.add("top.sv", "`define P x``\ny = `P;\n".to_string());
    let [found] = session.expand(file).diagnostics.try_into().unwrap();
    assert_eq!(found.code.as_str(), "paste-without-operand");
    assert!(!found.is_error());
}

#[test]
fn a_slash_pasted_onto_a_star_opens_a_comment() {
    // A synthesis pragma that quotes an argument, as common_cells writes it.
    let source = "`define FF(q, c) /``* pragma sync_set_reset `\"c`\" *``/ q <= 0;\n\
                  `FF(r, clr)\n";
    let expanded = Expanded::new(source);
    assert_eq!(
        expanded.text(),
        "/* pragma sync_set_reset \"clr\" */ r <= 0;"
    );
    let comment = expanded.only("/* pragma sync_set_reset \"clr\" */");
    assert_eq!(comment.kind, BLOCK_COMMENT);

    let mut session = Session::new();
    let file = session.add("top.sv", source.to_string());
    assert_eq!(session.expand(file).diagnostics, []);
}

#[test]
fn a_slash_pasted_onto_a_slash_comments_out_the_rest_of_the_line() {
    let expanded = Expanded::new("`define M(x) x = 1; /``/ set it \\\n  y = 2;\n`M(a)\n");
    let comment = expanded.only("// set it ");
    assert_eq!(comment.kind, LINE_COMMENT);
    // The next line of the body is code again.
    assert_eq!(expanded.text(), "a = 1; // set it y = 2;");
    assert!(
        expanded.rendered().contains("// set it \n"),
        "{}",
        expanded.rendered()
    );
}

#[test]
fn a_pasted_comment_never_closed_is_reported_and_closed() {
    let mut session = Session::new();
    let file = session.add("top.sv", "`define M /``* open\n`M x;\n".to_string());
    let expanded = session.expand(file);
    let [found] = expanded.diagnostics.try_into().unwrap();
    assert_eq!(found.code.as_str(), "unclosed-comment");
    assert_eq!(
        render(session.origins(), &expanded.tokens)
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["/*", "open*/", "x;"]
    );
}

#[test]
fn stringification_expands_what_it_quotes() {
    let expanded = Expanded::new("`define SHOW(x) $display(`\"x = %0d`\", x)\n`SHOW(count);\n");
    assert_eq!(expanded.text(), "$display(\"count = %0d\", count);");

    // A nested macro inside the quotes expands too: the text is macro text
    // like any other.
    let expanded = Expanded::new("`define W 8\n`define N `\"width `W`\"\nx = `N;\n");
    assert_eq!(expanded.text(), "x = \"width 8\";");
}

#[test]
fn an_escaped_quote_survives_into_the_string() {
    let expanded = Expanded::new("`define Q(x) `\"he said `\\`\"x`\\`\" today`\"\ny = `Q(no);\n");
    assert_eq!(expanded.text(), "y = \"he said \\\"no\\\" today\";");
}

#[test]
fn a_quote_in_stringified_text_is_escaped() {
    // A string literal inside the quotes is text, and its own quotes cannot be
    // allowed to end the literal being built.
    let expanded = Expanded::new("`define S(x) `\"got x`\"\ny = `S(\"a\");\n");
    assert_eq!(expanded.text(), "y = \"got \\\"a\\\"\";");
}

#[test]
fn a_stringified_token_is_spelled_in_no_file() {
    let expanded = Expanded::new("`define SHOW(x) `\"x`\"\ny = `SHOW(z);\n");
    let string = expanded.only("\"z\"").span;

    assert_eq!(expanded.session.origins().path(string.src_id), None);
    assert_eq!(
        expanded
            .session
            .origins()
            .slice(expanded.session.origins().reported_at(string)),
        "`SHOW(z)"
    );
}

#[test]
fn a_build_defines_before_the_first_line() {
    let build = Build::new().define("WIDTH", "8").define("SYNTHESIS", "1");
    let source = "`ifdef SYNTHESIS\nlogic [`WIDTH-1:0] q;\n`endif\n";
    let expanded = Expanded::building(build, source);
    assert_eq!(expanded.text(), "logic [8-1:0] q;");

    // The body is spelled somewhere a reader can be pointed at.
    let origins = expanded.session.origins();
    let eight = origins.spelled(expanded.only("8").span);
    assert_eq!(
        origins.path(eight.src_id).unwrap().to_str(),
        Some(COMMAND_LINE)
    );
}

#[test]
fn a_file_redefines_what_the_build_defined() {
    let build = Build::new().define("W", "8");
    let expanded = Expanded::building(build, "`define W 16\nx = `W;\n");
    assert_eq!(expanded.text(), "x = 16;");
}

#[test]
fn the_coverage_constants_are_predefined() {
    let expanded = Expanded::new("i = `SV_COV_CHECK + `SV_COV_ERROR;\n");
    assert_eq!(expanded.text(), "i = 3 + -1;");
    let origins = expanded.session.origins();
    let three = origins.spelled(expanded.only("3").span);
    assert_eq!(
        origins.path(three.src_id).unwrap().to_str(),
        Some(PREDEFINED)
    );

    // A build redefines them as it does a file's.
    let build = Build::new().define("SV_COV_OK", "7");
    let expanded = Expanded::building(build, "i = `SV_COV_OK + `SV_COV_HIER;\n");
    assert_eq!(expanded.text(), "i = 7 + 11;");
}

#[test]
fn a_string_escape_in_stringified_text_is_kept() {
    let expanded = Expanded::new("`define S(a) `\"a\\n`\"\nx = `S(q);\ny = 1;\n");
    assert_eq!(expanded.text(), "x = \"q\\n\"; y = 1;");

    let expanded = Expanded::new("`define JOIN(a, b) `\"a``b``\\n`\"\nx = `JOIN(a1, b2);\n");
    assert_eq!(expanded.text(), "x = \"a1b2\\n\";");
}
